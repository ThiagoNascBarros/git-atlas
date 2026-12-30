//! Fetching, pulling and pushing. What talks to the server runs without the lock, as it may take
//! minutes. Only joining what came with what is here can be undone.

use std::{path::PathBuf, time::Duration};

use jiff::Timestamp;

use super::{
    super::git::{
        Following, GitError, Network, OperationKind, PullMode, Repository, without_password,
    },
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
        let (servers, is_only) = self.servers()?;
        let commands: Vec<_> = servers.iter().map(|it| ["fetch", "--progress", it]).collect();
        let commands: Vec<_> = commands.iter().map(<[&str; 3]>::as_slice).collect();
        self.online_with(network, "Buscar", &commands, |results| {
            if is_only {
                return results.into_iter().collect();
            }
            let results = servers.iter().cloned().zip(results);
            let failures = results.filter_map(|(name, result)| Some((name, result.err()?)));
            GitError::of_servers(failures.collect())
        })
    }

    /// The ones that take part when it is from all of them, and whether there are no others.
    fn servers(&self) -> Result<(Vec<String>, bool), GitError> {
        let names = self.repository().run(["remote"])?;
        let names = String::from_utf8_lossy(&names);
        let all: Vec<_> = names.lines().map(str::to_owned).collect();
        if all.is_empty() {
            return Err(GitError::NoRemote);
        }
        let is_only = all.len() == 1;
        let takes_part = |name: &String| {
            // The second one is how it was called before, and Git still takes it.
            !["skipFetchAll", "skipDefaultUpdate"].iter().any(|key| {
                let key = format!("remote.{name}.{key}");
                let value = self.repository().run(["config", "--get", "--type=bool", &key]);
                value.is_ok_and(|value| value.trim_ascii() == b"true")
            })
        };
        Ok((all.into_iter().filter(takes_part).collect(), is_only))
    }

    /// The same, from one of them.
    pub fn fetch_from(&self, network: &Network, remote: &str) -> Result<(), GitError> {
        let label = format!("Buscar de {remote}");
        self.online(network, &label, &["fetch", "--progress", remote])
    }

    /// The same as `fetch`, for when nobody asked: only if the last one is older than `age`, and
    /// without going to the journal. The servers in `except` stay out. Tells whether it went.
    pub fn fetch_quietly(
        &self,
        network: &Network,
        age: Duration,
        except: &[String],
    ) -> Result<bool, GitError> {
        self.check_can_write()?;
        let last = self.repository().last_fetch();
        // A clock that went back does not stop it.
        let is_recent = last.is_some_and(|last| {
            let passed = Timestamp::now().duration_since(last).unsigned_abs();
            passed < age
        });
        if is_recent {
            return Ok(false);
        }
        let (mut servers, is_only) = match self.servers() {
            Err(GitError::NoRemote) => return Ok(false),
            servers => servers?,
        };
        servers.retain(|name| !except.contains(name));
        if servers.is_empty() {
            return Ok(false);
        }
        let mut failures = Vec::new();
        for name in servers {
            let mut git = self.repository().command();
            // Cleaning up may take long, and is for when the user is waiting anyway.
            git.args(["-c", "gc.auto=0", "-c", "maintenance.auto=false", "fetch", &name]);
            match network.run(&git) {
                Err(error) if is_only => return Err(error),
                result => failures.extend(result.err().map(|error| (name, error))),
            }
        }
        GitError::of_servers(failures).map(|()| true)
    }

    /// Brings what the server has in this branch, that may not be the one that is checked out.
    pub fn pull(
        &self,
        network: &Network,
        branch: &str,
        mode: PullMode,
    ) -> Result<Pulled, GitError> {
        self.pull_from(network, branch, mode, || self.followed(branch))
    }

    /// The same, from where the branch is sent, that refused it.
    pub fn pull_before_push(
        &self,
        network: &Network,
        branch: &str,
        mode: PullMode,
    ) -> Result<Pulled, GitError> {
        self.pull_from(network, branch, mode, || self.repository().destination(branch))
    }

    fn pull_from(
        &self,
        network: &Network,
        branch: &str,
        mode: PullMode,
        find: impl Fn() -> Result<Following, GitError>,
    ) -> Result<Pulled, GitError> {
        let is_current = self.repository().status()?.branch.as_deref() == Some(branch);
        if is_current {
            self.check_nothing_left()?;
        }
        self.fetch_from(network, &find()?.remote)?;
        // The fetch may have found out that it left, or that it is there.
        let following = Some(find()?).filter(|it| !it.is_gone);
        let following = following.ok_or_else(|| GitError::NoUpstream(branch.to_owned()))?;
        let label = format!("Puxar {branch}");
        if is_current {
            return self.take_in(label, branch, &following, mode, Vec::new());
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
        let status = self.repository().status()?;
        let is_behind = references.current().is_some_and(|branch| branch.behind > 0);
        // Before the first commit, there is nothing to count.
        let current = status.branch.filter(|_| is_behind || !status.has_commits);
        let following = match current {
            Some(branch) => {
                let following = self.repository().following(&branch)?;
                following.filter(|it| !it.is_gone).map(|it| (branch, it))
            }
            None => None,
        };
        let mut pulled = match following {
            Some((branch, following)) => {
                self.take_in(label, &branch, &following, mode, forwards)?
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
        let repository = self.repository();
        let status = repository.status()?;
        if !status.has_commits && status.branch.as_deref() == Some(branch) {
            return Err(GitError::NothingToSend);
        }
        let there = repository.destination(branch)?;
        // Asked before, as the copy of it that is here changes along with the server.
        let is_new = there.is_gone;
        let had_all =
            !is_new && repository.apart(&format!("refs/heads/{branch}"), &there.reference)?.0 == 0;
        // What it receives from stays, also when it is not where this goes.
        let is_followed = repository.following(branch)?.is_some_and(|it| {
            !it.is_gone
                && (it.name == branch
                    || repository.push_remote(branch).is_some_and(|remote| remote != it.remote))
        });
        let remote = there.remote;
        let reference = format!("refs/heads/{branch}");
        let lease = over.map(|over| format!("--force-with-lease={reference}:{over}"));
        let what = format!("{reference}:{reference}");
        let mut arguments = vec!["push", "--progress"];
        arguments.extend((!is_followed).then_some("--set-upstream"));
        arguments.extend(lease.as_deref());
        arguments.extend([remote.as_str(), &what]);
        let verb = if over.is_some() { "Forçar envio de" } else { "Enviar" };
        let shown = without_password(&remote);
        self.online(network, &format!("{verb} {branch} para {shown}"), &arguments)?;
        let remote = shown;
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
        match self.online(network, &format!("Excluir {name} de {remote}"), &arguments) {
            // Someone else was faster.
            Err(GitError::AlreadyGone) => Ok(()),
            result => result,
        }
    }

    fn check_nothing_left(&self) -> Result<(), GitError> {
        let status = self.repository().status()?;
        match status.operation.is_some() || !status.conflicts.is_empty() {
            true => Err(GitError::OperationLeft),
            false => Ok(()),
        }
    }

    fn followed(&self, branch: &str) -> Result<Following, GitError> {
        let following = self.repository().following(branch)?;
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
    fn take_in(
        &self,
        label: String,
        branch: &str,
        following: &Following,
        mode: PullMode,
        others: Vec<Forward>,
    ) -> Result<Pulled, GitError> {
        let repository = self.repository();
        let target = following.reference.as_str();
        let (mine, theirs) = match repository.head()? {
            Some(_) => repository.apart("HEAD", target)?,
            None => (0, repository.count(target)?),
        };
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

/// With conflicts, it stops for the user to solve them.
fn merge(runner: &mut Runner<'_>, how: &str, target: &str) -> Result<(), GitError> {
    // The message already has the list of commits, for who wants it.
    let quiet = ["-c", "merge.autoStash=false", "-c", "merge.log=false"];
    let mut merge = quiet.to_vec();
    merge.extend(["merge", "-q", "--no-edit", how]);
    let message;
    // Only going forward makes no commit.
    if how != "--ff-only" {
        message = format!("--message={}", message_for(runner.repository(), target)?);
        merge.push(&message);
    }
    merge.push(target);
    runner.may_stop(|runner| runner.run(merge).map(|_| ()))
}

/// Git would tell the whole name, that it gets so that no other branch is taken for this one.
fn message_for(repository: &Repository, target: &str) -> Result<String, GitError> {
    let text = |output: Vec<u8>| String::from_utf8_lossy(&output).trim_end().to_owned();
    let name = target.strip_prefix("refs/remotes/").unwrap_or(target);
    let hash = text(repository.run(["rev-parse", "--verify", target])?);
    let about = format!("{hash}\t\tremote-tracking branch '{name}' of .\n");
    let mut command = repository.command();
    command.arg("fmt-merge-msg");
    Ok(text(repository.finish(command, about.as_bytes())?))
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
