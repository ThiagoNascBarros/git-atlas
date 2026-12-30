//! Making a commit that is almost the same as another one, without touching any file.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    process::{Child, ChildStdin, ChildStdout, Stdio},
};

use tempfile::TempDir;

use super::{
    super::git::{GitError, Repository},
    runner::Runner,
};

/// Who wrote a commit, and when. Who makes it again is someone else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Author {
    pub name: String,
    pub email: String,
    /// As Git keeps it.
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rewritten {
    pub tree: String,
    pub parents: Vec<String>,
    pub author: Author,
    pub message: String,
}

impl Rewritten {
    pub fn read(repository: &Repository, commit: &str) -> Result<Self, GitError> {
        let format = "--format=%T%x00%P%x00%an%x00%ae%x00%ad%x00%B";
        let output =
            repository.run(["log", "--max-count=1", "--date=raw", format, commit, "--"])?;
        let text = String::from_utf8_lossy(&output);
        let fields: Vec<_> = text.splitn(6, '\0').collect();
        let [tree, parents, name, email, date, message] = fields[..] else {
            return Err(GitError::Unexpected(text.into_owned()));
        };
        Ok(Self {
            tree: tree.to_owned(),
            parents: parents.split_whitespace().map(str::to_owned).collect(),
            author: Author {
                name: name.to_owned(),
                email: email.to_owned(),
                // Without it, a date of the first years looks like a day of the calendar.
                date: format!("@{date}"),
            },
            message: message.trim_end().to_owned(),
        })
    }

    /// With what the user wrote, that their `commit-msg` hook may refuse or change.
    pub fn with_message(self, runner: &mut Runner<'_>, message: &str) -> Result<Self, GitError> {
        let mut message = message.trim().to_owned();
        if !message.is_empty() {
            message = runner.check_message(&message)?.trim().to_owned();
        }
        match message.is_empty() {
            true => Err(GitError::NoTitle),
            false => Ok(Self { message, ..self }),
        }
    }

    /// Makes the commit, that no branch has yet, and returns its hash.
    pub fn write(&self, runner: &mut Runner<'_>) -> Result<String, GitError> {
        let mut arguments = vec!["commit-tree"];
        // It does not look at the configuration by itself.
        if signs(runner.repository()) {
            arguments.push("-S");
        }
        arguments.push(&self.tree);
        arguments.extend(self.parents.iter().flat_map(|parent| ["-p", parent.as_str()]));
        let message = format!("{}\n", self.message);
        let result = runner.run_as(&self.author, arguments, message.as_bytes());
        match result {
            Ok(output) => Ok(String::from_utf8_lossy(&output).trim().to_owned()),
            // Git answers in the language of the system, so the reason comes from asking again.
            Err(_) if runner.repository().run(["var", "GIT_COMMITTER_IDENT"]).is_err() => {
                Err(GitError::IdentityMissing)
            }
            Err(error) => Err(error),
        }
    }
}

/// Whether the user wants every commit signed.
fn signs(repository: &Repository) -> bool {
    let arguments = ["config", "--type=bool", "commit.gpgSign"];
    repository.run(arguments).is_ok_and(|it| it.starts_with(b"true"))
}

/// Makes these commits again, that Git lists one per line with the parents first, on top of what
/// takes the place of others in `made`, where they also go. Nothing else about them changes.
pub(super) fn follow(
    runner: &mut Runner<'_>,
    commits: &[u8],
    made: &mut HashMap<String, String>,
) -> Result<(), GitError> {
    if commits.is_empty() {
        return Ok(());
    }
    let repository = runner.repository();
    let signs = signs(repository);
    let committer = repository.run(["var", "GIT_COMMITTER_IDENT"]);
    let committer = committer.map_err(|_| GitError::IdentityMissing)?;
    let mut keeper = Keeper::start(runner)?;
    for (hash, content) in repository.commit_contents(commits)? {
        let again = match signs {
            true => None,
            false => on_top_of(&content, made, committer.trim_ascii_end()),
        };
        let new = match again {
            Some(content) => keeper.keep(&content)?,
            None => {
                let mut again = Rewritten::read(repository, &hash)?;
                for parent in &mut again.parents {
                    if let Some(new) = made.get(parent) {
                        parent.clone_from(new);
                    }
                }
                again.write(runner)?
            }
        };
        made.insert(hash, new);
    }
    Ok(())
}

/// The content of a commit with other parents and made by someone else. `None` when its text is not
/// in UTF-8, as the name of who makes it is.
fn on_top_of(content: &[u8], made: &HashMap<String, String>, committer: &[u8]) -> Option<Vec<u8>> {
    let end = content.windows(2).position(|it| it == b"\n\n").map_or(content.len(), |it| it + 1);
    let (header, message) = content.split_at(end);
    let mut again = Vec::with_capacity(content.len() + committer.len());
    let mut is_signature = false;
    for line in header.split_inclusive(|byte| *byte == b'\n') {
        let name = line.split(|byte| *byte == b' ').next().unwrap_or_default();
        match name {
            b"encoding" => return None,
            // It goes on in the lines that start with a space, and is about how the commit was.
            b"" if is_signature => continue,
            b"gpgsig" | b"gpgsig-sha256" => {
                is_signature = true;
                continue;
            }
            b"parent" => {
                let old = String::from_utf8_lossy(&line[name.len()..]);
                let new = made.get(old.trim()).map_or(old.trim(), String::as_str);
                again.extend(format!("parent {new}\n").as_bytes());
            }
            b"committer" => again.extend([b"committer ", committer, b"\n"].concat()),
            _ => again.extend(line),
        }
        is_signature = false;
    }
    again.extend(message);
    Some(again)
}

/// Keeps commits that are already as Git writes them. It is a single process, since a branch may
/// have thousands and each one has to know the name of the one before.
struct Keeper {
    git: Child,
    names: Option<ChildStdin>,
    hashes: BufReader<ChildStdout>,
    folder: TempDir,
}

impl Keeper {
    fn start(runner: &mut Runner<'_>) -> Result<Self, GitError> {
        // `--literally`, since the history may have what Git wrote or let in years ago, and would
        // refuse today.
        let arguments = ["hash-object", "-t", "commit", "-w", "--literally", "--stdin-paths"];
        let mut command = runner.repository().command();
        command.args(arguments);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut git = command.spawn()?;
        runner.note(&format!("git {}", arguments.join(" ")), b"");
        let (names, hashes) = (git.stdin.take(), git.stdout.take());
        let hashes = hashes.ok_or_else(|| GitError::Unexpected(String::new()))?;
        Ok(Self { git, names, hashes: BufReader::new(hashes), folder: tempfile::tempdir()? })
    }

    fn keep(&mut self, commit: &[u8]) -> Result<String, GitError> {
        let file = self.folder.path().join("commit");
        fs::write(&file, commit)?;
        let mut hash = String::new();
        if let Some(names) = &mut self.names {
            // When Git is already gone, it left without an answer and said why.
            writeln!(names, "{}", file.display()).ok();
            self.hashes.read_line(&mut hash)?;
        }
        if hash.is_empty() {
            let mut reason = String::new();
            self.names = None;
            if let Some(mut errors) = self.git.stderr.take() {
                errors.read_to_string(&mut reason)?;
            }
            return Err(GitError::Failed(reason.trim().to_owned()));
        }
        Ok(hash.trim().to_owned())
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        // Without anything else to read, it ends.
        self.names = None;
        self.git.wait().ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_parents_and_who_makes_it_change() {
        let made = HashMap::from([("b2".to_owned(), "c3".to_owned())]);
        let commit = "tree a1\nparent b2\nparent d4\nauthor Ana <a@b> 1 +0000\ncommitter Bia <b@c> 2 \
                      +0000\ngpgsig -----BEGIN\n \n parent b2\n -----END\nmergetag object d4\n type \
                      commit\n\nTítulo\n\nparent b2\ngpgsig fica\n";
        let expected = "tree a1\nparent c3\nparent d4\nauthor Ana <a@b> 1 +0000\ncommitter Eu <e@u> 3 \
                        -0300\nmergetag object d4\n type commit\n\nTítulo\n\nparent b2\ngpgsig fica\n";
        let again = on_top_of(commit.as_bytes(), &made, b"Eu <e@u> 3 -0300").unwrap();
        assert_eq!(String::from_utf8(again).unwrap(), expected);
        let old = commit.replace("gpgsig -----BEGIN", "encoding ISO-8859-1\ngpgsig -----BEGIN");
        assert_eq!(on_top_of(old.as_bytes(), &made, b"Eu <e@u> 3 -0300"), None);
    }
}
