//! Everything that writes in a repository goes through here: one write at a time, with a journal of
//! the exact commands and with what it takes to go back.

mod bisect;
mod branches;
mod commit;
mod commits;
mod conflicts;
mod copies;
mod flow;
mod ignore;
mod journal;
mod lfs;
mod merge;
mod operation;
mod rebase;
mod remake;
mod remote;
mod remotes;
mod rewrite;
mod runner;
mod settings;
mod stash;
mod state;
mod submodules;
mod tags;
#[cfg(test)]
mod tests;
mod worktrees;

use std::{
    ffi::OsStr,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
};

use jiff::Timestamp;

use self::{
    copies::{Copies, remove_empty_folders},
    journal::{Journal, close_to_others},
    state::State,
};
use super::git::{
    Change, ChangeKind, DiffSource, GitError, LineAction, Lines, Network, Repository,
};

pub use self::{
    branches::{Carry, Place},
    commit::NewCommit,
    commits::{Reset, ResetPreview},
    ignore::{IGNORE_FILE, Ignore},
    journal::{Entry, EntryKind, Failure},
    merge::{Joining, MergeWay},
    rebase::{Step, StepAction},
    remake::{Part, Remade},
    remote::{Pulled, Sent},
    runner::{Command, Runner},
    state::Direction,
    submodules::NewSubmodule,
    worktrees::NewWorktree,
};

/// What something does to the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// Only to the ones it says.
    InPlace,
    /// They go along with the index.
    Moving,
    /// The same, back to how it was before the operation that is halfway.
    Cancelling,
}

/// Writes in a repository. Every method blocks.
#[derive(Debug)]
pub struct Engine {
    repository: Repository,
    folder: PathBuf,
    /// Also keeps the writes of this process one after the other.
    journal: Mutex<Journal>,
    /// An old Git may only read.
    can_write: OnceLock<Result<(), String>>,
}

impl Engine {
    /// Keeps the journal in this folder, which must be only of this repository.
    pub fn new(repository: Repository, folder: PathBuf) -> Self {
        let journal = Mutex::new(Journal::new(&folder));
        Self { repository, folder, journal, can_write: OnceLock::new() }
    }

    pub fn repository(&self) -> &Repository {
        &self.repository
    }

    /// Does something that can be undone. `files` are the ones of the work tree that it may change:
    /// they are copied before. When it fails, everything goes back to how it was.
    pub fn perform(
        &self,
        label: impl Into<String>,
        files: &[PathBuf],
        act: impl FnOnce(&mut Runner<'_>) -> Result<(), GitError>,
    ) -> Result<Entry, GitError> {
        self.perform_with(label.into(), files, How::InPlace, act)
    }

    /// The same, for what goes to another commit: what changes in the index also changes in the work
    /// tree. Only the files with changes of the user have to be in `files`.
    pub fn perform_moving(
        &self,
        label: impl Into<String>,
        files: &[PathBuf],
        act: impl FnOnce(&mut Runner<'_>) -> Result<(), GitError>,
    ) -> Result<Entry, GitError> {
        self.perform_with(label.into(), files, How::Moving, act)
    }

    fn perform_with(
        &self,
        label: String,
        files: &[PathBuf],
        how: How,
        act: impl FnOnce(&mut Runner<'_>) -> Result<(), GitError>,
    ) -> Result<Entry, GitError> {
        self.alone(|journal, copies| {
            let before = State::read(&self.repository, files, copies)?;
            let mut runner = Runner::new(&self.repository);
            let result = act(&mut runner);
            let (result, after) = match State::read_after(&self.repository, files, copies) {
                Ok(after) => (result, after),
                // Without knowing what became of the files, all of them go back.
                Err(error) => {
                    let after = State::read(&self.repository, &[], copies)?;
                    (result.and(Err(error)), after)
                }
            };
            let mut delta = before.delta(&after, how != How::InPlace);
            delta.add_worktree(runner.worktree.take());
            delta.add_inner(runner.inner.take());
            let kind = EntryKind::Do;
            let mut entry = Entry {
                id: journal.next_id(),
                time: Timestamp::now(),
                kind,
                label,
                commands: Vec::new(),
                can_undo: before.operation == after.operation
                    && (after.operation.is_none() || before.commit() == after.commit()),
                since: None,
                is_halfway: after.operation.is_some(),
                notice: runner.take_notice(),
                error: None,
                before: before.digest(),
                after: after.digest(),
                delta,
            };
            let result = result.map_err(|error| {
                let delta = std::mem::take(&mut entry.delta);
                let back = delta.apply(Direction::Back, &mut runner, copies);
                entry.after.clone_from(&entry.before);
                entry.can_undo = false;
                match back {
                    Ok(()) => error,
                    Err(second) => GitError::Unexpected(format!(
                        "{error}\nTambém não foi possível voltar atrás: {second}"
                    )),
                }
            });
            if result.is_ok() {
                let states = (before, &after);
                let missing = self.follow_operation(journal, copies, states, how, &mut entry)?;
                match missing {
                    Some(index) if index.is_only_index() => {
                        index.apply_index(Direction::Back, &mut runner)?;
                    }
                    Some(all) => all.apply(Direction::Back, &mut runner, copies)?,
                    None => {}
                }
            }
            entry.commands = runner.into_commands();
            entry.error = result.as_ref().err().map(Failure::from);
            journal.add(entry.clone(), copies)?;
            result.map(|()| entry)
        })
    }

    /// Runs what talks to a server. Others may write meanwhile, and there is nothing to undo.
    fn online(
        &self,
        network: &Network,
        label: &str,
        arguments: &[impl AsRef<OsStr>],
    ) -> Result<(), GitError> {
        self.online_with(network, label, &[arguments], |results| results.into_iter().collect())
    }

    /// The same for several commands. A failure does not stop the others, and `join` makes one
    /// result of all of them.
    fn online_with(
        &self,
        network: &Network,
        label: &str,
        each: &[&[impl AsRef<OsStr>]],
        join: impl FnOnce(Vec<Result<(), GitError>>) -> Result<(), GitError>,
    ) -> Result<(), GitError> {
        self.check_can_write()?;
        let run = |arguments: &&[_]| self.talk(network, arguments);
        let (commands, results): (Vec<_>, Vec<_>) = each.iter().map(run).unzip();
        let result = join(results);
        self.alone(|journal, copies| {
            let label = label.to_owned();
            let (id, stopped) = (journal.next_id(), self.repository.operation()?.is_some());
            let entry = Entry::without_way_back(id, label, commands, stopped, &result);
            Ok(journal.add(entry, copies)?)
        })?;
        result
    }

    /// Only runs it. The journal is for who asked.
    fn talk(
        &self,
        network: &Network,
        arguments: &[impl AsRef<OsStr>],
    ) -> (Command, Result<(), GitError>) {
        let mut git = self.repository.command();
        git.args(arguments);
        if arguments.first().is_some_and(|it| it.as_ref() == "lfs") {
            // It finds its files with patterns.
            git.env("GIT_LITERAL_PATHSPECS", "0");
        }
        (Command::from(&git), network.run(&git))
    }

    /// What `undo` would take back.
    pub fn next_undo(&self) -> Result<Option<Entry>, GitError> {
        self.alone(|journal, _| Ok(journal.stacks().0.pop().cloned()))
    }

    /// What `redo` would do again.
    pub fn next_redo(&self) -> Result<Option<Entry>, GitError> {
        self.alone(|journal, _| Ok(journal.stacks().1.pop().cloned()))
    }

    /// Takes back the last thing done. `None` when there is nothing.
    pub fn undo(&self) -> Result<Option<Entry>, GitError> {
        self.go(Direction::Back)
    }

    /// Does again the last thing undone. `None` when there is nothing.
    pub fn redo(&self) -> Result<Option<Entry>, GitError> {
        self.go(Direction::Forward)
    }

    fn go(&self, direction: Direction) -> Result<Option<Entry>, GitError> {
        self.alone(|journal, copies| {
            let (mut undo, mut redo) = journal.stacks();
            let next = match direction {
                Direction::Back => undo.pop(),
                Direction::Forward => redo.pop(),
            };
            let Some(target) = next.cloned() else { return Ok(None) };
            if !target.can_undo {
                return Err(match self.repository.operation()? {
                    Some(_) => GitError::OperationLeft,
                    None => GitError::CannotUndo(target.label),
                });
            }
            let (from, to) = match direction {
                Direction::Back => (&target.after, &target.before),
                Direction::Forward => (&target.before, &target.after),
            };
            let now = State::read(&self.repository, &[], copies)?;
            if now.digest() != *from
                || !now.has_others_of(&target.delta, direction)
                || !target.delta.is_as_left(direction, &self.repository)?
            {
                return Err(GitError::ChangedOutside(target.label));
            }
            let leaves = self.check_worktree(&target.delta, direction)?;
            self.check_inner(&target.delta, direction)?;
            for branch in target.delta.branches(direction).filter(|it| Some(*it) != leaves) {
                self.check_not_open(branch)?;
            }
            let mut runner = Runner::new(&self.repository);
            let result = target.delta.apply(direction, &mut runner, copies);
            let entry = Entry {
                id: journal.next_id(),
                time: Timestamp::now(),
                kind: match direction {
                    Direction::Back => EntryKind::Undo(target.id),
                    Direction::Forward => EntryKind::Redo(target.id),
                },
                label: target.label.clone(),
                notice: runner.take_notice(),
                commands: runner.into_commands(),
                can_undo: false,
                since: None,
                is_halfway: now.operation.is_some(),
                error: result.as_ref().err().map(Failure::from),
                before: from.clone(),
                after: to.clone(),
                delta: Default::default(),
            };
            journal.add(entry.clone(), copies)?;
            result.map(|()| Some(entry))
        })
    }

    /// The folder of the user that went away when this was undone or done again.
    pub fn folder_left(&self, entry: &Entry) -> Result<Option<PathBuf>, GitError> {
        let (id, direction) = match entry.kind {
            EntryKind::Do => return Ok(None),
            EntryKind::Undo(id) => (id, Direction::Back),
            EntryKind::Redo(id) => (id, Direction::Forward),
        };
        let entries = self.entries()?;
        let Some(entry) = entries.iter().find(|it| it.id == id) else { return Ok(None) };
        // The one of a submodule is written from the folder of the project.
        let inner = entry.delta.inner(direction).filter(|(_, _, leaves)| *leaves);
        let folder = entry.delta.folder_left(direction).or(inner.map(|(path, ..)| path));
        Ok(folder.map(|folder| self.repository.root().join(folder)))
    }

    /// Everything that was done, from the oldest to the newest.
    pub fn entries(&self) -> Result<Vec<Entry>, GitError> {
        self.alone(|journal, _| Ok(journal.entries().to_vec()))
    }

    /// Nobody else writes while this runs, not even another window of the app.
    fn alone<T>(
        &self,
        act: impl FnOnce(&mut Journal, &Copies) -> Result<T, GitError>,
    ) -> Result<T, GitError> {
        let mut journal = self.journal.lock().unwrap_or_else(PoisonError::into_inner);
        self.check_can_write()?;
        fs::create_dir_all(&self.folder)?;
        close_to_others(&self.folder, &fs::metadata(&self.folder)?);
        let lock = File::create(self.folder.join("lock"))?;
        // Some network folders have no locks. The one of this process still holds.
        lock.lock().ok();
        journal.load()?;
        act(&mut journal, &Copies::new(self.folder.join("files")))
    }

    fn check_can_write(&self) -> Result<(), GitError> {
        let can_write = self.can_write.get_or_init(|| match self.repository.git().version() {
            Ok(version) if !version.can_write() => Err(version.to_string()),
            _ => Ok(()),
        });
        if let Err(version) = can_write {
            return Err(GitError::TooOld(version.clone()));
        }
        Ok(())
    }

    /// Puts the files, as they are now, in the next commit. For one that was renamed, both names.
    pub fn stage(&self, files: &[PathBuf]) -> Result<Entry, GitError> {
        self.perform(about("Preparar", files), &[], |runner| {
            let arguments = ["update-index", "--add", "--remove", "--replace", "-z", "--stdin"];
            runner.run_with(arguments, &list(files)).map(|_| ())
        })
    }

    /// Takes the files out of the next commit. In the work tree, they stay as they are.
    pub fn unstage(&self, files: &[PathBuf]) -> Result<Entry, GitError> {
        self.perform(about("Retirar", files), &[], |runner| {
            if runner.repository().head()?.is_none() {
                let arguments = ["update-index", "--force-remove", "-z", "--stdin"];
                return runner.run_with(arguments, &list(files)).map(|_| ());
            }
            // There is a limit for the size of a command.
            files.chunks(1_000).try_for_each(|files| {
                let arguments = ["reset", "-q", "HEAD", "--"].map(Path::new);
                let files = files.iter().map(PathBuf::as_path);
                runner.run(arguments.into_iter().chain(files)).map(|_| ())
            })
        })
    }

    /// Leaves the files as they are staged, and without the ones that Git does not know. There is a
    /// copy of each one first, so that `undo` brings them back.
    pub fn discard(&self, changes: &[Change]) -> Result<Entry, GitError> {
        let (mut known, mut new, mut announced) = (Vec::new(), Vec::new(), Vec::new());
        for change in changes {
            match change.kind {
                ChangeKind::Untracked => new.push(change.path.clone()),
                // Git only knows that it will come (`git add -N`).
                ChangeKind::Added | ChangeKind::Renamed => {
                    known.extend(change.original.clone());
                    announced.push(change.path.clone());
                    new.push(change.path.clone());
                }
                _ => known.push(change.path.clone()),
            }
        }
        let root = self.repository().root();
        if let Some(inner) = known.iter().find(|path| root.join(path).join(".git").exists()) {
            return Err(GitError::SubmoduleStays(inner.clone()));
        }
        let files = [known.as_slice(), &new].concat();
        let paths: Vec<_> = changes.iter().map(|change| change.path.clone()).collect();
        self.perform(about("Descartar", &paths), &files, |runner| {
            if !known.is_empty() {
                let arguments = ["checkout-index", "--force", "--index", "-z", "--stdin"];
                runner.run_with(arguments, &list(&known))?;
            }
            if !announced.is_empty() {
                let arguments = ["update-index", "--force-remove", "-z", "--stdin"];
                runner.run_with(arguments, &list(&announced))?;
            }
            // There is a limit for the size of a command.
            for files in new.chunks(1_000) {
                let arguments = ["clean", "-q", "-f", "-x", "--"].map(Path::new);
                let files = files.iter().map(PathBuf::as_path);
                runner.run(arguments.into_iter().chain(files))?;
            }
            let root = runner.repository().root();
            new.iter().for_each(|file| remove_empty_folders(&root.join(file), root));
            Ok(())
        })
    }

    /// Does it only to some lines of a file. `shown` is the patch they were chosen from: if the file
    /// is not like that any more, nothing is done.
    pub fn apply_lines(
        &self,
        source: &DiffSource,
        action: LineAction,
        shown: &str,
        lines: &Lines,
    ) -> Result<Entry, GitError> {
        let path = source.change().path.clone();
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let (verb, files) = match action {
            LineAction::Stage => ("Preparar", vec![]),
            LineAction::Unstage => ("Retirar", vec![]),
            LineAction::Discard => ("Descartar", vec![path]),
        };
        self.perform(format!("{verb} parte de {name}"), &files, |runner| {
            let reverse = action != LineAction::Stage;
            let cut = runner.repository().cut_lines(source, shown, lines, reverse)?;
            let Some(cut) = cut else { return Ok(()) };
            // Whatever the configuration of the user, spaces count.
            let mut arguments =
                vec!["-c", "apply.ignoreWhitespace=no", "apply", "--whitespace=nowarn"];
            if action != LineAction::Discard {
                arguments.push("--cached");
            }
            if reverse {
                arguments.push("--reverse");
            }
            runner.run_with(arguments, &cut).map(|_| ())
        })
    }
}

/// What was done to the files, such as `Preparar a.txt` or `Preparar 3 arquivos`.
fn about(action: &str, files: &[PathBuf]) -> String {
    match files {
        [file] => {
            let name = file.file_name().unwrap_or(file.as_os_str());
            format!("{action} {}", name.to_string_lossy())
        }
        _ => format!("{action} {} arquivos", files.len()),
    }
}

/// Paths as Git reads them from the input.
fn list(files: &[PathBuf]) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;
    files.iter().flat_map(|file| [file.as_os_str().as_bytes(), b"\0"].concat()).collect()
}
