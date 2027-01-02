//! Who wrote each line of a file, and when.

use std::{collections::HashMap, ffi::OsStr, fs, os::unix::ffi::OsStrExt as _, path::PathBuf};

use jiff::Timestamp;

use super::{GitError, Repository, parse::unquote};

/// Above this, following each line would take minutes.
const MOST_FILE: u64 = 8 * 1024 * 1024;

/// A file as a commit left it or, without a commit, as it is in the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    pub commit: Option<String>,
    pub path: PathBuf,
}

impl FileVersion {
    pub fn at(commit: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self { commit: Some(commit.into()), path: path.into() }
    }

    pub fn now(path: impl Into<PathBuf>) -> Self {
        Self { commit: None, path: path.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blame {
    Lines {
        commits: Vec<BlamedCommit>,
        lines: Vec<BlamedLine>,
    },
    /// It has no lines.
    Binary,
    TooLarge,
}

/// A commit that wrote some of the lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlamedCommit {
    /// `None` for what no commit has yet.
    pub hash: Option<String>,
    pub author: String,
    pub email: String,
    pub time: Timestamp,
    pub subject: String,
    /// The file as it was before this commit. `None` when the commit brought it.
    pub before: Option<FileVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlamedLine {
    /// Its place in the commits.
    pub commit: usize,
    /// Without what ends it.
    pub text: String,
}

impl Repository {
    /// Follows the lines through every name the file had.
    pub fn blame(&self, version: &FileVersion) -> Result<Blame, GitError> {
        let path = version.path.as_os_str();
        let size = match &version.commit {
            None => fs::metadata(self.root().join(path))?.len(),
            Some(commit) => {
                let mut object = std::ffi::OsString::from(format!("{commit}:"));
                object.push(path);
                let output = self.run([OsStr::new("cat-file"), OsStr::new("-s"), &object])?;
                String::from_utf8_lossy(&output).trim().parse().unwrap_or(0)
            }
        };
        if size > MOST_FILE {
            return Ok(Blame::TooLarge);
        }
        let mut arguments =
            ["-c", "core.quotePath=false", "blame", "--porcelain"].map(OsStr::new).to_vec();
        arguments.extend(version.commit.as_ref().map(OsStr::new));
        arguments.extend([OsStr::new("--"), path]);
        let output = self.run(arguments)?;
        Ok(parse(&output))
    }
}

/// Reads `blame --porcelain`: before each line, whose it is. What the commit is comes only with the
/// first of its lines.
fn parse(output: &[u8]) -> Blame {
    let (mut commits, mut lines) = (Vec::<BlamedCommit>::new(), Vec::new());
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut current = 0;
    let mut starts = true;
    for record in output.split(|byte| *byte == b'\n') {
        if let Some(text) = record.strip_prefix(b"\t") {
            // As Git does: what has a zero is not text.
            if text.contains(&0) {
                return Blame::Binary;
            }
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            let text = String::from_utf8_lossy(text).into_owned();
            lines.push(BlamedLine { commit: current, text });
            starts = true;
            continue;
        }
        let text = String::from_utf8_lossy(record);
        let (name, value) = text.split_once(' ').unwrap_or((&text, ""));
        if std::mem::take(&mut starts) {
            if name.is_empty() {
                break;
            }
            current = *known.entry(name.to_owned()).or_insert_with(|| {
                let is_real = name.bytes().any(|byte| byte != b'0');
                commits.push(BlamedCommit {
                    hash: is_real.then(|| name.to_owned()),
                    author: String::new(),
                    email: String::new(),
                    time: Timestamp::UNIX_EPOCH,
                    subject: String::new(),
                    before: None,
                });
                commits.len() - 1
            });
            continue;
        }
        let Some(commit) = commits.get_mut(current) else { continue };
        match name {
            "author" => value.clone_into(&mut commit.author),
            "author-mail" => {
                value.trim_matches(['<', '>']).clone_into(&mut commit.email);
            }
            "author-time" => {
                let time = value.parse().ok().and_then(|time| Timestamp::from_second(time).ok());
                commit.time = time.unwrap_or(commit.time);
            }
            "summary" => value.clone_into(&mut commit.subject),
            "previous" => {
                // Not from the text, which would lose what is not UTF-8.
                let rest = record.strip_prefix(b"previous ").unwrap_or_default();
                let mut parts = rest.splitn(2, |byte| *byte == b' ');
                if let (Some(hash), Some(path)) = (parts.next(), parts.next()) {
                    let hash = String::from_utf8_lossy(hash).into_owned();
                    let path = unquote(path);
                    commit.before = Some(FileVersion::at(hash, OsStr::from_bytes(&path)));
                }
            }
            _ => {}
        }
    }
    Blame::Lines { commits, lines }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{super::testing::Sandbox, *};

    fn read(sandbox: &Sandbox, version: &FileVersion) -> (Vec<BlamedCommit>, Vec<BlamedLine>) {
        match sandbox.repository.blame(version).unwrap() {
            Blame::Lines { commits, lines } => (commits, lines),
            other => panic!("{other:?}"),
        }
    }

    fn whose(sandbox: &Sandbox, version: &FileVersion) -> Vec<(String, String)> {
        let (commits, lines) = read(sandbox, version);
        let line = |it: BlamedLine| (commits[it.commit].subject.clone(), it.text);
        lines.into_iter().map(line).collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    const TEXT: &str = "um\ndois\ntrês\nquatro\ncinco\n";

    #[test]
    fn follows_the_lines_through_a_new_name() {
        let sandbox = Sandbox::new();
        sandbox.commit("velho nome.txt", TEXT, "Início");
        sandbox.git(&["mv", "velho nome.txt", "ação.txt"]);
        sandbox.git(&["commit", "-qm", "Muda o nome"]);
        let last = sandbox.commit_hash("ação.txt", &TEXT.replace("três", "3"), "Troca o três");
        let version = FileVersion::now("ação.txt");
        let expected = [
            ("Início", "um"),
            ("Início", "dois"),
            ("Troca o três", "3"),
            ("Início", "quatro"),
            ("Início", "cinco"),
        ];
        assert_eq!(whose(&sandbox, &version), pairs(&expected));
        let (commits, _) = read(&sandbox, &version);
        assert_eq!(
            (commits[0].author.as_str(), commits[0].email.as_str()),
            ("Ana", "ana@example.com")
        );
        assert_eq!(commits[0].before, None);
        // From a line, to what the file was before the commit that wrote it.
        assert_eq!(commits[1].hash.as_deref(), Some(last.as_str()));
        let before = commits[1].before.clone().unwrap();
        assert_eq!(before.path, Path::new("ação.txt"));
        assert!(whose(&sandbox, &before).iter().all(|(subject, _)| subject == "Início"));
        let first = FileVersion::at("HEAD~2", "velho nome.txt");
        assert_eq!(whose(&sandbox, &first).len(), 5);
    }

    #[test]
    fn what_no_commit_has_yet_is_apart() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\r\ndois\r\n", "Início");
        sandbox.write("a.txt", "um\r\ndois\r\nnovo");
        let (commits, lines) = read(&sandbox, &FileVersion::now("a.txt"));
        assert_eq!(commits.len(), 2);
        assert_eq!((commits[1].hash.as_ref(), lines[2].commit), (None, 1));
        assert_eq!((lines[0].text.as_str(), lines[2].text.as_str()), ("um", "novo"));
    }

    #[test]
    fn a_file_without_lines_says_so() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.bin", "a\0b\n", "Início");
        sandbox.commit("vazio.txt", "", "Vazio");
        assert_eq!(sandbox.repository.blame(&FileVersion::now("a.bin")).unwrap(), Blame::Binary);
        assert_eq!(whose(&sandbox, &FileVersion::now("vazio.txt")), []);
        assert!(sandbox.repository.blame(&FileVersion::now("falta.txt")).is_err());
    }
}
