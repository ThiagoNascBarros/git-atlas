//! Other folders for the same repository.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    super::git::{GitError, Leaving},
    Direction, Engine, Entry, Runner,
    state::Delta,
};

/// A folder to make, and what it will have checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWorktree {
    pub folder: PathBuf,
    pub branch: String,
    /// The branch does not exist yet, and starts from what is checked out here.
    pub is_new: bool,
}

impl Engine {
    pub fn add_worktree(&self, new: &NewWorktree) -> Result<Entry, GitError> {
        let NewWorktree { folder, branch, is_new } = new;
        match is_new {
            true => self.check_new(branch)?,
            false if self.repository().status()?.branch.as_deref() == Some(branch) => {
                let here = self.repository().root().to_owned();
                return Err(GitError::BranchOpen(branch.clone(), here));
            }
            false => self.check_not_open(branch)?,
        }
        check_free(folder)?;
        self.perform(format!("Criar worktree {}", name_of(folder)), &[], |runner| {
            let add = ["worktree", "add", "-q"].map(OsStr::new).into_iter();
            let (folder, branch) = (folder.as_os_str(), OsStr::new(branch));
            if !is_new {
                return runner.run(add.chain([folder, branch])).map(|_| ());
            }
            let as_new = ["--no-track", "-b"].map(OsStr::new).into_iter();
            runner.run(add.chain(as_new).chain([branch, folder, OsStr::new("HEAD")]))?;
            // The branch can only go back along with it.
            let folder = Path::new(folder).canonicalize()?;
            runner.worktree = Some(NewWorktree { folder, ..new.clone() });
            Ok(())
        })
    }

    /// Deletes the folder with all that is in it. `known` is what the user agreed to lose: with
    /// anything else there, nothing is done. There is no way back.
    pub fn remove_worktree(&self, folder: &Path, known: &Leaving) -> Result<Entry, GitError> {
        let repository = self.repository();
        let mut all = repository.worktrees()?.into_iter();
        let worktree = all.find(|it| it.path == folder);
        let worktree = worktree.ok_or_else(|| GitError::WorktreeGone(folder.to_owned()))?;
        if worktree.is_here || worktree.is_main {
            return Err(GitError::WorktreeStays);
        }
        if let Some(reason) = worktree.lock {
            return Err(GitError::WorktreeLocked(reason));
        }
        if repository.leaving(&worktree)? != *known {
            return Err(GitError::WorktreeChanged);
        }
        self.perform(format!("Remover worktree {}", name_of(folder)), &[], |runner| {
            // Git also refuses for a submodule that has nothing to lose, so what it checks was
            // checked here.
            let remove = ["worktree", "remove", "--force"].map(OsStr::new).into_iter();
            runner.run(remove.chain([folder.as_os_str()])).map(|_| ())
        })
    }

    /// Nothing goes back over what is only in the folder that came along. Tells the branch that is
    /// open there, and that leaves with it.
    pub(super) fn check_worktree<'a>(
        &self,
        delta: &'a Delta,
        direction: Direction,
    ) -> Result<Option<&'a str>, GitError> {
        let Some((folder, branch)) = delta.worktree() else { return Ok(None) };
        if direction == Direction::Forward {
            return check_free(&folder).map(|()| None);
        }
        let Some(there) = self.repository().worktrees()?.into_iter().find(|it| it.path == folder)
        else {
            return Ok(None);
        };
        let has_more = !there.is_missing && !self.repository().at(&folder).ignored()?.is_empty();
        if has_more
            || there.branch.as_deref() != Some(branch)
            || self.repository().leaving(&there)? != Leaving::default()
        {
            return Err(GitError::FolderFirst(folder));
        }
        match there.lock {
            Some(reason) => Err(GitError::WorktreeLocked(reason)),
            None => Ok(Some(branch)),
        }
    }

    /// Two folders with the same branch would each undo what the other does.
    pub(super) fn check_not_open(&self, branch: &str) -> Result<(), GitError> {
        match self.repository().branch_elsewhere(branch)? {
            Some(folder) => Err(GitError::BranchOpen(branch.to_owned(), folder)),
            None => Ok(()),
        }
    }
}

impl Delta {
    pub(super) fn folder_left(&self, direction: Direction) -> Option<PathBuf> {
        self.worktree().filter(|_| direction == Direction::Back).map(|(folder, _)| folder)
    }

    /// Before its branch leaves. The engine saw that nothing is lost.
    pub(super) fn leave_worktree(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        let Some(folder) = self.folder_left(direction) else { return Ok(()) };
        if runner.repository().worktrees()?.iter().any(|it| it.path == folder) {
            let remove = ["worktree", "remove", "--force"].map(OsStr::new).into_iter();
            runner.run(remove.chain([folder.as_os_str()]))?;
        }
        Ok(())
    }

    /// After its branch came.
    pub(super) fn bring_worktree(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        let new = self.worktree().filter(|_| direction == Direction::Forward);
        let Some((folder, branch)) = new else { return Ok(()) };
        let add = ["worktree", "add", "-q"].map(OsStr::new).into_iter();
        runner.run(add.chain([folder.as_os_str(), OsStr::new(branch)])).map(|_| ())
    }
}

fn check_free(folder: &Path) -> Result<(), GitError> {
    let is_free = match fs::read_dir(folder) {
        Ok(mut files) => files.next().is_none(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    };
    if is_free { Ok(()) } else { Err(GitError::FolderTaken(folder.to_owned())) }
}

fn name_of(folder: &Path) -> String {
    folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned()
}
