//! Going to another branch, and making, renaming and deleting them.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use super::{
    super::git::{Change, ChangeKind, GitError, Repository},
    Engine, Entry, Runner,
};

/// Where to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Branch(String),
    /// Its local branch, that is made when there is none.
    Remote {
        remote: String,
        name: String,
    },
    /// Out of any branch.
    Commit(String),
}

impl Place {
    /// As the user reads it.
    pub fn name(&self) -> String {
        match self {
            Self::Branch(name) => name.clone(),
            Self::Remote { name, .. } => name.clone(),
            Self::Commit(hash) => hash.get(..7).unwrap_or(hash).to_owned(),
        }
    }

    /// With the server that it is on.
    pub fn full_name(&self) -> String {
        match self {
            Self::Remote { remote, name } => format!("{remote}/{name}"),
            _ => self.name(),
        }
    }

    /// As Git knows it, without mistaking it for a tag of the same name.
    pub fn reference(&self) -> String {
        match self {
            Self::Branch(name) => format!("refs/heads/{name}"),
            Self::Remote { remote, name } => format!("refs/remotes/{remote}/{name}"),
            Self::Commit(hash) => hash.clone(),
        }
    }
}

/// What to do with the changes that no commit has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carry {
    /// Take them along. When one would be lost, go nowhere and tell which ones.
    IfItFits,
    /// Put them all away first.
    PutAway,
    /// Join them with what the other place has. There may be conflicts, and then they also stay in
    /// the list of stashes.
    Join,
}

/// The changes there are, and which of them are in the way.
pub(super) struct Changes {
    /// The ones that Git knows.
    pub known: Vec<PathBuf>,
    new: Vec<PathBuf>,
    pub in_the_way: Vec<PathBuf>,
    /// Among those, the ones that Git does not know. It would write over them or stop halfway.
    pub unknown_in_the_way: Vec<PathBuf>,
}

impl Changes {
    /// `target` is the commit to go to. It is relative to what is checked out.
    pub fn find(repository: &Repository, target: &str) -> Result<Self, GitError> {
        Self::between(repository, &["HEAD", target])
    }

    /// `target` is the commit to join: what matters is what it changed since the two went apart.
    pub fn incoming(repository: &Repository, target: &str) -> Result<Self, GitError> {
        if repository.head()?.is_none() {
            // Everything comes.
            let nothing = repository.run(["hash-object", "-t", "tree", "/dev/null"])?;
            let nothing = String::from_utf8_lossy(&nothing).trim().to_owned();
            return Self::between(repository, &[&nothing, target]);
        }
        Self::between(repository, &[&format!("HEAD...{target}")])
    }

    /// About what changes between two places, as `git diff` takes them.
    pub fn between(repository: &Repository, places: &[&str]) -> Result<Self, GitError> {
        let status = repository.status()?;
        if status.operation.is_some() || !status.conflicts.is_empty() {
            return Err(GitError::OperationLeft);
        }
        let paths = |changes: &[Change]| {
            let paths = changes.iter().flat_map(|it| it.original.iter().chain([&it.path]));
            paths.cloned().collect::<Vec<_>>()
        };
        let (new, changed): (Vec<_>, Vec<_>) =
            status.changes.into_iter().partition(|change| change.kind == ChangeKind::Untracked);
        let known: BTreeSet<_> = paths(&status.staged).into_iter().chain(paths(&changed)).collect();
        let (mut differ, mut come) = (Vec::new(), Vec::new());
        if !places.contains(&"HEAD") || repository.head()?.is_some() {
            let compare = |filter| {
                let (names, renames) = ("--name-only", "--no-renames");
                let options = ["diff", names, renames, "-z", filter];
                repository.paths(options.iter().chain(places).chain(&["--"]))
            };
            differ = compare("--diff-filter=MDT")?;
            come = compare("--diff-filter=A")?;
        }
        // Also the ones that Git ignores: it would write over them without a word.
        let mut unknown_in_the_way = BTreeSet::new();
        for file in &come {
            unknown_in_the_way.extend(in_the_place_of(repository, file)?);
        }
        if !unknown_in_the_way.is_empty() {
            // Both sides may have made the same file. Then it is not lost, and Git joins the two.
            let clean: BTreeSet<_> = repository.paths(["ls-files", "-z"])?.into_iter().collect();
            unknown_in_the_way.retain(|it| !clean.contains(it) && !known.contains(it));
        }
        let unknown_in_the_way: Vec<_> = unknown_in_the_way.into_iter().collect();
        // One of the two may be a folder where the other has a file.
        let (differ, come) = (BTreeSet::from_iter(differ), BTreeSet::from_iter(come));
        let is_in_the_way = |it: &&PathBuf| {
            let inside = come.range::<PathBuf, _>(*it..).next();
            differ.contains(*it)
                || it.ancestors().any(|folder| come.contains(folder))
                || inside.is_some_and(|new| new.starts_with(it))
        };
        let mut in_the_way: Vec<_> = known.iter().filter(is_in_the_way).cloned().collect();
        in_the_way.extend(unknown_in_the_way.iter().cloned());
        let known = known.into_iter().collect();
        Ok(Self { known, new: paths(&new), in_the_way, unknown_in_the_way })
    }
}

impl Engine {
    /// Goes to another branch or commit.
    pub fn switch(&self, place: &Place, carry: Carry) -> Result<Entry, GitError> {
        let repository = self.repository();
        let label = format!("Mudar para {}", place.name());
        let (target, arguments): (_, Vec<String>) = match place {
            Place::Remote { name, .. } if exists(repository, name) => {
                return self.switch(&Place::Branch(name.clone()), carry);
            }
            Place::Branch(name) => {
                self.check_not_open(name)?;
                (format!("refs/heads/{name}"), vec![name.clone()])
            }
            Place::Remote { remote, name } => {
                let (new, from) = ("-b".to_owned(), format!("{remote}/{name}"));
                (format!("refs/remotes/{from}"), vec![new, name.clone(), "--track".into(), from])
            }
            Place::Commit(hash) => (hash.clone(), vec!["--detach".into(), hash.clone()]),
        };
        self.travel(label, &target, carry, &arguments)
    }

    /// Makes a branch at `from` or, without it, at what is checked out. Follows nothing on a server.
    pub fn create_branch(
        &self,
        name: &str,
        from: Option<&str>,
        switch: bool,
        carry: Carry,
    ) -> Result<Entry, GitError> {
        self.check_new(name)?;
        let label = format!("Criar branch {name}");
        match (from, switch) {
            // Not a commit to go to, so nothing can be in the way.
            (None, true) => self.perform_moving(label, &[], |runner| {
                runner.run(["checkout", "-q", "-b", name]).map(|_| ())
            }),
            (Some(from), true) => {
                let arguments = ["-b", name, "--no-track", from].map(str::to_owned);
                self.travel(label, from, carry, &arguments)
            }
            (None, false) if self.repository().head()?.is_none() => Err(GitError::NoCommits),
            (from, false) => self.perform(label, &[], |runner| {
                let from = from.unwrap_or("HEAD");
                runner.run(["branch", "--no-track", name, from]).map(|_| ())
            }),
        }
    }

    pub fn rename_branch(&self, name: &str, to: &str) -> Result<Entry, GitError> {
        self.check_new(to)?;
        self.perform(format!("Renomear {name} para {to}"), &[], |runner| {
            runner.run(["branch", "-m", name, to]).map(|_| ())
        })
    }

    /// Even when no other branch has its commits: going back brings it back.
    pub fn delete_branch(&self, name: &str) -> Result<Entry, GitError> {
        if self.repository().status()?.branch.as_deref() == Some(name) {
            return Err(GitError::BranchInUse(name.to_owned()));
        }
        self.check_not_open(name)?;
        self.perform(format!("Excluir branch {name}"), &[], |runner| {
            runner.run(["branch", "-q", "-D", name]).map(|_| ())
        })
    }

    pub(super) fn check_new(&self, name: &str) -> Result<(), GitError> {
        if self.repository().run(["check-ref-format", "--branch", name]).is_err() {
            return Err(GitError::BadBranchName(name.to_owned()));
        }
        match exists(self.repository(), name) {
            true => Err(GitError::BranchExists(name.to_owned())),
            false => Ok(()),
        }
    }

    /// What `carry` can take to this commit. When it cannot take something, tells which files.
    pub(super) fn changes_to(&self, target: &str, carry: Carry) -> Result<Changes, GitError> {
        let changes = Changes::find(self.repository(), target)?;
        // Putting away does not take what is ignored, and joining cannot join two new files.
        let blocks = match carry {
            Carry::IfItFits => &changes.in_the_way,
            Carry::PutAway => {
                let is_ignored = |it: &&PathBuf| !changes.new.contains(it);
                &changes.unknown_in_the_way.iter().filter(is_ignored).cloned().collect()
            }
            Carry::Join => &changes.unknown_in_the_way,
        };
        if !blocks.is_empty() {
            return Err(GitError::ChangesInTheWay(blocks.clone()));
        }
        Ok(changes)
    }

    /// Runs `git checkout` with these arguments, which go to the commit `target`.
    fn travel(
        &self,
        label: String,
        target: &str,
        carry: Carry,
        arguments: &[String],
    ) -> Result<Entry, GitError> {
        let changes = self.changes_to(target, carry)?;
        self.carrying(label, changes, &[], carry, |runner| {
            let arguments = arguments.iter().map(String::as_str);
            runner.run(["checkout", "-q"].into_iter().chain(arguments).chain(["--"])).map(|_| ())
        })
    }

    /// Does what goes to another commit, with the changes put where `carry` says. `files` are others
    /// that it may write over.
    pub(super) fn carrying(
        &self,
        label: String,
        changes: Changes,
        files: &[PathBuf],
        carry: Carry,
        act: impl FnOnce(&mut Runner<'_>) -> Result<(), GitError>,
    ) -> Result<Entry, GitError> {
        let message = format!("--message=Antes de {}", lowercase_first(&label));
        match carry {
            Carry::PutAway if !(changes.known.is_empty() && changes.new.is_empty()) => {
                let files = [&changes.known, &changes.new, files].concat();
                self.perform_moving(label, &files, |runner| {
                    let push = ["stash", "push", "-q", "--include-untracked", &message];
                    runner.run_with_patterns(push)?;
                    act(runner)
                })
            }
            Carry::Join if !changes.known.is_empty() => {
                let files = [&changes.known, files].concat();
                self.perform_moving(label, &files, |runner| aside(runner, &message, act))
            }
            _ => self.perform_moving(label, files, act),
        }
    }
}

/// Does it with the changes that Git knows put away, and joins them with how it was left. With
/// conflicts, they also stay in the list of stashes.
pub(super) fn aside(
    runner: &mut Runner<'_>,
    message: &str,
    act: impl FnOnce(&mut Runner<'_>) -> Result<(), GitError>,
) -> Result<(), GitError> {
    runner.run_with_patterns(["stash", "push", "-q", message])?;
    act(runner)?;
    // What was staged goes back to being staged, if it fits.
    if runner.run(["stash", "apply", "-q", "--index"]).is_err()
        && let Err(error) = runner.run(["stash", "apply", "-q"])
    {
        return match runner.repository().status()?.conflicts.is_empty() {
            true => Err(error),
            false => Ok(()),
        };
    }
    runner.run(["stash", "drop", "-q"]).map(|_| ())
}

/// What there is where this file has to come: a file with the same name, one where it needs a folder,
/// or the ones that Git does not know in a folder with its name.
fn in_the_place_of(repository: &Repository, file: &Path) -> Result<Vec<PathBuf>, GitError> {
    let about = |path: &Path| repository.root().join(path).symlink_metadata();
    let folders = file.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty());
    for folder in folders {
        if about(folder).is_ok_and(|it| !it.is_dir()) {
            return Ok(vec![folder.to_path_buf()]);
        }
    }
    match about(file) {
        Ok(it) if it.is_dir() => {
            let arguments = ["ls-files", "--others", "-z", "--"].map(Path::new);
            repository.paths(arguments.into_iter().chain([file]))
        }
        Ok(_) => Ok(vec![file.to_path_buf()]),
        Err(_) => Ok(Vec::new()),
    }
}

pub(super) fn exists(repository: &Repository, name: &str) -> bool {
    let name = format!("refs/heads/{name}");
    repository.run(["show-ref", "--verify", "--quiet", &name]).is_ok()
}

fn lowercase_first(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_lowercase);
    first.chain(letters).collect()
}
