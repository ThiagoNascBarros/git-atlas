//! The files that Git could not join by itself.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use super::{GitError, MergeSide, OperationKind, Repository};

/// Where each side comes from, such as the name of a branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideNames {
    pub current: String,
    pub incoming: String,
}

/// The versions of a file, with `\n` as the line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versions {
    pub base: String,
    pub current: String,
    pub incoming: String,
    /// The file as it is now, with the markers of Git or already solved in part.
    pub text: String,
    /// The bytes of the file, to know if it changes meanwhile.
    pub(crate) seen: Vec<u8>,
    ending: Ending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Lf,
    CrLf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictKind {
    Text(Box<Versions>),
    /// This side does not have the file, and the other one changed it.
    Missing(MergeSide),
    /// None of the sides has it, as when each one gave it another name.
    Gone,
    /// An image, a link and the like: only one of the sides can be taken, and whole.
    NotText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictFile {
    pub path: PathBuf,
    pub names: SideNames,
    pub kind: ConflictKind,
    /// The hashes of the versions, to tell this conflict from another one in the same file.
    pub(crate) version: String,
}

/// A version in the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stage {
    pub mode: String,
    pub hash: String,
}

impl Stage {
    pub(super) fn is_file(&self) -> bool {
        self.mode.starts_with("100")
    }

    /// Another repository, inside this one.
    pub fn is_repository(&self) -> bool {
        self.mode == "160000"
    }
}

impl Versions {
    /// `None` when one of them is not a text.
    fn new(base: Vec<u8>, current: Vec<u8>, incoming: Vec<u8>, seen: Vec<u8>) -> Option<Self> {
        let read = |bytes: Vec<u8>| match bytes.contains(&0) {
            true => None,
            false => String::from_utf8(bytes).ok(),
        };
        let texts = [read(base)?, read(current)?, read(incoming)?];
        let text = read(seen.clone())?;
        // With both endings in the same file, each line has to keep its own.
        let is_mixed = |text: &String| {
            let (all, windows) = (text.matches('\n').count(), text.matches("\r\n").count());
            windows > 0 && windows < all
        };
        let is_plain = !texts.iter().any(is_mixed);
        // The markers of an old Git have the other ending, so the most common one counts.
        let windows = text.matches("\r\n").count();
        let ending = match is_plain && windows * 2 > text.matches('\n').count() {
            true => Ending::CrLf,
            false => Ending::Lf,
        };
        let plain = |text: String| if is_plain { text.replace("\r\n", "\n") } else { text };
        let [base, current, incoming] = texts.map(plain);
        Some(Self { base, current, incoming, text: plain(text), seen, ending })
    }

    /// The bytes of the file with this text.
    pub(crate) fn encode(&self, text: &str) -> Vec<u8> {
        match self.ending {
            Ending::Lf => text.as_bytes().to_vec(),
            Ending::CrLf => text.replace('\n', "\r\n").into_bytes(),
        }
    }
}

impl Repository {
    /// The base, the current and the incoming versions of a file, for those there are.
    pub(crate) fn stages(&self, path: &Path) -> Result<[Option<Stage>; 3], GitError> {
        let mut found = [None, None, None];
        let arguments = ["ls-files", "--unmerged", "-z", "--"].map(OsStr::new);
        let output = self.run(arguments.into_iter().chain([path.as_os_str()]))?;
        for entry in String::from_utf8_lossy(&output).split('\0') {
            // `100644 <hash> 2<tab>path`
            let mut parts = entry.split_whitespace();
            let (Some(mode), Some(hash), Some(stage)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let slot = stage.parse::<usize>().ok().and_then(|stage| stage.checked_sub(1));
            if let Some(slot) = slot.and_then(|slot| found.get_mut(slot)) {
                *slot = Some(Stage { mode: mode.to_owned(), hash: hash.to_owned() });
            }
        }
        Ok(found)
    }

    /// Who each side is, in a word or two.
    pub fn side_names(&self) -> Result<SideNames, GitError> {
        let status = self.status()?;
        let head = || self.name_of("HEAD").unwrap_or_else(|| "HEAD".to_owned());
        let current = status.branch.unwrap_or_else(head);
        let kind = status.operation.map(|operation| operation.kind);
        let incoming = match kind {
            Some(OperationKind::Rebase { .. }) => self.title_of("REBASE_HEAD"),
            Some(OperationKind::Merge) => self.name_of("MERGE_HEAD"),
            Some(OperationKind::CherryPick) => self.title_of("CHERRY_PICK_HEAD"),
            Some(OperationKind::Revert) => self.title_of("REVERT_HEAD"),
            None => None,
        };
        // Without a commit coming in, it is a stash being applied.
        let incoming = incoming.unwrap_or_else(|| "alterações guardadas".to_owned());
        Ok(SideNames { current, incoming })
    }

    /// The branch that is at this commit, or else the title of the commit.
    fn name_of(&self, commit: &str) -> Option<String> {
        let points = format!("--points-at={commit}");
        let arguments = ["for-each-ref", "--format=%(refname:short)", &points];
        let folders = ["refs/heads", "refs/remotes"];
        let branches = self.run(arguments.into_iter().chain(folders)).ok()?;
        let branches = String::from_utf8_lossy(&branches);
        branches.lines().next().map(str::to_owned).or_else(|| self.title_of(commit))
    }

    pub(crate) fn title_of(&self, commit: &str) -> Option<String> {
        let title = self.run(["log", "--max-count=1", "--format=%s", commit, "--"]).ok()?;
        let title = String::from_utf8_lossy(&title).trim().to_owned();
        (!title.is_empty()).then_some(title)
    }

    /// Everything about the conflict of a file. Fails when there is none any more.
    pub fn conflict(&self, path: &Path) -> Result<ConflictFile, GitError> {
        let stages = self.stages(path)?;
        if stages.iter().all(Option::is_none) {
            return Err(GitError::NoConflict(path.to_path_buf()));
        }
        let hash =
            |stage: &Option<Stage>| stage.as_ref().map_or("", |stage| &stage.hash).to_owned();
        let version = stages.iter().map(hash).collect::<Vec<_>>().join(" ");
        let kind = self.conflict_kind(path, stages)?;
        Ok(ConflictFile { path: path.to_path_buf(), names: self.side_names()?, kind, version })
    }

    fn conflict_kind(
        &self,
        path: &Path,
        stages: [Option<Stage>; 3],
    ) -> Result<ConflictKind, GitError> {
        let [base, current, incoming] = stages;
        let (current, incoming) = match (current, incoming) {
            (Some(current), Some(incoming)) => (current, incoming),
            (None, None) => return Ok(ConflictKind::Gone),
            (None, _) => return Ok(ConflictKind::Missing(MergeSide::Current)),
            (_, None) => return Ok(ConflictKind::Missing(MergeSide::Incoming)),
        };
        let file = self.root().join(path);
        let all_files = [Some(&current), Some(&incoming), base.as_ref()];
        // Following a link could lead to writing outside the repository.
        let is_file = file.symlink_metadata().is_ok_and(|about| about.is_file());
        if !is_file || !all_files.into_iter().flatten().all(Stage::is_file) {
            return Ok(ConflictKind::NotText);
        }
        let read = |stage: &Stage| self.run(["cat-file", "blob", &stage.hash]);
        let base = base.as_ref().map_or(Ok(Vec::new()), read)?;
        let versions = Versions::new(base, read(&current)?, read(&incoming)?, fs::read(file)?);
        Ok(versions.map_or(ConflictKind::NotText, |it| ConflictKind::Text(Box::new(it))))
    }

    /// How many bytes a side has. `None` when it does not have the file.
    pub fn side_size(&self, path: &Path, side: MergeSide) -> Result<Option<u64>, GitError> {
        let [_, current, incoming] = self.stages(path)?;
        let stage = match side {
            MergeSide::Current => current,
            MergeSide::Incoming => incoming,
        };
        let Some(stage) = stage.filter(|stage| !stage.is_repository()) else { return Ok(None) };
        let size = self.run(["cat-file", "-s", &stage.hash])?;
        let size = String::from_utf8_lossy(&size).trim().parse();
        size.map(Some).map_err(|error| io::Error::other(error).into())
    }
}
