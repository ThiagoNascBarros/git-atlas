//! The versions of a file as another program needs them: as they would be in the folder.

use std::{
    ffi::OsString,
    fs,
    os::unix::ffi::OsStringExt as _,
    path::{Path, PathBuf},
};

use super::{DiffSource, GitError, Repository, conflicts::Stage, diff::Side};

/// The versions of a file that Git could not join.
pub(crate) struct ConflictSides {
    /// Empty when both sides made the file.
    pub base: Option<Vec<u8>>,
    pub current: Vec<u8>,
    pub incoming: Vec<u8>,
}

/// One of the files to compare.
pub(crate) enum Compared {
    /// This side does not have it.
    Nothing,
    Content(Vec<u8>),
    /// The one in the folder, that can also be changed.
    File(PathBuf),
}

impl Repository {
    /// What is in the repository, with the line endings and filters that this path has in the
    /// folder.
    fn as_in_folder(&self, path: &Path, object: &str) -> Result<Vec<u8>, GitError> {
        let mut of = OsString::from("--path=");
        of.push(path);
        self.run(["cat-file".into(), "--filters".into(), of, OsString::from(object)])
    }

    pub(crate) fn conflict_sides(&self, path: &Path) -> Result<ConflictSides, GitError> {
        let [base, current, incoming] = self.stages(path)?;
        if [&base, &current, &incoming].into_iter().all(Option::is_none) {
            return Err(GitError::NoConflict(path.to_path_buf()));
        }
        let not_lines = || GitError::NotLines(path.to_path_buf());
        let (Some(current), Some(incoming)) = (current, incoming) else { return Err(not_lines()) };
        let is_file = |stage: &Stage| stage.is_file();
        let in_folder = self.root().join(path).symlink_metadata();
        // A program would follow a link and write outside the repository.
        if !in_folder.is_ok_and(|about| about.is_file())
            || ![Some(&current), Some(&incoming), base.as_ref()].into_iter().flatten().all(is_file)
        {
            return Err(not_lines());
        }
        let read = |stage: &Stage| {
            let content = self.as_in_folder(path, &stage.hash)?;
            if content.contains(&0) { Err(not_lines()) } else { Ok(content) }
        };
        let base = base.as_ref().map(read).transpose()?;
        Ok(ConflictSides { base, current: read(&current)?, incoming: read(&incoming)? })
    }

    /// The two files to compare, the older one first.
    pub(crate) fn compared(&self, source: &DiffSource) -> Result<[Compared; 2], GitError> {
        let change = source.change();
        let (old, new) = self.sides(source)?;
        let read = |side: Side| match side {
            Side::None => Compared::Nothing,
            Side::Object(name) => {
                let name = ["cat-file".into(), "--filters".into(), name];
                self.run(name).map_or(Compared::Nothing, Compared::Content)
            }
            Side::File => {
                let path = self.root().join(&change.path);
                match path.symlink_metadata() {
                    Ok(about) if about.is_file() => Compared::File(path),
                    Ok(about) if about.is_symlink() => fs::read_link(path)
                        .map_or(Compared::Nothing, |to| {
                            Compared::Content(to.into_os_string().into_vec())
                        }),
                    _ => Compared::Nothing,
                }
            }
        };
        let sides = [read(old), read(new)];
        match sides.iter().all(|side| matches!(side, Compared::Nothing)) {
            true => Err(GitError::NotForTools(change.path.clone())),
            false => Ok(sides),
        }
    }
}
