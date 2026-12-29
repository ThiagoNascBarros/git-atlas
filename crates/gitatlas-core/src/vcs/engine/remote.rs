//! Fetching, pulling and pushing. What talks to the server runs without the lock, as it may take
//! minutes. Only joining what came with what is here can be undone.

use std::{path::PathBuf, time::Duration};

use jiff::Timestamp;

use super::{
    super::git::{Following, GitError, Network, OperationKind, PullMode, Repository},
    Engine, Entry, Runner,
    branches::{Changes, aside},
};

/// What a pull did.
#[derive(Debug, Default)]
pub struct Pulled {
    /// The branches that changed, and how many commits came to each one.
    pub received: Vec<(String, usize)>,
    /// The ones that also have commits of their own, and were left as they were.
    pub left: Vec<String>,
    /// How many files wait for someone to join them.
    pub conflicts: usize,
    /// `None` when there was nothing to receive.
    pub entry: Option<Entry>,
}

/// Where a branch was sent.
#[derive(Debug, PartialEq, Eq)]
pub struct Sent {
    pub remote: String,
    /// The server did not have it.
    pub is_new: bool,
    /// It already had every commit, as far as was known here.
    pub had_all: bool,
}

/// A branch that only has to go forward.
struct Forward {
    name: String,
    to: String,
    commits: usize,
}

impl Engine {
    /// Brings what every server has, and changes no branch.
    pub fn fetch(&self, network: &Network) -> Result<(), GitError> {
        if self.repository().run(["remote"])?.is_empty() {
            return Err(GitError::NoRemote);
        }
        self.online(network, "Buscar", &["fetch", "--progress", "--all"])
    }

    /// The same, from one of them.
    pub fn fetch_from(&self, network: &Network, remote: &str) -> Result<(), GitError> {
        let label = format!("Buscar de {remote}");
        self.online(network, &label, &["fetch", "--progress", remote])
    }

    /// The same as `fetch`, for when nobody asked: only if the last one is older than `age`, and
    /// without going to the journal. Tells whether it went.
    pub fn fetch_quietly(&self, network: &Network, age: Duration) -> Result<bool, GitError> {
        self.check_can_write()?;
        let last = self.repository().last_fetch();
        // A clock that went back does not stop it.
        let is_recent = last.is_some_and(|last| {
            let passed = Timestamp::now().duration_since(last).unsigned_abs();
            passed < age
        });
        if is_recent || self.repository().run(["remote"])?.is_empty() {
            return Ok(false);
        }
        let mut git = self.repository().command();
        // Cleaning up may take long, and is for when the user is waiting anyway.
        git.args(["-c", "gc.auto=0", "-c", "maintenance.auto=false", "fetch", "--all"]);
        network.run(&git).map(|()| true)
    }

    /// Brings what the server has in this branch, that may not be the one that is checked out.
    pub fn pull(
        &self,
        network: &Network,
        branch: &str,
        mode: PullMode,
    ) -> Result<Pulled, GitError> {
        let is_current = self.repository().status()?.branch.as_deref() == Some(branch);
        if is_current {
            self.check_nothing_left()?;
        }
        let following = self.followed(branch)?;
        self.fetch_from(network, &following.remote)?;
        // The fetch may have found out that it left.
        let following = self.followed(branch)?;
        let label = format!("Puxar {branch}");
        if is_current {
            return self.join(label, branch, &following, mode, Vec::new());
        }
        let Some(forward) = self.forward(branch, &following)? else {
            return Ok(Pulled::default());
        };
        let entry = self.perform(label, &[], |runner| move_forward(runner, &[&forward]))?;
        let received = vec![(forward.name, forward.commits)];
        Ok(Pulled { received, entry: Some(entry), ..Pulled::default() })
    }

    /// The same for every branch that follows one. Only the one that is checked out can join the two
    /// sides: the others are left alone when they have commits of their own.
    pub fn pull_all(&self, network: &Network, mode: PullMode) -> Result<Pulled, GitError> {
        self.check_nothing_left()?;
        self.fetch(network)?;
        let references = self.repository().references()?;
        let (mut forwards, mut left) = (Vec::new(), Vec::new());
        for branch in references.local.iter().filter(|it| !it.is_current && it.behind > 0) {
            let Some(following) = self.repository().following(&branch.name)? else { continue };
            match self.forward(&branch.name, &following) {
                Ok(forward) => forwards.extend(forward),
                Err(GitError::Diverged(_) | GitError::BranchElsewhere(..)) => {
                    left.push(branch.name.clone());
                }
                Err(error) => return Err(error),
            }
        }
        let label = "Puxar todas as branches".to_owned();
        let current = references.current().filter(|branch| branch.behind > 0);
        let following = match current {
            Some(branch) => self.repository().following(&branch.name)?.map(|it| (branch, it)),
            None => None,
        };
        let mut pulled = match following {
            Some((branch, following)) => {
                self.join(label, &branch.name, &following, mode, forwards)?
            }
            None if forwards.is_empty() => Pulled::default(),
            None => {
                let all: Vec<_> = forwards.iter().collect();
                let entry = self.perform(label, &[], |runner| move_forward(runner, &all))?;
                let received = forwards.into_iter().map(|it| (it.name, it.commits)).collect();
                Pulled { received, entry: Some(entry), ..Pulled::default() }
            }
        };
        pulled.received.sort();
        pulled.left = left;
        Ok(pulled)
    }

    /// Sends the branch. When the server has no such branch, it is made there, and followed from then
    /// on. `over` is the commit of the server that may be lost: if the branch is at another one,
    /// nothing is sent.
    pub fn push(
        &self,
        network: &Network,
        branch: &str,
        over: Option<&str>,
    ) -> Result<Sent, GitError> {
        // A branch made from one of the server follows it, and what is sent must not go there.
        let following = self.repository().following(branch)?.filter(|it| it.name == branch);
        let is_new = following.as_ref().is_none_or(|it| it.is_gone);
        // Asked before, as the copy of it that is here changes along with the server.
        let had_all = match &following {
            Some(it) if !is_new => {
                self.repository().apart(&format!("refs/heads/{branch}"), &it.reference)?.0 == 0
            }
            _ => false,
        };
        let remote = match following {
            Some(following) => following.remote,
            None => self.repository().main_remote(branch)?,
        };
        let reference = format!("refs/heads/{branch}");
        let lease = over.map(|over| format!("--force-with-lease={reference}:{over}"));
        let what = format!("{reference}:{reference}");
        let mut arguments = vec!["push", "--progress"];
        arguments.extend(is_new.then_some("--set-upstream"));
        arguments.extend(lease.as_deref());
        arguments.extend([remote.as_str(), &what]);
        let verb = if over.is_some() { "Forçar envio de" } else { "Enviar" };
        self.online(network, &format!("{verb} {branch} para {remote}"), &arguments)?;
        Ok(Sent { remote, is_new, had_all })
    }

    /// There is no way back from this one: it is not on this computer.
    pub fn delete_remote_branch(
        &self,
        network: &Network,
        remote: &str,
        name: &str,
    ) -> Result<(), GitError> {
        let branch = format!("refs/heads/{name}");
        let arguments = ["push", "--progress", "--delete", remote, &branch];
        self.online(network, &format!("Excluir {name} de {remote}"), &arguments)
    }

    fn check_nothing_left(&self) -> Result<(), GitError> {
        let status = self.repository().status()?;
        match status.operation.is_some() || !status.conflicts.is_empty() {
            true => Err(GitError::OperationLeft),
            false => Ok(()),
        }
    }

    fn followed(&self, branch: &str) -> Result<Following, GitError> {
        let following = self.repository().following(branch)?.filter(|it| !it.is_gone);
        following.ok_or_else(|| GitError::NoUpstream(branch.to_owned()))
    }

    /// `None` when it already has everything.
    fn forward(&self, branch: &str, following: &Following) -> Result<Option<Forward>, GitError> {
        let repository = self.repository();
        let apart = repository.apart(&format!("refs/heads/{branch}"), &following.reference)?;
        match apart {
            (_, 0) => return Ok(None),
            (0, _) => {}
            _ => return Err(GitError::Diverged(branch.to_owned())),
        }
        let mut folders = repository.other_folders()?.into_iter();
        if let Some((folder, _)) = folders.find(|(_, it)| it == branch) {
            return Err(GitError::BranchElsewhere(branch.to_owned(), folder));
        }
        let (name, to) = (branch.to_owned(), following.reference.clone());
        Ok(Some(Forward { name, to, commits: apart.1 }))
    }

    /// Joins what came with the branch that is checked out, and moves the others forward.
    fn join(
        &self,
        label: String,
        branch: &str,
        following: &Following,
        mode: PullMode,
        others: Vec<Forward>,
    ) -> Result<Pulled, GitError> {
        let repository = self.repository();
        let target = following.reference.as_str();
        let (mine, theirs) = repository.apart("HEAD", target)?;
        if theirs == 0 && others.is_empty() {
            return Ok(Pulled::default());
        }
        let changes = Changes::incoming(repository, target)?;
        if !changes.in_the_way.is_empty() {
            return Err(GitError::ChangesInTheWay(changes.in_the_way));
        }
        let forwards: Vec<_> = others.iter().collect();
        let entry = match mode {
            _ if theirs == 0 => {
                self.perform(label, &[], |runner| move_forward(runner, &forwards))?
            }
            _ if mine == 0 => self.perform_moving(label, &[], |runner| {
                move_forward(runner, &forwards)?;
                merge(runner, "--ff-only", target)
            })?,
            PullMode::OnlyForward => return Err(GitError::Diverged(branch.to_owned())),
            PullMode::Merge if !repository.status()?.staged.is_empty() => {
                return Err(GitError::StagedLeft);
            }
            PullMode::Merge => self.perform_moving(label, &[], |runner| {
                move_forward(runner, &forwards)?;
                merge(runner, "--ff", target)
            })?,
            PullMode::Rebase => {
                let message = format!("--message=Antes de puxar {branch}");
                self.perform_moving(label, &changes.known, |runner| {
                    move_forward(runner, &forwards)?;
                    match changes.known.is_empty() {
                        true => rebase(runner, target),
                        false => aside(runner, &message, |runner| rebase(runner, target)),
                    }
                })?
            }
        };
        let mut received: Vec<_> = others.into_iter().map(|it| (it.name, it.commits)).collect();
        received.extend((theirs > 0).then(|| (branch.to_owned(), theirs)));
        let conflicts = repository.status()?.conflicts.len();
        Ok(Pulled { received, conflicts, left: Vec::new(), entry: Some(entry) })
    }
}

/// In a single go: all of them or none.
fn move_forward(runner: &mut Runner<'_>, branches: &[&Forward]) -> Result<(), GitError> {
    if branches.is_empty() {
        return Ok(());
    }
    let mut lines = String::new();
    for Forward { name, to, .. } in branches {
        let hash = |name: &str| {
            let hash = runner.repository().run(["rev-parse", "--verify", name])?;
            Ok::<_, GitError>(String::from_utf8_lossy(&hash).trim().to_owned())
        };
        let name = format!("refs/heads/{name}");
        lines += &format!("update {name} {} {}\n", hash(to)?, hash(&name)?);
    }
    let arguments = ["update-ref", "-m", "pull: Fast-forward", "--stdin"];
    runner.run_with(arguments, lines.as_bytes()).map(|_| ())
}

/// With conflicts, it stays halfway for the user to join the two sides.
fn merge(runner: &mut Runner<'_>, how: &str, target: &str) -> Result<(), GitError> {
    let quiet = ["-c", "merge.autoStash=false", "merge", "-q", "--no-edit"];
    let Err(error) = runner.run(quiet.into_iter().chain([how, target])) else { return Ok(()) };
    match conflicts(runner.repository())?.is_empty() {
        true => Err(error),
        false => Ok(()),
    }
}

/// With conflicts, nothing changes: a commit at a time, they need a screen of their own.
fn rebase(runner: &mut Runner<'_>, target: &str) -> Result<(), GitError> {
    let quiet = ["-c", "rebase.autoStash=false", "rebase", "-q", target];
    let Err(error) = runner.run(quiet) else { return Ok(()) };
    let files = conflicts(runner.repository())?;
    let operation = runner.repository().operation()?.map(|it| it.kind);
    if matches!(operation, Some(OperationKind::Rebase { .. })) {
        runner.run(["rebase", "--abort"])?;
    }
    Err(if files.is_empty() { error } else { GitError::RebaseConflicts(files) })
}

fn conflicts(repository: &Repository) -> Result<Vec<PathBuf>, GitError> {
    Ok(repository.status()?.conflicts.into_iter().map(|change| change.path).collect())
}
