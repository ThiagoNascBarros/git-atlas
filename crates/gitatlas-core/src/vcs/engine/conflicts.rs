//! Solving the conflicts of a file, and what was solved until now in one that is not done yet.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{
    super::git::{ConflictFile, ConflictKind, GitError, MergeSide, Stage},
    Engine, Entry, about, list,
};
use crate::support::fs::{read_json, write_json};

/// How far the user went in a file. The repository only has it once everything is solved.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Draft {
    /// Of which conflict it is.
    version: String,
    /// The file when it was read. If it is another one, someone went on outside of the app.
    file: String,
    /// With the markers of Git around what is still missing.
    text: String,
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Engine {
    /// Writes the result of a merge, which ends the conflict of the file.
    pub fn solve(&self, conflict: &ConflictFile, text: &str) -> Result<Entry, GitError> {
        let path = conflict.path.clone();
        let ConflictKind::Text(versions) = &conflict.kind else {
            return Err(GitError::NotText(path));
        };
        let files = [path];
        self.perform(about("Resolver", &files), &files, |runner| {
            let [path] = &files;
            if runner.repository().conflict(path)?.version != conflict.version {
                return Err(GitError::EditedElsewhere(path.clone()));
            }
            let file = runner.repository().root().join(path);
            if fs::read(&file)? != versions.seen {
                return Err(GitError::EditedElsewhere(path.clone()));
            }
            let content = versions.encode(text);
            runner.note(&format!("# grava em {}", path.display()), &content);
            // Not aside and then in place, which would lose who may read it. There is a copy.
            fs::write(file, content)?;
            runner.run_with(STAGE, &list(&files)).map(|_| ())
        })
    }

    /// Ends the conflicts of the files with the whole version of this side. When it has none, the
    /// file goes away.
    pub fn take_side(&self, files: &[PathBuf], side: MergeSide) -> Result<Entry, GitError> {
        let (mut there, mut gone, mut inner) = (Vec::new(), Vec::new(), Vec::new());
        for path in files {
            let stages = self.repository().stages(path)?;
            if stages.iter().all(Option::is_none) {
                return Err(GitError::NoConflict(path.clone()));
            }
            let [_, current, incoming] = stages;
            let stage = match side {
                MergeSide::Current => current,
                MergeSide::Incoming => incoming,
            };
            match stage {
                Some(stage) if stage.is_repository() => inner.push((path, stage)),
                Some(_) => there.push(path.clone()),
                None => gone.push(path.clone()),
            }
        }
        let verb = match side {
            MergeSide::Current => "Ficar com Atual em",
            MergeSide::Incoming => "Ficar com Entrada em",
        };
        self.perform(about(verb, files), &[there.as_slice(), &gone].concat(), |runner| {
            if !there.is_empty() {
                let stage = match side {
                    MergeSide::Current => "--stage=2",
                    MergeSide::Incoming => "--stage=3",
                };
                let arguments = ["checkout-index", "--force", stage, "-z", "--stdin"];
                runner.run_with(arguments, &list(&there))?;
                runner.run_with(STAGE, &list(&there))?;
            }
            for (path, Stage { mode, hash }) in &inner {
                let mut entry = format!("{mode} {hash}\t").into_bytes();
                entry.extend(list(std::slice::from_ref(*path)));
                runner.run_with(["update-index", "-z", "--index-info"], &entry)?;
            }
            leave(runner, &gone)
        })
    }

    /// Ends the conflicts of the files without them.
    pub fn delete_conflicted(&self, files: &[PathBuf]) -> Result<Entry, GitError> {
        self.perform(about("Apagar", files), files, |runner| leave(runner, files))
    }

    fn draft_file(&self, path: &Path) -> PathBuf {
        use std::os::unix::ffi::OsStrExt as _;
        let name = digest(path.as_os_str().as_bytes());
        self.merge_drafts().join(name).with_extension("json")
    }

    pub(super) fn merge_drafts(&self) -> PathBuf {
        self.folder.join("merge")
    }

    /// Where the user stopped in this file, with the markers of Git around what was missing.
    pub fn merge_draft(&self, conflict: &ConflictFile) -> Option<String> {
        let ConflictKind::Text(versions) = &conflict.kind else { return None };
        let draft: Draft = read_json(&self.draft_file(&conflict.path)).ok()?;
        let is_this = draft.version == conflict.version && draft.file == digest(&versions.seen);
        is_this.then_some(draft.text)
    }

    /// Keeps how far the user went in this file, without changing the repository.
    pub fn save_merge_draft(&self, conflict: &ConflictFile, text: &str) -> io::Result<()> {
        let ConflictKind::Text(versions) = &conflict.kind else { return Ok(()) };
        let draft = Draft {
            version: conflict.version.clone(),
            file: digest(&versions.seen),
            text: text.to_owned(),
        };
        write_json(&self.draft_file(&conflict.path), &draft)
    }
}

const STAGE: [&str; 6] = ["update-index", "--add", "--remove", "--replace", "-z", "--stdin"];

fn leave(runner: &mut super::Runner<'_>, files: &[PathBuf]) -> Result<(), GitError> {
    // There is a limit for the size of a command.
    files.chunks(1_000).try_for_each(|files| {
        let arguments = ["rm", "-q", "-f", "--"].map(Path::new);
        runner.run(arguments.into_iter().chain(files.iter().map(PathBuf::as_path))).map(|_| ())
    })
}
