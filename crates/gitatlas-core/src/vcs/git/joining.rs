//! What joining two branches would do, before doing it.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::{GitError, GitVersion, Repository, message, show::parse_paths, spawn_error};

/// The first one that joins without touching the files.
const CAN_TELL: GitVersion = GitVersion::new(2, 38, 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePreview {
    /// How many commits only the branch that receives has.
    pub own: usize,
    /// How many would come.
    pub incoming: usize,
    /// The files that both changed in the same place. `None` when this Git is too old to tell.
    pub conflicts: Option<Vec<PathBuf>>,
}

impl MergePreview {
    /// The branch that receives has nothing of its own, so it can just move.
    pub fn can_forward(&self) -> bool {
        self.own == 0
    }

    pub fn has_conflicts(&self) -> bool {
        self.conflicts.as_ref().is_some_and(|files| !files.is_empty())
    }
}

impl Repository {
    /// How many commits only `one` has, and how many only `other` has.
    pub(crate) fn apart(&self, one: &str, other: &str) -> Result<(usize, usize), GitError> {
        let range = format!("{one}...{other}");
        let output = self.run(["rev-list", "--left-right", "--count", &range, "--"])?;
        let output = String::from_utf8_lossy(&output);
        let mut counts = output.split_whitespace().map(str::parse);
        match (counts.next(), counts.next()) {
            (Some(Ok(one)), Some(Ok(other))) => Ok((one, other)),
            _ => Err(GitError::Unexpected(output.into_owned())),
        }
    }

    /// Git only joins what came from the same place.
    pub(crate) fn check_related(&self, one: &str, other: &str) -> Result<(), GitError> {
        match self.run(["merge-base", one, other]) {
            // It says nothing when there is none.
            Err(GitError::Failed(text)) if text.is_empty() => Err(GitError::Unrelated),
            answer => answer.map(|_| ()),
        }
    }

    /// What `into` gets with `from`. Changes nothing.
    pub fn merge_preview(&self, into: &str, from: &str) -> Result<MergePreview, GitError> {
        let (own, incoming) = self.apart(into, from)?;
        let conflicts = match own == 0 || incoming == 0 {
            true => Some(Vec::new()),
            false => {
                self.check_related(into, from)?;
                self.merge_conflicts(into, from)?
            }
        };
        Ok(MergePreview { own, incoming, conflicts })
    }

    fn merge_conflicts(&self, one: &str, other: &str) -> Result<Option<Vec<PathBuf>>, GitError> {
        if self.git().version()? < CAN_TELL {
            return Ok(None);
        }
        // It writes what the files would be, and reading must not write in `.git`.
        let folder = tempfile::tempdir()?;
        let objects = self.run(["rev-parse", "--git-path", "objects"])?;
        let objects = String::from_utf8_lossy(&objects).trim_end_matches('\n').to_owned();
        let mut command = self.command();
        command
            .env("GIT_OBJECT_DIRECTORY", folder.path())
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", quoted(&self.root().join(objects)))
            .args(["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages"])
            .args([one, other]);
        let output = command.output().map_err(spawn_error)?;
        // The first one is the tree with all of it.
        match output.status.code() {
            Some(0) => Ok(Some(Vec::new())),
            Some(1) => Ok(Some(parse_paths(&output.stdout).split_off(1))),
            _ => Err(GitError::Failed(message(&output))),
        }
    }
}

/// Without quotes, a `:` would begin another path.
fn quoted(path: &Path) -> OsString {
    let mut text = OsString::from("\"");
    text.push(path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""));
    text.push("\"");
    text
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};

    fn two_sides(other: &str) -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["switch", "-qc", "outra"]);
        sandbox.commit("pasta/olá.txt", "outra\n", "Dois");
        sandbox.commit(other, "outra\n", "Três");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox
    }

    #[test]
    fn tells_which_files_would_have_conflicts() {
        let sandbox = two_sides("a.txt");
        sandbox.commit("a.txt", "meu\n", "Meu");
        sandbox.commit("pasta/olá.txt", "meu\n", "Também");
        // Not the lock of the maintenance that Git leaves running after a commit.
        let count = |folder: &Path| {
            let names = fs::read_dir(folder).unwrap().map(|it| it.unwrap().file_name());
            names.filter(|name| name.len() == 2).count()
        };
        let objects = sandbox.path().join(".git/objects");
        let before = count(&objects);
        let preview = sandbox.repository.merge_preview("main", "outra").unwrap();
        assert_eq!((preview.own, preview.incoming), (2, 2));
        assert_eq!(preview.conflicts, Some(vec!["a.txt".into(), "pasta/olá.txt".into()]));
        assert!(preview.has_conflicts() && !preview.can_forward());
        assert_eq!(count(&objects), before);
        assert_eq!(sandbox.read("a.txt"), "meu\n");
    }

    #[test]
    fn tells_when_there_is_nothing_to_solve() {
        let sandbox = two_sides("b.txt");
        let forward = sandbox.repository.merge_preview("main", "outra").unwrap();
        assert!(forward.can_forward() && !forward.has_conflicts());
        sandbox.commit("a.txt", "meu\n", "Meu");
        let both = sandbox.repository.merge_preview("main", "outra").unwrap();
        assert_eq!(both, MergePreview { own: 1, incoming: 2, conflicts: Some(vec![]) });
        let none = sandbox.repository.merge_preview("outra", "outra").unwrap();
        assert_eq!(none.incoming, 0);
    }
}
