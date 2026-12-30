//! Opening the programs, and waiting for them.

use std::{
    ffi::OsString,
    fs::{self, File},
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use super::{LIBRARY, Purpose, Tool, Way, clean, shell};
use crate::vcs::git::{Compared, DiffSource, GitError, Repository};

/// Who closes before this, with an error and with nothing done, did not open.
const TOO_SOON: Duration = Duration::from_secs(1);

/// The library of an old Git gets ready by itself.
const RUN: &str = r#"if type initialize_merge_tool >/dev/null 2>&1; then
    initialize_merge_tool "$GITATLAS_TOOL" || exit 1
fi
run_merge_tool "$GITATLAS_TOOL""#;

/// What to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Errand {
    /// The conflicts of this file.
    Merge(PathBuf),
    Compare(DiffSource),
    /// This file, to be read or written.
    Edit(PathBuf),
}

impl Errand {
    pub fn path(&self) -> &Path {
        match self {
            Self::Merge(path) | Self::Edit(path) => path,
            Self::Compare(source) => &source.change().path,
        }
    }
}

/// The files, in the names that the programs of Git know.
struct Files {
    base: PathBuf,
    local: PathBuf,
    remote: PathBuf,
    /// The one in the folder, that gets the result.
    merged: PathBuf,
    has_base: bool,
}

impl Tool {
    /// Opens it and waits until it closes. Returns whether the file in the folder changed.
    ///
    /// Blocks for as long as someone works there: it needs a thread of its own.
    pub fn open(&self, repository: &Repository, errand: &Errand) -> Result<bool, GitError> {
        // Gone after the program closes. If GitAtlas closes first, the program still has them.
        let folder = tempfile::Builder::new().prefix("gitatlas-").tempdir()?;
        let merged = repository.root().join(errand.path());
        let mut command = self.command(repository, errand, folder.path())?;
        let before = fs::read(&merged).ok();
        let said = folder.path().join("said");
        // A file, because nobody would read a pipe if GitAtlas closed.
        command.stderr(File::create(&said)?);
        // Out of the reach of a Ctrl+C in the terminal that opened GitAtlas.
        command.process_group(0);
        let start = Instant::now();
        let failed = |said: String| GitError::ToolFailed { place: self.place(), said };
        let status = command.status().map_err(|error| failed(format!("{error}.")))?;
        let has_changed = fs::read(&merged).ok() != before;
        if !status.success() && !has_changed && start.elapsed() < TOO_SOON {
            let said = String::from_utf8_lossy(&fs::read(&said)?).trim().to_owned();
            let last = said.lines().last().unwrap_or("O programa fechou logo depois de abrir.");
            return Err(failed(last.to_owned()));
        }
        Ok(has_changed)
    }

    fn command(
        &self,
        repository: &Repository,
        errand: &Errand,
        folder: &Path,
    ) -> Result<Command, GitError> {
        let root = repository.root();
        let (purpose, files) = match errand {
            Errand::Merge(path) => (Purpose::Merge, sides(repository, path, folder)?),
            Errand::Compare(source) => (Purpose::Compare, compared(repository, source, folder)?),
            Errand::Edit(path) => {
                let file = root.join(path);
                if !file.is_file() {
                    return Err(GitError::NotForTools(path.clone()));
                }
                let (program, target) = match &self.way {
                    Way::VsCode(program) => (program, file),
                    // It opens folders and solutions, and not a file by itself.
                    Way::Olaria(program) => (program, root.to_path_buf()),
                    Way::Git(_) | Way::Command(_) => {
                        return Err(GitError::NotForTools(path.clone()));
                    }
                };
                let mut command = clean(Command::new(program), root);
                command.arg(target);
                return Ok(command);
            }
        };
        let Files { base, local, remote, merged, has_base } = files;
        let mut command = match &self.way {
            Way::Olaria(program) => {
                let mut command = clean(Command::new(program), root);
                command.arg(root);
                return Ok(command);
            }
            Way::VsCode(program) => {
                let mut command = clean(Command::new(program), root);
                match purpose {
                    Purpose::Merge => {
                        command.args(["--wait", "--merge"]).args([remote, local, base, merged]);
                    }
                    Purpose::Compare => {
                        command.args(["--wait", "--diff"]).args([local, remote]);
                    }
                }
                return Ok(command);
            }
            Way::Git(name) => {
                let run = format!("{LIBRARY}{RUN} {has_base}");
                let mut command = shell(repository.git(), root, purpose, &run);
                command.env("GITATLAS_TOOL", name).env("BACKUP", folder.join("backup"));
                command
            }
            Way::Command(command) => shell(repository.git(), root, purpose, command),
        };
        command.env("BASE", base).env("LOCAL", local).env("REMOTE", remote).env("MERGED", merged);
        Ok(command)
    }
}

fn sides(repository: &Repository, path: &Path, folder: &Path) -> Result<Files, GitError> {
    let sides = repository.conflict_sides(path)?;
    let has_base = sides.base.is_some();
    Ok(Files {
        base: write(folder, path, "BASE", &sides.base.unwrap_or_default())?,
        local: write(folder, path, "LOCAL", &sides.current)?,
        remote: write(folder, path, "REMOTE", &sides.incoming)?,
        merged: repository.root().join(path),
        has_base,
    })
}

fn compared(
    repository: &Repository,
    source: &DiffSource,
    folder: &Path,
) -> Result<Files, GitError> {
    let change = source.change();
    let old = change.original.as_deref().unwrap_or(&change.path);
    let file = |side, path, name| match side {
        Compared::Nothing => write(folder, path, name, &[]),
        Compared::Content(content) => write(folder, path, name, &content),
        Compared::File(path) => Ok(path),
    };
    let [before, after] = repository.compared(source)?;
    let local = file(before, old, "LOCAL")?;
    let remote = file(after, &change.path, "REMOTE")?;
    let merged = repository.root().join(&change.path);
    // As Git does: the older one is the base of both.
    Ok(Files { base: local.clone(), local, remote, merged, has_base: true })
}

/// As `tabs_LOCAL.rs`: the program shows the name, and knows the language by the extension.
fn write(folder: &Path, path: &Path, side: &str, content: &[u8]) -> Result<PathBuf, GitError> {
    let mut name: OsString = path.file_stem().unwrap_or_default().to_owned();
    name.push(format!("_{side}"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    let file = folder.join(name);
    fs::write(&file, content)?;
    Ok(file)
}
