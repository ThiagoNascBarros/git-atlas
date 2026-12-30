//! How a repository is at some moment.

mod delta;

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    thread,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

pub use self::delta::Delta;
use self::delta::differences;
use super::{
    super::git::{GitError, OperationKind, Repository},
    copies::{Copies, Copy},
    settings::{Settings, are_same, read_settings},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Back,
    Forward,
}

/// What it was and what it became.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Pair<T>(T, T);

impl<T: PartialEq + Clone> Pair<T> {
    fn new(before: &T, after: &T) -> Option<Self> {
        (before != after).then(|| Self(before.clone(), after.clone()))
    }

    /// From where and to where to go.
    fn along(&self, direction: Direction) -> (&T, &T) {
        match direction {
            Direction::Back => (&self.1, &self.0),
            Direction::Forward => (&self.0, &self.1),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stash {
    hash: String,
    message: String,
}

/// A path of the repository. JSON only has text, and a path may not be.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
enum Name {
    Text(String),
    Bytes(Vec<u8>),
}

impl Name {
    fn new(bytes: &[u8]) -> Self {
        match std::str::from_utf8(bytes) {
            Ok(text) => Self::Text(text.to_owned()),
            Err(_) => Self::Bytes(bytes.to_vec()),
        }
    }

    fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes,
        }
    }

    fn in_repository(&self, repository: &Repository) -> PathBuf {
        repository.root().join(OsStr::from_bytes(self.bytes()))
    }
}

const BRANCHES: &str = "refs/heads/";
/// The copies of the branches of the servers. Any fetch changes them.
const SERVERS: &str = "refs/remotes/";

/// Maps as lists of pairs: a key of JSON can only be a text.
mod pairs {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<K: Serialize, V: Serialize, S: Serializer>(
        map: &BTreeMap<K, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(map)
    }

    pub fn deserialize<'de, K, V, D>(deserializer: D) -> Result<BTreeMap<K, V>, D::Error>
    where
        K: Deserialize<'de> + Ord,
        V: Deserialize<'de>,
        D: Deserializer<'de>,
    {
        Ok(Vec::<(K, V)>::deserialize(deserializer)?.into_iter().collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// The full name of the branch, or a commit.
    head: String,
    /// Each one with its commit or, when it points to another, with the full name of that one.
    references: BTreeMap<String, String>,
    /// Each path with `mode hash stage`. In a conflict, there are up to three.
    #[serde(with = "pairs")]
    index: BTreeMap<Name, Vec<String>>,
    /// The newest comes first.
    stashes: Vec<Stash>,
    /// What the configuration says of each branch, such as the one of the server that it follows, of
    /// each server, and the names of Git Flow.
    branches: Settings,
    /// Only what was before an operation goes to the disk.
    #[serde(skip)]
    pub operation: Option<OperationKind>,
    /// To tell the operation from another one.
    #[serde(skip)]
    origin: Option<String>,
    #[serde(with = "pairs")]
    files: BTreeMap<Name, Option<Copy>>,
    /// The files of Git about a search for the commit with an error.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bisect: BTreeMap<String, String>,
}

impl State {
    /// Keeps a copy of each of the `files`.
    pub fn read(
        repository: &Repository,
        files: &[PathBuf],
        copies: &Copies,
    ) -> Result<Self, GitError> {
        Self::read_with(repository, files, |path| copies.keep(path))
    }

    /// The same, after something was done: a folder may have come in the place of a file, which is
    /// then not there anymore.
    pub fn read_after(
        repository: &Repository,
        files: &[PathBuf],
        copies: &Copies,
    ) -> Result<Self, GitError> {
        Self::read_with(repository, files, |path| match copies.keep(path) {
            Err(GitError::NotAFile(_)) if path.is_dir() => Ok(None),
            copy => copy,
        })
    }

    fn read_with(
        repository: &Repository,
        files: &[PathBuf],
        keep: impl Fn(&Path) -> Result<Option<Copy>, GitError>,
    ) -> Result<Self, GitError> {
        // Most of the time goes to starting each process, so they start together.
        let mut state = thread::scope(|scope| {
            let references = scope.spawn(|| read_references(repository));
            let index = scope.spawn(|| read_index(repository));
            let stashes = scope.spawn(|| read_stashes(repository));
            let branches = scope.spawn(|| read_settings(repository));
            let operation = scope.spawn(|| repository.operation());
            let bisect = scope.spawn(|| repository.bisect_files());
            let head = read_head(repository)?;
            let operation = finished(operation.join())?;
            Ok::<_, GitError>(Self {
                head,
                references: finished(references.join())?,
                index: finished(index.join())?,
                stashes: finished(stashes.join())?,
                branches: finished(branches.join())?,
                operation: operation.as_ref().map(|operation| operation.kind),
                origin: operation.map(|operation| operation.origin),
                files: BTreeMap::new(),
                bisect: finished(bisect.join())?,
            })
        })?;
        for file in files {
            let name = Name::new(file.as_os_str().as_bytes());
            let copy = keep(&name.in_repository(repository))?;
            state.files.insert(name, copy);
        }
        Ok(state)
    }

    /// The commit that is checked out. `None` before the first one.
    pub fn commit(&self) -> Option<&String> {
        match self.head.starts_with("refs/") {
            true => self.references.get(&self.head),
            false => Some(&self.head),
        }
    }

    /// The same from the start to the end of an operation, and only for it.
    pub fn origin(&self) -> Option<String> {
        let origin = self.origin.as_ref()?;
        // These two only move at the end.
        let is_whole = origin.starts_with("rebase ") || origin.starts_with("sequence ");
        let commit = self.commit().filter(|_| !is_whole);
        Some(format!("{origin} {}", commit.map_or("", String::as_str)))
    }

    /// The files of which there is a copy.
    pub fn files(&self) -> Vec<PathBuf> {
        self.files.keys().map(|name| PathBuf::from(OsStr::from_bytes(name.bytes()))).collect()
    }

    /// The names of the copies.
    pub fn copies(&self) -> impl Iterator<Item = &str> {
        self.files.values().flatten().map(|copy| copy.content.as_str())
    }

    /// This same state, with the references that others changed since then. `mine` is what the
    /// operation changed, besides the branch that it is about.
    pub fn with_others<'a>(
        mut self,
        after: &Self,
        mine: impl IntoIterator<Item = &'a Delta>,
    ) -> Self {
        let changed = mine.into_iter().flat_map(|delta| &delta.references);
        let changed: BTreeSet<_> = changed.map(|(name, _)| name).collect();
        let is_mine = |name: &String| *name == self.head || changed.contains(name);
        let others = after.references.iter().filter(|(name, _)| !is_mine(name));
        let mut references: BTreeMap<_, _> =
            others.map(|(name, hash)| (name.clone(), hash.clone())).collect();
        let kept = self.references.iter().filter(|(name, _)| is_mine(name));
        references.extend(kept.map(|(name, hash)| (name.clone(), hash.clone())));
        self.references = references;
        self
    }

    /// The same for two states that are the same, without the files. What the configuration says of a
    /// branch is not here, and neither is what any fetch changes, such as the tags: they only matter
    /// to who changes them, and the delta tells.
    pub fn digest(&self) -> String {
        let is_branch = |(name, _): &(&String, &String)| name.starts_with(BRANCHES);
        let branches: BTreeMap<_, _> = self.references.iter().filter(is_branch).collect();
        let all = (&self.head, branches, &self.index, &self.stashes, &self.operation);
        let mut all = format!("{all:?}");
        // Only when there is one: what the journal already has goes on being good.
        if !self.bisect.is_empty() {
            all += &format!("{:?}", self.bisect);
        }
        let digest = Sha256::digest(all);
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The tags, and what is known of the servers, are as the delta left them.
    pub fn has_others_of(&self, delta: &Delta, direction: Direction) -> bool {
        let mut others = delta.references.iter().filter(|(name, _)| !name.starts_with(BRANCHES));
        others.all(|(name, pair)| self.references.get(name) == pair.along(direction).0.as_ref())
    }

    /// With `moves`, what changed in the index also changed in the work tree.
    pub fn delta(&self, after: &Self, moves: bool) -> Delta {
        let files = differences(&self.files, &after.files);
        let copied = || {
            let changed: BTreeSet<_> = files.iter().map(|(name, _)| name).collect();
            self.files.keys().filter(|name| !changed.contains(name)).cloned().collect()
        };
        let mut branches = differences(&self.branches, &after.branches);
        // One that was in a file came without the secrets, and that is not a change.
        branches.retain(|(_, Pair(before, after))| !are_same(before.as_ref(), after.as_ref()));
        let mut references = differences(&self.references, &after.references);
        // It was a fetch, that may run at the same time, and not what is being done.
        if !branches.iter().any(|(name, _)| name.starts_with("remote.")) {
            references.retain(|(name, _)| !name.starts_with(SERVERS));
        }
        Delta {
            still: moves.then(copied),
            branches,
            head: Pair::new(&self.head, &after.head),
            references,
            index: differences(&self.index, &after.index),
            stashes: Pair::new(&self.stashes, &after.stashes),
            bisect: differences(&self.bisect, &after.bisect),
            worktree: None,
            inner: None,
            files: files
                .into_iter()
                .map(|(name, Pair(before, after))| (name, Pair(before.flatten(), after.flatten())))
                .collect(),
        }
    }
}

fn finished<T>(result: thread::Result<Result<T, GitError>>) -> Result<T, GitError> {
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn read_head(repository: &Repository) -> Result<String, GitError> {
    let head = match repository.run(["symbolic-ref", "-q", "HEAD"]) {
        Err(GitError::Failed(_)) => repository.run(["rev-parse", "HEAD"])?,
        head => head?,
    };
    Ok(text(&head).trim_end().to_owned())
}

fn read_references(repository: &Repository) -> Result<BTreeMap<String, String>, GitError> {
    let format = "--format=%(refname) %(objectname) %(symref)";
    let kinds = [BRANCHES, "refs/tags/", "refs/bisect/", SERVERS];
    let output = text(&repository.run(["for-each-ref", format].into_iter().chain(kinds))?);
    let pairs = output.lines().filter_map(|line| {
        let (name, rest) = line.split_once(' ')?;
        match rest.split_once(' ')? {
            (hash, "") => Some((name, hash)),
            // Such as `origin/HEAD`, that tells the main branch of a server.
            (_, target) if name.starts_with(SERVERS) => Some((name, target)),
            // Goes along with the one it points to.
            _ => None,
        }
    });
    Ok(pairs.map(|(name, to)| (name.to_owned(), to.to_owned())).collect())
}

fn read_index(repository: &Repository) -> Result<BTreeMap<Name, Vec<String>>, GitError> {
    let mut index = BTreeMap::<_, Vec<_>>::new();
    for entry in repository.run(["ls-files", "--stage", "-z"])?.split(|byte| *byte == 0) {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else { continue };
        index.entry(Name::new(&entry[tab + 1..])).or_default().push(text(&entry[..tab]));
    }
    Ok(index)
}

fn read_stashes(repository: &Repository) -> Result<Vec<Stash>, GitError> {
    let output = text(&repository.run(["stash", "list", "-z", "--format=%H %gs"])?);
    let pairs = output.split('\0').filter_map(|line| line.split_once(' '));
    Ok(pairs
        .map(|(hash, message)| Stash { hash: hash.to_owned(), message: message.to_owned() })
        .collect())
}
