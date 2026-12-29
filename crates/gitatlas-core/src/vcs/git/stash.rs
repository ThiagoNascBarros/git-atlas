//! Changes put away for later: `git stash`. What changes the list is in the engine.

use std::{ffi::OsStr, path::PathBuf};

use jiff::Timestamp;

use super::{Commit, GitError, Repository, show::parse_paths};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub hash: String,
    /// The commit it was made on.
    pub base: String,
    /// The other commits that Git makes for it: what was staged and, maybe, the new files.
    pub(super) inner: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: Timestamp,
    pub branch: String,
    /// What the user wrote, or the title of the commit it was made on.
    pub message: String,
}

impl Stash {
    /// As a commit of the history, on top of the one it was made on.
    pub fn as_commit(&self) -> Commit {
        Commit {
            hash: self.hash.clone(),
            parents: vec![self.base.clone()],
            author: self.author.clone(),
            email: self.email.clone(),
            time: self.time,
            subject: self.message.clone(),
        }
    }
}

/// `On main: message`, or `WIP on main: 1a2b3c4 title` when there was no message.
pub(super) fn describe(text: &str) -> (String, String) {
    let (place, message) = text.split_once(": ").unwrap_or(("", text));
    let is_automatic = place.starts_with("WIP on ");
    let branch = place.strip_prefix("WIP on ").or_else(|| place.strip_prefix("On "));
    if branch.is_none() {
        // Someone wrote it with `git stash store`.
        return (String::new(), text.to_owned());
    }
    let message = match message.split_once(' ') {
        Some((_, title)) if is_automatic => title,
        _ => message,
    };
    (branch.unwrap_or_default().to_owned(), message.to_owned())
}

fn parse(entry: &str) -> Option<Stash> {
    let mut fields = entry.splitn(6, '\u{1f}');
    let hash = fields.next()?.to_owned();
    let mut parents = fields.next()?.split_whitespace().map(str::to_owned);
    let base = parents.next()?;
    let (author, email) = (fields.next()?.to_owned(), fields.next()?.to_owned());
    let time = Timestamp::from_second(fields.next()?.parse().ok()?).ok()?;
    let (branch, message) = describe(fields.next()?);
    Some(Stash { hash, base, inner: parents.collect(), author, email, time, branch, message })
}

impl Repository {
    /// The newest comes first.
    pub fn stashes(&self) -> Result<Vec<Stash>, GitError> {
        let format = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%ct%x1f%gs";
        let output = self.run(["stash", "list", "-z", format])?;
        let output = String::from_utf8_lossy(&output);
        Ok(output.split('\0').filter_map(parse).collect())
    }

    /// What a command that answers with paths, with zeros at the end, says.
    pub(crate) fn paths<S: AsRef<OsStr>>(
        &self,
        arguments: impl IntoIterator<Item = S>,
    ) -> Result<Vec<PathBuf>, GitError> {
        Ok(parse_paths(&self.run(arguments)?))
    }

    /// The files it brings back.
    pub fn stash_files(&self, stash: &Stash) -> Result<Vec<PathBuf>, GitError> {
        let compare = ["diff", "--name-only", "--no-renames", "-z", &stash.base, &stash.hash, "--"];
        let mut files = self.paths(compare)?;
        files.extend(self.stash_new_files(stash)?);
        Ok(files)
    }

    /// The ones that Git did not know.
    pub fn stash_new_files(&self, stash: &Stash) -> Result<Vec<PathBuf>, GitError> {
        let Some(new) = stash.inner.get(1) else { return Ok(Vec::new()) };
        self.paths(["ls-tree", "-r", "--name-only", "-z", new])
    }
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};

    #[test]
    fn lists_what_was_put_away() {
        let sandbox = Sandbox::new();
        let head = sandbox.commit_hash("a.txt", "um\n", "Início");
        assert_eq!(sandbox.repository.stashes().unwrap(), []);
        sandbox.write("a.txt", "dois\n");
        sandbox.git(&["stash", "push", "-q", "-m", "Teste do: desconto"]);
        sandbox.write("a.txt", "três\n");
        sandbox.write("pasta/novo.txt", "novo\n");
        sandbox.git(&["stash", "push", "-q", "-u"]);
        let stashes = sandbox.repository.stashes().unwrap();
        let about: Vec<_> = stashes.iter().map(|it| (&*it.branch, &*it.message)).collect();
        assert_eq!(about, [("main", "Início"), ("main", "Teste do: desconto")]);
        assert!(stashes.iter().all(|it| it.base == head));
        let files = |at: usize| sandbox.repository.stash_files(&stashes[at]).unwrap();
        assert_eq!(files(0), [PathBuf::from("a.txt"), "pasta/novo.txt".into()]);
        assert_eq!(files(1), [PathBuf::from("a.txt")]);
    }

    #[test]
    fn a_message_of_another_program_stays_whole() {
        assert_eq!(describe("autostash"), (String::new(), "autostash".into()));
        assert_eq!(describe("Nota: isto"), (String::new(), "Nota: isto".into()));
    }
}
