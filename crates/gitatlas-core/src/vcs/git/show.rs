//! What a commit is and what it changed.

use std::path::PathBuf;

use jiff::Timestamp;

use super::{Change, ChangeKind, Commit, GitError, Repository};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetails {
    pub commit: Commit,
    pub committer: String,
    pub committed: Timestamp,
    /// The whole message, with the subject.
    pub message: String,
    /// Compared with the first parent.
    pub files: Vec<Change>,
    pub is_stash: bool,
    /// Of a stash, the commit with the files that Git did not know. They are in `files` too.
    pub new_files: Option<String>,
}

impl Repository {
    pub fn commit_details(&self, hash: &str) -> Result<CommitDetails, GitError> {
        let format = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ct%x1f%s%x1f%B";
        let output = self.run(["show", "--no-patch", format, "--end-of-options", hash])?;
        let mut details = parse(&String::from_utf8_lossy(&output))
            .ok_or_else(|| GitError::Failed(format!("Não foi possível ler o commit {hash}.")))?;
        let files = self.run([
            "show",
            "--format=",
            "--name-status",
            "-z",
            "--find-renames",
            "--diff-merges=first-parent",
            "--end-of-options",
            hash,
        ])?;
        details.files = parse_name_status(&files);
        self.add_stashed(&mut details)?;
        Ok(details)
    }

    /// A stash has other commits inside, that only make sense with it.
    fn add_stashed(&self, details: &mut CommitDetails) -> Result<(), GitError> {
        let is_stash = details.commit.parents.len() > 1
            && self.stashes()?.iter().any(|stash| stash.hash == details.commit.hash);
        if !is_stash {
            return Ok(());
        }
        details.is_stash = true;
        let inner = details.commit.parents.split_off(1);
        let message = super::stash::describe(&details.message).1;
        details.commit.subject = message.clone();
        details.message = message;
        if let Some(new) = inner.get(1) {
            let paths = self.paths(["ls-tree", "-r", "--name-only", "-z", new])?;
            let change = |path| Change { path, original: None, kind: ChangeKind::Untracked };
            details.files.extend(paths.into_iter().map(change));
            details.files.sort_by(|a, b| a.path.cmp(&b.path));
            details.new_files = Some(new.clone());
        }
        Ok(())
    }
}

fn parse(text: &str) -> Option<CommitDetails> {
    let mut fields = text.splitn(9, '\u{1f}');
    let hash = fields.next()?.to_owned();
    let parents = fields.next()?.split_whitespace().map(str::to_owned).collect();
    let (author, email) = (fields.next()?.to_owned(), fields.next()?.to_owned());
    let time = Timestamp::from_second(fields.next()?.parse().ok()?).ok()?;
    let committer = fields.next()?.to_owned();
    let committed = Timestamp::from_second(fields.next()?.parse().ok()?).ok()?;
    let subject = fields.next()?.to_owned();
    let message = fields.next()?.trim().to_owned();
    let commit = Commit { hash, parents, author, email, time, subject };
    let files = Vec::new();
    Some(CommitDetails {
        commit,
        committer,
        committed,
        message,
        files,
        is_stash: false,
        new_files: None,
    })
}

/// Paths that end with zeros.
pub(super) fn parse_paths(output: &[u8]) -> Vec<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
    let paths = output.split(|byte| *byte == 0).filter(|path| !path.is_empty());
    paths.map(|path| OsStr::from_bytes(path).into()).collect()
}

/// Reads `--name-status -z`: a letter, then one path, or two for a rename.
pub(super) fn parse_name_status(output: &[u8]) -> Vec<Change> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt as _};
    let path = |bytes: &[u8]| PathBuf::from(OsString::from_vec(bytes.to_vec()));
    let mut fields = output.split(|byte| *byte == 0).filter(|field| !field.is_empty());
    let mut changes = Vec::new();
    while let (Some(state), Some(first)) = (fields.next(), fields.next()) {
        let (kind, has_two) = match state.first() {
            Some(b'A') => (ChangeKind::Added, false),
            Some(b'D') => (ChangeKind::Deleted, false),
            Some(b'R') => (ChangeKind::Renamed, true),
            // A copy leaves the original where it was.
            Some(b'C') => (ChangeKind::Added, true),
            _ => (ChangeKind::Modified, false),
        };
        let second = if has_two { fields.next() } else { None };
        let original = second.filter(|_| kind == ChangeKind::Renamed).map(|_| path(first));
        changes.push(Change { path: path(second.unwrap_or(first)), original, kind });
    }
    changes
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::testing::Sandbox;
    use super::*;

    #[test]
    fn shows_the_files_of_a_commit() {
        let sandbox = Sandbox::new();
        sandbox.write("fica.txt", "um\n");
        sandbox.write("some.txt", "tchau\n");
        sandbox.write("antigo nome.txt", &"linha\n".repeat(20));
        sandbox.git(&["add", "."]);
        sandbox.git(&["commit", "-q", "-m", "Início"]);
        sandbox.write("fica.txt", "dois\n");
        sandbox.write("nova/ação.txt", "nova\n");
        sandbox.git(&["rm", "-q", "some.txt"]);
        sandbox.git(&["mv", "antigo nome.txt", "novo nome.txt"]);
        sandbox.git(&["add", "."]);
        sandbox.git(&["commit", "-q", "-m", "Assunto\n\nCorpo com\nduas linhas"]);

        let details = sandbox.repository.commit_details("HEAD").unwrap();
        assert_eq!(details.message, "Assunto\n\nCorpo com\nduas linhas");
        assert_eq!(details.commit.subject, "Assunto");
        assert_eq!((details.committer.as_str(), details.commit.parents.len()), ("Ana", 1));
        let mut files: Vec<_> =
            details.files.iter().map(|it| (it.path.to_str().unwrap(), it.kind)).collect();
        files.sort_by_key(|(name, _)| *name);
        assert_eq!(
            files,
            [
                ("fica.txt", ChangeKind::Modified),
                ("nova/ação.txt", ChangeKind::Added),
                ("novo nome.txt", ChangeKind::Renamed),
                ("some.txt", ChangeKind::Deleted),
            ]
        );
        let renamed = details.files.iter().find(|it| it.kind == ChangeKind::Renamed).unwrap();
        assert_eq!(renamed.original.as_deref(), Some(Path::new("antigo nome.txt")));
        // The first commit has no parent to compare with.
        let first = sandbox.repository.commit_details("HEAD~1").unwrap();
        assert_eq!((first.files.len(), first.commit.parents.len()), (3, 0));
    }

    #[test]
    fn a_merge_shows_what_it_brought() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Início");
        sandbox.git(&["switch", "-q", "-c", "x"]);
        sandbox.commit("b.txt", "um\n", "B");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "dois\n", "A");
        sandbox.git(&["merge", "-q", "--no-ff", "-m", "Junta", "x"]);
        let details = sandbox.repository.commit_details("HEAD").unwrap();
        assert_eq!(details.commit.parents.len(), 2);
        assert_eq!(details.files.len(), 1);
        assert_eq!(details.files[0].path, Path::new("b.txt"));
    }
}
