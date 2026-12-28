//! Files that Git should not see: the `.gitignore` of the root.

use std::{ffi::OsStr, fs, io, os::unix::ffi::OsStrExt as _, path::PathBuf};

use super::{
    super::git::{GitError, Repository},
    Engine, Entry, Runner, about, list,
};

pub const IGNORE_FILE: &str = ".gitignore";

/// What to ignore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ignore {
    File(PathBuf),
    /// Everything with this extension, without the dot.
    Extension(String),
    Folder(PathBuf),
}

impl Ignore {
    /// The line of `.gitignore`.
    fn pattern(&self) -> Vec<u8> {
        match self {
            Self::File(path) => [b"/", escaped(path.as_os_str()).as_slice()].concat(),
            Self::Extension(extension) => {
                [b"*.", escaped(OsStr::new(extension)).as_slice()].concat()
            }
            Self::Folder(path) => {
                let path = escaped(path.as_os_str());
                [b"/", path.trim_ascii_end().strip_suffix(b"/").unwrap_or(&path), b"/"].concat()
            }
        }
    }
}

/// So that each letter of the name is only itself.
fn escaped(name: &OsStr) -> Vec<u8> {
    let mut pattern = Vec::new();
    for byte in name.as_bytes() {
        match byte {
            b'\\' | b'*' | b'?' | b'[' => pattern.extend([b'\\', *byte]),
            // A pattern ends with its line, and this stands for any letter.
            b'\n' | b'\r' => pattern.push(b'?'),
            _ => pattern.push(*byte),
        }
    }
    let end = pattern.iter().rposition(|byte| *byte != b' ').map_or(0, |last| last + 1);
    let spaces = pattern.split_off(end).len();
    pattern.extend(b"\\ ".repeat(spaces));
    pattern
}

fn read(repository: &Repository) -> io::Result<Vec<u8>> {
    match fs::read(repository.root().join(IGNORE_FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        content => content,
    }
}

impl Repository {
    /// The `.gitignore` of the root. Empty when there is none.
    pub fn ignore_file(&self) -> Result<String, GitError> {
        String::from_utf8(read(self)?).map_err(|_| GitError::NotText(IGNORE_FILE.into()))
    }
}

impl Engine {
    pub fn ignore(&self, what: &[Ignore]) -> Result<Entry, GitError> {
        let label = match what {
            [Ignore::Extension(extension)] => format!("Ignorar arquivos .{extension}"),
            [Ignore::File(path) | Ignore::Folder(path)] => {
                about("Ignorar", std::slice::from_ref(path))
            }
            _ => format!("Ignorar {} arquivos", what.len()),
        };
        self.perform(label, &[IGNORE_FILE.into()], |runner| add(runner, what))
    }

    /// The files leave the next commit, and from then on Git does not see them. In the folder, they
    /// stay as they are.
    pub fn untrack(&self, files: &[PathBuf]) -> Result<Entry, GitError> {
        self.perform(about("Parar de rastrear", files), &[IGNORE_FILE.into()], |runner| {
            let arguments = ["update-index", "--force-remove", "-z", "--stdin"];
            runner.run_with(arguments, &list(files))?;
            let what: Vec<_> = files.iter().cloned().map(Ignore::File).collect();
            add(runner, &what)
        })
    }

    /// Writes the whole file. `shown` is what it had when the user started to edit it.
    pub fn save_ignore_file(&self, shown: &str, text: &str) -> Result<Entry, GitError> {
        self.perform(format!("Editar o {IGNORE_FILE}"), &[IGNORE_FILE.into()], |runner| {
            if read(runner.repository())? != shown.as_bytes() {
                return Err(GitError::EditedElsewhere(IGNORE_FILE.into()));
            }
            write(runner, text.as_bytes(), text.as_bytes())
        })
    }
}

/// Adds the lines that are not there yet, at the end: the last one to speak about a file wins.
fn add(runner: &mut Runner<'_>, what: &[Ignore]) -> Result<(), GitError> {
    let mut content = read(runner.repository())?;
    let is_windows = content.windows(2).any(|pair| pair == b"\r\n");
    let end: &[u8] = if is_windows { b"\r\n" } else { b"\n" };
    let mut added = Vec::new();
    for pattern in what.iter().map(Ignore::pattern) {
        // One that comes later may bring the file back.
        let holds = |lines: &[u8]| {
            let mut lines = lines.split(|byte| *byte == b'\n').rev().map(<[u8]>::trim_ascii_end);
            lines.find(|line| *line == pattern || line.starts_with(b"!")) == Some(&pattern)
        };
        if !holds(&content) && !holds(&added) {
            added.extend([pattern.as_slice(), end].concat());
        }
    }
    if added.is_empty() {
        return Ok(());
    }
    if content.last().is_some_and(|byte| *byte != b'\n') {
        content.extend(end);
    }
    content.extend(&added);
    write(runner, &content, &added)
}

fn write(runner: &mut Runner<'_>, content: &[u8], news: &[u8]) -> Result<(), GitError> {
    runner.note(&format!("# grava em {IGNORE_FILE}"), news);
    // Not aside and then in place, which would lose who may read it. The engine has a copy.
    Ok(fs::write(runner.repository().root().join(IGNORE_FILE), content)?)
}
