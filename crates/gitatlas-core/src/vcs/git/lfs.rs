//! Files that are too big for Git: it only keeps a note of each one, and Git LFS has the content.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::{self, File},
    io::Read as _,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use super::{GitError, Repository, show::parse_paths};

/// Where the rules are, in any folder.
const RULES: &str = ".gitattributes";
/// How each note begins.
const NOTE: &[u8] = b"version https://git-lfs.github.com/spec/";
/// None is longer than this.
const LONGEST_NOTE: u64 = 1024;

/// Files that Git LFS takes care of, by their names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LargePattern {
    /// As in `*.psd`.
    pub pattern: String,
    /// The `.gitattributes` that has it, relative to the root.
    pub source: PathBuf,
    pub files: usize,
    pub size: u64,
}

impl LargePattern {
    /// The others are in folders, and only change by hand.
    pub fn is_of_root(&self) -> bool {
        self.source == Path::new(RULES)
    }
}

/// What a repository has with Git LFS.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Large {
    /// The program is in this computer.
    pub is_installed: bool,
    pub patterns: Vec<LargePattern>,
    /// How many files are only notes here, and what is missing in all of them.
    pub missing: usize,
    pub missing_size: u64,
}

impl Repository {
    /// Works without the program too, to tell that it is needed.
    pub fn large_files(&self) -> Result<Large, GitError> {
        let mut large = Large {
            is_installed: self.run(["lfs", "version"]).is_ok(),
            patterns: self.large_patterns()?,
            ..Large::default()
        };
        if large.patterns.is_empty() {
            return Ok(large);
        }
        let files = self.sizes(self.filtered()?)?;
        // The last rule that fits is the one that counts, so each file is only in one of them.
        let mut left: HashMap<&Path, u64> = files.iter().map(|it| (&*it.path, it.size)).collect();
        for pattern in large.patterns.iter_mut().rev() {
            for path in self.fitting(pattern)? {
                if let Some(size) = left.remove(path.as_path()) {
                    pattern.files += 1;
                    pattern.size += size;
                }
            }
        }
        for file in files.iter().filter(|it| is_note(&self.root().join(&it.path))) {
            large.missing += 1;
            large.missing_size += file.size;
        }
        Ok(large)
    }

    /// Every rule for Git LFS: first the ones of the root, that may have no commit yet.
    pub(crate) fn large_patterns(&self) -> Result<Vec<LargePattern>, GitError> {
        let mut sources = vec![PathBuf::from(RULES)];
        let inner =
            self.fitting(&LargePattern { pattern: RULES.into(), ..LargePattern::default() });
        sources.extend(inner?.into_iter().filter(|it| it != Path::new(RULES)));
        let mut patterns = Vec::new();
        for source in sources {
            // One that is not there, or that nobody can read, has no rules.
            let text = fs::read(self.root().join(&source)).unwrap_or_default();
            let text = String::from_utf8_lossy(&text);
            patterns.extend(text.lines().filter_map(rule).map(|pattern| LargePattern {
                pattern,
                source: source.clone(),
                ..LargePattern::default()
            }));
        }
        Ok(patterns)
    }

    /// The files in the repository with names like this. Git reads both kinds of patterns the same
    /// way.
    fn fitting(&self, pattern: &LargePattern) -> Result<Vec<PathBuf>, GitError> {
        let folder = pattern.source.parent().unwrap_or(Path::new(""));
        let name = &pattern.pattern;
        let exclude = match name.trim_end_matches('/').contains('/') {
            true => format!("/{}", folder.join(name.trim_start_matches('/')).display()),
            false => name.clone(),
        };
        let list = ["ls-files", "-z", "--cached", "--ignored", "--exclude", &exclude];
        let mut files = parse_paths(&self.run(list)?);
        files.retain(|file| file.starts_with(folder));
        Ok(files)
    }

    /// What is for Git LFS, whatever rule says so.
    fn filtered(&self) -> Result<Vec<Entry>, GitError> {
        let list = self.run(["ls-files", "--stage", "-z"])?;
        let entries = list.split(|byte| *byte == 0).filter_map(|entry| {
            let tab = entry.iter().position(|byte| *byte == b'\t')?;
            let about = String::from_utf8_lossy(&entry[..tab]);
            let mut about = about.split(' ');
            // A link or a submodule has no content of its own.
            let is_file = about.next()?.starts_with("100");
            let path = PathBuf::from(OsStr::from_bytes(&entry[tab + 1..]));
            is_file.then_some(Entry { path, hash: about.next()?.to_owned(), size: 0 })
        });
        let mut entries: Vec<_> = entries.collect();
        // In a conflict there is one for each side.
        entries.dedup_by(|a, b| a.path == b.path);
        let mut command = self.command();
        command.args(["check-attr", "--stdin", "-z", "filter"]);
        let input = entries.iter().flat_map(|it| [it.path.as_os_str().as_bytes(), b"\0"]);
        let answer = self.finish(command, &input.collect::<Vec<_>>().concat())?;
        // The path, the attribute and its value, for each one.
        let values = answer.split(|byte| *byte == 0).skip(2).step_by(3);
        let kept = entries.into_iter().zip(values).filter(|(_, value)| *value == b"lfs");
        Ok(kept.map(|(entry, _)| entry).collect())
    }

    /// The real ones: what Git has may be only the note.
    fn sizes(&self, mut entries: Vec<Entry>) -> Result<Vec<Entry>, GitError> {
        let hashes = |entries: &mut dyn Iterator<Item = &Entry>| {
            entries.map(|it| format!("{}\n", it.hash)).collect::<String>()
        };
        let mut command = self.command();
        command.args(["cat-file", "--batch-check=%(objectsize)"]);
        let answer = self.finish(command, hashes(&mut entries.iter()).as_bytes())?;
        for (entry, size) in entries.iter_mut().zip(String::from_utf8_lossy(&answer).lines()) {
            entry.size = size.parse().unwrap_or_default();
        }
        let mut command = self.command();
        command.args(["cat-file", "--batch=%(objectsize)"]);
        let is_small = |it: &&Entry| it.size <= LONGEST_NOTE;
        let answer =
            self.finish(command, hashes(&mut entries.iter().filter(is_small)).as_bytes())?;
        let mut answer = answer.as_slice();
        for entry in entries.iter_mut().filter(|it| it.size <= LONGEST_NOTE) {
            // A line with the size, the content and the end of a line.
            let Some(line) = answer.iter().position(|byte| *byte == b'\n') else { break };
            let end = line + 1 + entry.size as usize;
            let content = answer.get(line + 1..end).unwrap_or_default();
            answer = answer.get(end + 1..).unwrap_or_default();
            entry.size = size_in_note(content).unwrap_or(entry.size);
        }
        Ok(entries)
    }
}

struct Entry {
    path: PathBuf,
    hash: String,
    size: u64,
}

/// The pattern of a line that gives files to Git LFS, as a person writes it.
fn rule(line: &str) -> Option<String> {
    let line = line.trim();
    let (pattern, attributes) = match line.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => line.split_once(char::is_whitespace)?,
    };
    let is_rule = !pattern.starts_with('#') && !pattern.starts_with("[attr]");
    let is_large = attributes.split_whitespace().any(|it| it == "filter=lfs");
    (is_rule && is_large).then(|| pattern.replace("[[:space:]]", " "))
}

fn size_in_note(content: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(content.starts_with(NOTE).then_some(content)?).ok()?;
    text.lines().find_map(|line| line.strip_prefix("size "))?.trim().parse().ok()
}

/// The content is not in the folder yet.
fn is_note(path: &Path) -> bool {
    let mut start = Vec::new();
    let read =
        File::open(path).and_then(|file| file.take(NOTE.len() as u64).read_to_end(&mut start));
    read.is_ok() && start == NOTE
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};

    fn told(large: &Large) -> Vec<(String, usize, u64)> {
        large.patterns.iter().map(|it| (it.pattern.clone(), it.files, it.size)).collect()
    }

    fn row(pattern: &str, files: usize, size: u64) -> (String, usize, u64) {
        (pattern.to_owned(), files, size)
    }

    #[test]
    fn most_repositories_do_not_use_it() {
        let sandbox = Sandbox::new();
        let nothing = Large { is_installed: true, ..Large::default() };
        assert_eq!(sandbox.repository.large_files().unwrap(), nothing);
        sandbox.commit(".gitattributes", "*.txt text\n", "Texto");
        assert_eq!(sandbox.repository.large_files().unwrap(), nothing);
    }

    #[test]
    fn counts_the_files_of_each_pattern() {
        let sandbox = Sandbox::new().with_large_files();
        let filter = "filter=lfs diff=lfs merge=lfs -text";
        let rules = format!(
            "# *.no {filter}\n*.psd {filter}\n*.txt text\nfotos[[:space:]]novas/*.raw {filter}\n\
             *.zip {filter}\nold.zip -filter\n"
        );
        sandbox.write(".gitattributes", &rules);
        sandbox.write("sub/.gitattributes", &format!("*.bin {filter}\n"));
        for (name, size) in [
            ("a.psd", 2000),
            ("sub/b.psd", 3000),
            ("fotos novas/x.raw", 500),
            ("old.zip", 700),
            ("sub/z/c.bin", 100),
            ("d.bin", 100),
            ("nota.txt", 50),
        ] {
            sandbox.write(name, &"x".repeat(size));
        }
        sandbox.git(&["add", "."]);
        sandbox.git(&["commit", "-qm", "Grandes"]);
        let large = sandbox.repository.large_files().unwrap();
        let expected = [
            row("*.psd", 2, 5000),
            row("fotos novas/*.raw", 1, 500),
            row("*.zip", 0, 0),
            row("*.bin", 1, 100),
        ];
        assert_eq!(told(&large), expected);
        assert!(large.patterns[0].is_of_root() && !large.patterns[3].is_of_root());
        assert_eq!((large.missing, large.missing_size, large.is_installed), (0, 0, true));
    }

    #[test]
    fn tells_what_is_not_here_yet() {
        let sandbox = Sandbox::new().with_large_files();
        let rule = "*.psd filter=lfs diff=lfs merge=lfs -text\n";
        sandbox.commit(".gitattributes", rule, "Rastrear");
        sandbox.commit("a.psd", &"x".repeat(2000), "Capa");
        // As in a clone without the program.
        let note = sandbox.git(&["cat-file", "blob", ":a.psd"]);
        assert!(note.starts_with("version https://git-lfs"));
        fs::write(sandbox.path().join("a.psd"), note).unwrap();
        let large = sandbox.repository.large_files().unwrap();
        assert_eq!(told(&large), [row("*.psd", 1, 2000)]);
        assert_eq!((large.missing, large.missing_size), (1, 2000));
        // One that was deleted is not waiting to come.
        fs::remove_file(sandbox.path().join("a.psd")).unwrap();
        assert_eq!(sandbox.repository.large_files().unwrap().missing, 0);
    }
}
