//! How a repository is at some moment, and the difference between two moments.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    io,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    thread,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{
    super::git::{GitError, OperationKind, Repository},
    copies::{Copies, Copy, look},
    runner::Runner,
    settings::{Setting, Settings, are_same, read_settings},
};

/// What update-ref writes in the reflog.
const REASON: &str = "gitatlas: volta";
const SECRET_LOST: &str = "O endereço do remoto voltou sem a senha, que o GitAtlas não guarda. O Git \
                           vai pedir de novo.";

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
        let digest = Sha256::digest(format!("{all:?}"));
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
    let kinds = [BRANCHES, "refs/tags/", SERVERS];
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

type Differences<K, V> = Vec<(K, Pair<Option<V>>)>;

fn differences<K: Ord + Clone, V: PartialEq + Clone>(
    before: &BTreeMap<K, V>,
    after: &BTreeMap<K, V>,
) -> Differences<K, V> {
    let names: BTreeSet<&K> = before.keys().chain(after.keys()).collect();
    let difference = |name: &K| {
        let (before, after) = (before.get(name), after.get(name));
        (before != after).then(|| (name.clone(), Pair(before.cloned(), after.cloned())))
    };
    names.into_iter().filter_map(difference).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Delta {
    #[serde(skip_serializing_if = "Option::is_none")]
    head: Option<Pair<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    references: Differences<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    index: Differences<Name, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stashes: Option<Pair<Vec<Stash>>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Differences<Name, Copy>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    branches: Differences<String, Vec<Setting>>,
    /// The files of the work tree went along with the index, except these and the ones in `files`.
    /// Git has what was in them, so they need no copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    still: Option<BTreeSet<Name>>,
}

/// Nothing is where this file has to come, or in the way to it, besides these ones.
fn is_free(path: &Path, files: &BTreeSet<PathBuf>, root: &Path) -> bool {
    let is_file = |path: &Path| path.symlink_metadata().is_ok_and(|it| !it.is_dir());
    let mut folders = path.ancestors().skip(1).take_while(|folder| *folder != root);
    folders.all(|folder| !is_file(folder) || files.contains(folder)) && has_only(path, files)
}

/// There is nothing in this path, or only a folder with some of these files.
fn has_only(path: &Path, files: &BTreeSet<PathBuf>) -> bool {
    let Ok(about) = path.symlink_metadata() else { return true };
    if !about.is_dir() {
        return files.contains(path);
    }
    let Ok(inside) = path.read_dir() else { return false };
    let mut inside = inside.peekable();
    // An empty one was made by someone else: Git has none.
    inside.peek().is_some() && inside.all(|it| it.is_ok_and(|it| has_only(&it.path(), files)))
}

/// A repository inside this one: its files are its own.
fn is_inner(entry: &Option<Vec<String>>) -> bool {
    entry.iter().flatten().any(|entry| entry.starts_with("160000 "))
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        Self { still: None, ..self.clone() } == Self::default()
    }

    pub fn has_references(&self) -> bool {
        !self.references.is_empty()
    }

    /// Nothing changed besides what is ready for the next commit.
    pub fn is_only_index(&self) -> bool {
        Self { still: None, index: Vec::new(), ..self.clone() } == Self::default()
    }

    /// The files that go along with the index, and whether there is one before and after.
    fn moved(&self, direction: Direction) -> impl Iterator<Item = (&Name, bool, bool)> {
        let copied: BTreeSet<_> = self.files.iter().map(|(name, _)| name).collect();
        let still = self.still.as_ref();
        self.index.iter().filter_map(move |(name, pair)| {
            let is_moved = !still?.contains(name) && !copied.contains(name);
            let (from, to) = pair.along(direction);
            let is_mine = is_moved && !is_inner(from) && !is_inner(to);
            is_mine.then_some((name, from.is_some(), to.is_some()))
        })
    }

    /// The files that are there now, and may leave.
    fn there(&self, direction: Direction, repository: &Repository) -> BTreeSet<PathBuf> {
        let copied = self.files.iter().filter(|(_, pair)| pair.along(direction).0.is_some());
        let copied = copied.map(|(name, _)| name);
        let moved = self.moved(direction).filter(|(_, was_there, _)| *was_there);
        let names = copied.chain(moved.map(|(name, _, _)| name));
        names.map(|name| name.in_repository(repository)).collect()
    }

    /// Nobody touched the files that will go along with the index.
    fn moved_match(&self, direction: Direction, repository: &Repository) -> Result<bool, GitError> {
        let there = self.there(direction, repository);
        let mut moved = self.moved(direction).peekable();
        if moved.peek().is_none() {
            return Ok(true);
        }
        let changed = repository.run(["diff", "--name-only", "--no-renames", "-z"])?;
        let changed: BTreeSet<_> = changed.split(|byte| *byte == 0).collect();
        Ok(moved.all(|(name, was_there, _)| match was_there {
            true => !changed.contains(name.bytes()),
            false => is_free(&name.in_repository(repository), &there, repository.root()),
        }))
    }

    fn branches_match(
        &self,
        direction: Direction,
        repository: &Repository,
    ) -> Result<bool, GitError> {
        if self.branches.is_empty() {
            return Ok(true);
        }
        let now = read_settings(repository)?;
        Ok(self
            .branches
            .iter()
            .all(|(name, it)| are_same(now.get(name), it.along(direction).0.as_ref())))
    }

    pub fn copies(&self) -> impl Iterator<Item = &Copy> {
        self.files.iter().flat_map(|(_, Pair(before, after))| before.iter().chain(after))
    }

    /// What it changed outside of the references and the index is as it was left.
    pub fn is_as_left(
        &self,
        direction: Direction,
        repository: &Repository,
    ) -> Result<bool, GitError> {
        let there = self.there(direction, repository);
        for (name, pair) in &self.files {
            let from = pair.along(direction).0;
            if from.is_none() {
                match is_free(&name.in_repository(repository), &there, repository.root()) {
                    true => continue,
                    false => return Ok(false),
                }
            }
            match look(&name.in_repository(repository), io::sink()) {
                Ok(now) if now == *from => {}
                Ok(_) | Err(GitError::NotAFile(_)) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(self.moved_match(direction, repository)?
            && self.branches_match(direction, repository)?)
    }

    /// Goes from one of the states to the other.
    pub fn apply(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
        copies: &Copies,
    ) -> Result<(), GitError> {
        self.check_objects(direction, runner.repository(), copies)?;
        let root = runner.repository().root();
        // First the ones that leave: one of them may be where a folder has to be.
        for (name, _, _) in self.moved(direction).filter(|(_, _, stays)| !stays) {
            copies.put(None, &name.in_repository(runner.repository()), root)?;
        }
        let files =
            || self.files.iter().map(|(name, pair)| (name, pair.along(direction).1.as_ref()));
        let (stay, leave): (Vec<_>, Vec<_>) = files().partition(|(_, copy)| copy.is_some());
        for (name, copy) in leave.into_iter().chain(stay) {
            copies.put(copy, &name.in_repository(runner.repository()), root)?;
        }
        self.apply_references(direction, runner)?;
        if let Some((from, to)) = self.stashes.as_ref().map(|pair| pair.along(direction)) {
            // The oldest ones, at the end, are the same.
            let same = from.iter().rev().zip(to.iter().rev()).take_while(|(a, b)| a == b).count();
            for _ in same..from.len() {
                runner.run(["stash", "drop", "-q", "stash@{0}"])?;
            }
            for stash in to[..to.len() - same].iter().rev() {
                runner.run(["stash", "store", "-q", "-m", &stash.message, &stash.hash])?;
            }
        }
        self.apply_index(direction, runner)?;
        let come = self.moved(direction).filter(|(_, _, comes)| *comes);
        let come: Vec<u8> = come.flat_map(|(name, _, _)| [name.bytes(), b"\0"].concat()).collect();
        if !come.is_empty() {
            let arguments = ["checkout-index", "--force", "--index", "-z", "--stdin"];
            runner.run_with(arguments, &come)?;
        }
        for (name, pair) in &self.branches {
            let (from, to) = pair.along(direction);
            if from.is_some() {
                runner.run(["config", "--local", "--unset-all", name])?;
            }
            for value in to.iter().flatten() {
                let (value, lacks_secret) = value.known();
                runner.run(["config", "--local", "--add", name, &value])?;
                if lacks_secret {
                    runner.tell(SECRET_LOST.to_owned());
                }
            }
        }
        self.forget_servers(direction, runner)?;
        Ok(())
    }

    /// What was fetched after the server came would stay without it.
    fn forget_servers(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        let left = self.branches.iter().filter(|(_, pair)| pair.along(direction).1.is_none());
        let names = left.filter_map(|(name, _)| {
            name.strip_prefix("remote.").and_then(|it| it.strip_suffix(".url"))
        });
        for name in names {
            let format = "--format=delete %(refname)";
            let all = format!("{SERVERS}{name}/");
            let lines = runner.repository().run(["for-each-ref", format, &all])?;
            if !lines.is_empty() {
                runner.run_with(["update-ref", "--no-deref", "--stdin"], &lines)?;
            }
        }
        Ok(())
    }

    /// Only what is ready for the next commit.
    pub fn apply_index(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        if self.index.is_empty() {
            return Ok(());
        }
        let mut input = Vec::new();
        for (name, pair) in &self.index {
            let (from, to) = pair.along(direction);
            // Without this, the other sides of a conflict would stay.
            if from.is_some() {
                let none = "0".repeat(40);
                input.extend([format!("0 {none}\t").as_bytes(), name.bytes(), b"\0"].concat());
            }
            for entry in to.iter().flatten() {
                input.extend([entry.as_bytes(), b"\t", name.bytes(), b"\0"].concat());
            }
        }
        runner.run_with(["update-index", "-z", "--index-info"], &input).map(|_| ())
    }

    fn apply_references(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        let is_name = |it: Option<&String>| it.is_some_and(|it| it.starts_with("refs/"));
        let (pointers, commits): (Vec<_>, Vec<_>) = self
            .references
            .iter()
            .map(|(name, pair)| (name, pair.along(direction)))
            .partition(|(_, (from, to))| is_name(from.as_ref()) || is_name(to.as_ref()));
        for (name, _) in pointers.iter().filter(|(_, (from, _))| from.is_some()) {
            // Without looking at where it points to, that may have left already.
            runner.run(["update-ref", "-m", REASON, "--no-deref", "-d", name])?;
        }
        let (mut leave, mut others) = (String::new(), String::new());
        for (name, pair) in commits {
            match pair {
                (Some(from), Some(to)) => others += &format!("update {name} {to} {from}\n"),
                (None, Some(to)) => others += &format!("create {name} {to}\n"),
                (Some(from), None) => leave += &format!("delete {name} {from}\n"),
                (None, None) => {}
            }
        }
        // `a` has to leave before `a/b` comes, and Git does not see to it in a single go.
        let is_folder = self.references.iter().any(|(name, _)| {
            let folder = format!("{name}/");
            self.references.iter().any(|(other, _)| other.starts_with(&folder))
        });
        let steps = match is_folder {
            true => vec![leave, others],
            false => vec![leave + &others],
        };
        for lines in steps.iter().filter(|lines| !lines.is_empty()) {
            runner.run_with(["update-ref", "-m", REASON, "--stdin"], lines.as_bytes())?;
        }
        for (name, to) in pointers.iter().filter_map(|(name, (_, to))| Some((name, to.as_ref()?))) {
            let is_pointer = is_name(Some(to));
            let command = if is_pointer { "symbolic-ref" } else { "update-ref" };
            runner.run([command, "-m", REASON, name, to])?;
        }
        match self.head.as_ref().map(|pair| pair.along(direction).1) {
            Some(to) if to.starts_with("refs/") => {
                runner.run(["symbolic-ref", "-m", REASON, "HEAD", to])?;
            }
            Some(to) => {
                runner.run(["update-ref", "-m", REASON, "--no-deref", "HEAD", to])?;
            }
            None => {}
        }
        Ok(())
    }

    /// Before touching anything: Git throws away, some weeks later, what nothing points to.
    fn check_objects(
        &self,
        direction: Direction,
        repository: &Repository,
        copies: &Copies,
    ) -> Result<(), GitError> {
        let references = self.references.iter().filter_map(|(_, it)| it.along(direction).1.clone());
        let references = references.filter(|it| !it.starts_with("refs/"));
        let index = self.index.iter().filter_map(|(_, it)| it.along(direction).1.as_ref());
        let index = index.flatten().filter(|entry| !entry.starts_with("160000 "));
        let index = index.filter_map(|entry| Some(entry.split(' ').nth(1)?.to_owned()));
        let stashes = self.stashes.iter().flat_map(|it| it.along(direction).1);
        let objects = references.chain(index).chain(stashes.map(|stash| stash.hash.clone()));
        let input: String = objects.map(|hash| hash + "\n").collect();
        if !input.is_empty() {
            let mut command = repository.command();
            command.args(["cat-file", "--batch-check"]);
            let found = repository.finish(command, input.as_bytes())?;
            if String::from_utf8_lossy(&found).lines().any(|line| line.ends_with(" missing")) {
                return Err(GitError::CopyGone);
            }
        }
        let mut files = self.files.iter().filter_map(|(_, pair)| pair.along(direction).1.as_ref());
        if files.any(|copy| !copies.has(copy)) {
            return Err(GitError::CopyGone);
        }
        Ok(())
    }
}
