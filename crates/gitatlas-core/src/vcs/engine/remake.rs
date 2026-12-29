//! Making commits again where they are: with another message, joined or divided. What the files are
//! at the end of each one after them does not change, so nothing conflicts and nothing in the
//! folder is touched, not even local changes.

use std::{collections::HashMap, os::unix::ffi::OsStrExt as _};

use super::{
    super::git::{Change, ChangeKind, DiffSource, GitError, Lines, Message},
    Engine, Entry,
    rewrite::{Rewritten, follow},
    runner::Runner,
};

/// What goes to the first of two commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub change: Change,
    /// Only these lines, chosen from this patch. `None` is the whole file.
    pub lines: Option<(String, Lines)>,
}

/// What was done, and the commits that took the place of others.
#[derive(Debug, Clone)]
pub struct Remade {
    pub entry: Entry,
    /// By the hash of the old one.
    pub commits: HashMap<String, String>,
}

fn title(message: &str) -> &str {
    message.trim().lines().next().unwrap_or_default()
}

impl Engine {
    /// Gives a commit another message. `tip` is what was checked out when the user looked.
    pub fn reword(&self, tip: &str, commit: &str, message: &str) -> Result<Remade, GitError> {
        let label = format!("Editar mensagem: {}", title(message));
        self.remake(label, tip, commit, |runner| {
            let commit = Rewritten::read(runner.repository(), commit)?;
            commit.with_message(runner, message)?.write(runner)
        })
    }

    /// Makes a single commit of these, that come one right after the other with the newest first.
    /// It has the author and the date of the oldest.
    pub fn join(&self, tip: &str, commits: &[String], message: &str) -> Result<Remade, GitError> {
        let (Some(newest), Some(oldest)) = (commits.first(), commits.last()) else {
            return Err(GitError::NotTogether);
        };
        let label = format!("Juntar {} commits", commits.len());
        let mut remade = self.remake(label, tip, newest, |runner| {
            let tree = Rewritten::read(runner.repository(), newest)?.tree;
            let oldest = Rewritten::read(runner.repository(), oldest)?;
            Rewritten { tree, ..oldest }.with_message(runner, message)?.write(runner)
        })?;
        if let Some(new) = remade.commits.get(newest).cloned() {
            remade.commits.extend(commits.iter().map(|old| (old.clone(), new.clone())));
        }
        Ok(remade)
    }

    /// Divides a commit in two: the first one with these parts, and the second one with the rest.
    pub fn split(
        &self,
        tip: &str,
        commit: &str,
        first: &[Part],
        messages: [&Message; 2],
    ) -> Result<Remade, GitError> {
        let [one, two] = messages.map(Message::text);
        let label = format!("Dividir commit: {}", title(&two));
        self.remake(label, tip, commit, |runner| {
            let whole = Rewritten::read(runner.repository(), commit)?;
            if whole.parents.len() > 1 {
                return Err(GitError::MergeCommit);
            }
            let tree = first_tree(runner, commit, whole.parents.first(), first)?;
            let is_empty = match whole.parents.first() {
                Some(parent) => Rewritten::read(runner.repository(), parent)?.tree == tree,
                None => first.is_empty(),
            };
            if is_empty || tree == whole.tree {
                return Err(GitError::EmptyPart);
            }
            let first = Rewritten { tree, ..whole.clone() }.with_message(runner, &one)?;
            let second = whole.with_message(runner, &two)?;
            let parents = vec![first.write(runner)?];
            Rewritten { parents, ..second }.write(runner)
        })
    }

    /// Puts what `make` returns in the place of a commit, and makes the ones after it again.
    fn remake(
        &self,
        label: String,
        tip: &str,
        commit: &str,
        make: impl FnOnce(&mut Runner<'_>) -> Result<String, GitError>,
    ) -> Result<Remade, GitError> {
        let mut made = HashMap::new();
        let entry = self.perform(label, &[], |runner| {
            let repository = runner.repository();
            if repository.operation()?.is_some() {
                return Err(GitError::OperationLeft);
            }
            let now = repository.run(["rev-parse", "HEAD"])?;
            if String::from_utf8_lossy(&now).trim() != tip {
                return Err(GitError::BranchMoved);
            }
            // The oldest first, so that the parents of each one are already made.
            let after = format!("{commit}..{tip}");
            let after = ["rev-list", "--topo-order", "--reverse", "--ancestry-path", &after, "--"];
            let after = repository.run(after)?;
            made.insert(commit.to_owned(), make(runner)?);
            follow(runner, &after, &mut made)?;
            let new = made.get(tip).ok_or_else(|| GitError::NotInBranch(short(commit)))?;
            let reason = "gitatlas: commits made again";
            runner.run(["update-ref", "-m", reason, "HEAD", new, tip]).map(|_| ())
        })?;
        Ok(Remade { entry, commits: made })
    }
}

fn short(hash: &str) -> String {
    hash.get(..7).unwrap_or(hash).to_owned()
}

/// The files after only these parts of a commit. Uses an index of its own.
fn first_tree(
    runner: &mut Runner<'_>,
    commit: &str,
    parent: Option<&String>,
    parts: &[Part],
) -> Result<String, GitError> {
    let folder = tempfile::tempdir()?;
    let index = folder.path().join("index");
    match parent {
        Some(parent) => runner.run_in_index(&index, ["read-tree", parent.as_str()], &[])?,
        None => runner.run_in_index(&index, ["read-tree", "--empty"], &[])?,
    };
    let repository = runner.repository();
    let entry = |version: &str, path: &std::path::Path| {
        let arguments = ["ls-tree", "-z", version, "--"].map(std::ffi::OsStr::new);
        repository.run(arguments.into_iter().chain([path.as_os_str()]))
    };
    // `mode SP type SP hash TAB path`, as `--index-info` also reads.
    let gone = |path: &std::path::Path| {
        let hash = "0".repeat(commit.len());
        [format!("0 {hash}\t").as_bytes(), path.as_os_str().as_bytes(), b"\0"].concat()
    };
    for Part { change, lines } in parts {
        let mut moves = Vec::new();
        if let Some(original) = &change.original {
            moves.extend(gone(original));
        }
        let cut = match lines {
            None => {
                moves.extend(match change.kind {
                    ChangeKind::Deleted => gone(&change.path),
                    _ => entry(commit, &change.path)?,
                });
                None
            }
            Some((patch, lines)) => {
                // The name goes along with the first lines that do.
                if let (Some(original), Some(parent)) = (&change.original, parent) {
                    let old = entry(parent, original)?;
                    let end = old.iter().position(|byte| *byte == b'\t').unwrap_or(old.len());
                    moves.extend(&old[..end]);
                    moves.push(b'\t');
                    moves.extend([change.path.as_os_str().as_bytes(), b"\0"].concat());
                }
                let source = DiffSource::Commit { hash: commit.to_owned(), change: change.clone() };
                repository.cut_lines(&source, patch, lines, false)?
            }
        };
        if !moves.is_empty() {
            let arguments = ["update-index", "-z", "--index-info"];
            runner.run_in_index(&index, arguments, &moves)?;
        }
        if let Some(cut) = cut {
            let ignore = "apply.ignoreWhitespace=no";
            let arguments = ["-c", ignore, "apply", "--whitespace=nowarn", "--cached"];
            runner.run_in_index(&index, arguments, &cut)?;
        }
    }
    let tree = runner.run_in_index(&index, ["write-tree"], &[])?;
    Ok(String::from_utf8_lossy(&tree).trim().to_owned())
}
