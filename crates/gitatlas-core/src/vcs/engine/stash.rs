//! Putting changes away and bringing them back.

use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use super::{
    super::git::{Change, ChangeKind, GitError, Repository, Stash},
    Engine, Entry, Runner, list,
};

impl Engine {
    /// Puts the changes away. `chosen` is only for those files, and without it goes everything that
    /// Git knows and, with `new_files`, also what it does not.
    pub fn stash(
        &self,
        message: &str,
        new_files: bool,
        chosen: Option<&[PathBuf]>,
    ) -> Result<Entry, GitError> {
        let status = self.repository().status()?;
        let is_chosen = |change: &&Change| {
            let is_one = |path: &PathBuf| chosen.is_none_or(|chosen| chosen.contains(path));
            is_one(&change.path) || change.original.iter().any(is_one)
        };
        let goes = |change: &&Change| new_files || change.kind != ChangeKind::Untracked;
        let files: BTreeSet<_> = [&status.staged, &status.changes]
            .into_iter()
            .flatten()
            .filter(is_chosen)
            .filter(goes)
            .flat_map(|change| change.original.iter().chain([&change.path]))
            // Another repository in here stays where it is.
            .filter(|path| !is_folder(self.repository(), path))
            .cloned()
            .collect();
        if files.is_empty() {
            return Err(GitError::NothingToStash);
        }
        let files: Vec<_> = files.into_iter().collect();
        let label = match message {
            "" => "Guardar alterações".to_owned(),
            message => format!("Guardar: {message}"),
        };
        self.perform(label, &files, |runner| {
            let before = runner.repository().stashes()?.len();
            let mut arguments: Vec<OsString> = ["stash", "push", "-q"].map(Into::into).into();
            if new_files {
                arguments.push("--include-untracked".into());
            }
            if !message.is_empty() {
                arguments.push(format!("--message={message}").into());
            }
            let aside = match chosen {
                Some(_) => {
                    arguments.push("--".into());
                    arguments.extend(files.iter().map(|file| {
                        let mut literal = OsString::from(":(top,literal)");
                        literal.push(file);
                        literal
                    }));
                    set_aside(runner, &files)?
                }
                None => Vec::new(),
            };
            runner.run_with_patterns(arguments)?;
            if !aside.is_empty() {
                runner.run_with(["update-index", "-z", "--index-info"], &aside)?;
            }
            // For Git, having nothing to put away is fine.
            match runner.repository().stashes()?.len() > before {
                true => Ok(()),
                false => Err(GitError::NothingToStash),
            }
        })
    }

    /// Brings the changes back. With `remove`, the stash leaves the list, unless there are conflicts.
    pub fn apply_stash(&self, hash: &str, remove: bool) -> Result<Entry, GitError> {
        let (_, stash) = find(self.repository(), hash)?;
        let files = self.repository().stash_files(&stash)?;
        // Before, as Git may bring back a part of them and only then stop.
        let in_the_way = in_the_way(self.repository(), &stash, &files)?;
        let verb = if remove { "Retirar" } else { "Aplicar" };
        self.perform(format!("{verb} stash: {}", stash.message), &files, |runner| {
            let repository = runner.repository();
            let hash = stash.hash.as_str();
            // What was staged goes back to being staged, if it fits.
            if runner.run(["stash", "apply", "-q", "--index", hash]).is_err()
                && let Err(error) = runner.run(["stash", "apply", "-q", hash])
            {
                // Git tells the reasons in the language of the system.
                if !repository.status()?.conflicts.is_empty() {
                    return Ok(());
                }
                return Err(in_the_way.map_or(error, GitError::WouldOverwrite));
            }
            if remove { drop_stash(runner, hash) } else { Ok(()) }
        })
    }

    /// Takes it out of the list, without bringing anything back.
    pub fn drop_stash(&self, hash: &str) -> Result<Entry, GitError> {
        let (_, stash) = find(self.repository(), hash)?;
        let label = format!("Descartar stash: {}", stash.message);
        self.perform(label, &[], |runner| drop_stash(runner, &stash.hash))
    }
}

fn is_folder(repository: &Repository, path: &Path) -> bool {
    fs::symlink_metadata(repository.root().join(path)).is_ok_and(|about| about.is_dir())
}

/// Its place in the list changes as others come and go.
fn find(repository: &Repository, hash: &str) -> Result<(usize, Stash), GitError> {
    let mut stashes = repository.stashes()?.into_iter().enumerate();
    stashes.find(|(_, stash)| stash.hash == hash).ok_or(GitError::StashGone)
}

fn drop_stash(runner: &mut Runner<'_>, hash: &str) -> Result<(), GitError> {
    let (index, _) = find(runner.repository(), hash)?;
    runner.run(["stash", "drop", "-q", &format!("stash@{{{index}}}")]).map(|_| ())
}

/// The first file with changes that the stash would write over.
fn in_the_way(
    repository: &Repository,
    stash: &Stash,
    files: &[PathBuf],
) -> Result<Option<PathBuf>, GitError> {
    let new = repository.stash_new_files(stash)?;
    let status = repository.status()?;
    let changed: BTreeSet<_> =
        status.staged.iter().chain(&status.changes).map(|change| &change.path).collect();
    let is_there = |file: &PathBuf| repository.root().join(file).symlink_metadata().is_ok();
    let blocks = |file: &&PathBuf| changed.contains(file) || (new.contains(file) && is_there(file));
    Ok(files.iter().find(blocks).cloned())
}

/// Git would also put away what is staged of the other files, so that leaves the index until the end.
/// Returns what brings it back.
fn set_aside(runner: &mut Runner<'_>, chosen: &[PathBuf]) -> Result<Vec<u8>, GitError> {
    let repository = runner.repository();
    let arguments = ["diff", "--cached", "--name-only", "--no-renames", "-z", "HEAD", "--"];
    let staged = repository.paths(arguments)?;
    let (mine, others): (Vec<_>, Vec<_>) =
        staged.into_iter().partition(|file| chosen.contains(file));
    let mut back = Vec::new();
    if !others.is_empty() {
        let arguments = ["ls-files", "--stage", "-z", "--"].map(Path::new);
        let entries =
            repository.run(arguments.into_iter().chain(others.iter().map(PathBuf::as_path)))?;
        let none = format!("0 {}\t", "0".repeat(40));
        for file in list(&others).split_inclusive(|byte| *byte == 0) {
            back.extend([none.as_bytes(), file].concat());
        }
        back.extend(entries);
    }
    // One that is not in the index any more would not be found by its name.
    let known = repository.paths(["ls-files", "-z"])?;
    let known: BTreeSet<_> = known.into_iter().collect();
    let mut files = others;
    files.extend(mine.into_iter().filter(|file| !known.contains(file)));
    for files in files.chunks(1_000) {
        let arguments = ["reset", "-q", "HEAD", "--"].map(Path::new);
        runner.run(arguments.into_iter().chain(files.iter().map(PathBuf::as_path)))?;
    }
    Ok(back)
}
