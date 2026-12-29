//! How a repository is at some moment, and the difference between two moments.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs, io,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    thread,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{
    super::git::{GitError, OperationKind, Repository, UNDO},
    copies::{Copies, Copy, look, remove_empty_folders},
    runner::Runner,
    submodules::Inner,
    worktrees::NewWorktree,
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

const TAGS: &str = "refs/tags/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The full name of the branch, or a commit.
    head: String,
    references: BTreeMap<String, String>,
    /// Each path with `mode hash stage`. In a conflict, there are up to three.
    index: BTreeMap<Name, Vec<String>>,
    /// The newest comes first.
    stashes: Vec<Stash>,
    /// What the configuration says of each branch, such as the one of the server that it follows.
    branches: BTreeMap<String, Vec<String>>,
    pub operation: Option<OperationKind>,
    files: BTreeMap<Name, Option<Copy>>,
    /// The files of Git about a search for the commit with an error.
    bisect: BTreeMap<String, String>,
}

impl State {
    /// Keeps a copy of each of the `files`.
    pub fn read(
        repository: &Repository,
        files: &[PathBuf],
        copies: &Copies,
    ) -> Result<Self, GitError> {
        // Most of the time goes to starting each process, so they start together.
        let mut state = thread::scope(|scope| {
            let references = scope.spawn(|| read_references(repository));
            let index = scope.spawn(|| read_index(repository));
            let stashes = scope.spawn(|| read_stashes(repository));
            let branches = scope.spawn(|| read_branches(repository));
            let operation = scope.spawn(|| repository.operation());
            let bisect = scope.spawn(|| repository.bisect_files());
            Ok::<_, GitError>(Self {
                head: read_head(repository)?,
                references: finished(references.join())?,
                index: finished(index.join())?,
                stashes: finished(stashes.join())?,
                branches: finished(branches.join())?,
                operation: finished(operation.join())?.map(|operation| operation.kind),
                files: BTreeMap::new(),
                bisect: finished(bisect.join())?,
            })
        })?;
        for file in files {
            let name = Name::new(file.as_os_str().as_bytes());
            let copy = copies.keep(&name.in_repository(repository))?;
            state.files.insert(name, copy);
        }
        Ok(state)
    }

    /// The same for two states that are the same, without the files. What the configuration says of a
    /// branch is not here, and neither are the tags, that come along with any fetch: they only matter
    /// to who changes them, and the delta tells.
    pub fn digest(&self) -> String {
        let is_branch = |(name, _): &(&String, &String)| !name.starts_with(TAGS);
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

    /// The tags that the delta changed are as it left them.
    pub fn has_tags_of(&self, delta: &Delta, direction: Direction) -> bool {
        let mut tags = delta.references.iter().filter(|(name, _)| name.starts_with(TAGS));
        tags.all(|(name, pair)| self.references.get(name) == pair.along(direction).0.as_ref())
    }

    /// With `moves`, what changed in the index also changed in the work tree.
    pub fn delta(&self, after: &Self, moves: bool) -> Delta {
        let files = differences(&self.files, &after.files);
        let copied = || {
            let changed: BTreeSet<_> = files.iter().map(|(name, _)| name).collect();
            self.files.keys().filter(|name| !changed.contains(name)).cloned().collect()
        };
        Delta {
            still: moves.then(copied),
            branches: differences(&self.branches, &after.branches),
            head: Pair::new(&self.head, &after.head),
            references: differences(&self.references, &after.references),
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
    let format = "--format=%(refname) %(objectname)";
    let output = text(&repository.run([
        "for-each-ref",
        format,
        "refs/heads",
        "refs/tags",
        "refs/bisect",
    ])?);
    let pairs = output.lines().filter_map(|line| line.split_once(' '));
    Ok(pairs.map(|(name, hash)| (name.to_owned(), hash.to_owned())).collect())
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

fn read_branches(repository: &Repository) -> Result<BTreeMap<String, Vec<String>>, GitError> {
    let output = match repository.run(["config", "--local", "-z", "--get-regexp", r"^branch\."]) {
        // Quiet: there is nothing about any branch.
        Err(GitError::Failed(text)) if text.is_empty() => return Ok(BTreeMap::new()),
        output => text(&output?),
    };
    let mut branches = BTreeMap::<_, Vec<_>>::new();
    for (name, value) in output.split('\0').filter_map(|entry| entry.split_once('\n')) {
        branches.entry(name.to_owned()).or_default().push(value.to_owned());
    }
    Ok(branches)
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
    branches: Differences<String, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bisect: Differences<String, String>,
    /// The folder that came along with a new branch, and the branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    worktree: Option<(Name, String)>,
    /// The submodule that came or left with its folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    inner: Option<(Name, Inner)>,
    /// The files of the work tree went along with the index, except these and the ones in `files`.
    /// Git has what was in them, so they need no copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    still: Option<BTreeSet<Name>>,
}

/// A repository inside this one: its files are its own.
fn is_inner(entry: &Option<Vec<String>>) -> bool {
    entry.iter().flatten().any(|entry| entry.starts_with("160000 "))
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        Self { still: None, ..self.clone() } == Self::default()
    }

    pub fn add_worktree(&mut self, new: Option<NewWorktree>) {
        self.worktree = new.map(|new| (Name::new(new.folder.as_os_str().as_bytes()), new.branch));
    }

    pub fn add_inner(&mut self, inner: Option<(PathBuf, Inner)>) {
        self.inner = inner.map(|(path, it)| (Name::new(path.as_os_str().as_bytes()), it));
    }

    /// Where the submodule is, how it was there, and whether it leaves.
    pub fn inner(&self, direction: Direction) -> Option<(PathBuf, &Inner, bool)> {
        let (name, inner) = self.inner.as_ref()?;
        let (_, pair) = self.index.iter().find(|(it, _)| it == name)?;
        Some((OsStr::from_bytes(name.bytes()).into(), inner, !is_inner(pair.along(direction).1)))
    }

    /// Nothing changed but these files.
    pub fn is_only_of(&self, paths: &[&Path]) -> bool {
        let is_one = |name: &Name| paths.iter().any(|it| it.as_os_str().as_bytes() == name.bytes());
        let files = self.files.iter().map(|(name, _)| name);
        let rest = Self { index: Vec::new(), files: Vec::new(), ..self.clone() };
        rest.is_empty() && self.index.iter().map(|(name, _)| name).chain(files).all(is_one)
    }

    pub fn worktree(&self) -> Option<(PathBuf, &str)> {
        let (folder, branch) = self.worktree.as_ref()?;
        Some((OsStr::from_bytes(folder.bytes()).into(), branch))
    }

    /// The names of the branches that it would move, or go to.
    pub fn branches(&self, direction: Direction) -> impl Iterator<Item = &str> {
        let moved = self.references.iter().map(|(name, _)| name);
        let head = self.head.iter().map(move |pair| pair.along(direction).1);
        moved.chain(head).filter_map(|name| name.strip_prefix("refs/heads/"))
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

    /// Nobody touched the files that will go along with the index.
    fn moved_match(&self, direction: Direction, repository: &Repository) -> Result<bool, GitError> {
        let mut moved = self.moved(direction).peekable();
        if moved.peek().is_none() {
            return Ok(true);
        }
        let changed = repository.run(["diff", "--name-only", "--no-renames", "-z"])?;
        let changed: BTreeSet<_> = changed.split(|byte| *byte == 0).collect();
        Ok(moved.all(|(name, was_there, _)| match was_there {
            true => !changed.contains(name.bytes()),
            false => name.in_repository(repository).symlink_metadata().is_err(),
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
        let now = read_branches(repository)?;
        Ok(self.branches.iter().all(|(name, it)| now.get(name) == it.along(direction).0.as_ref()))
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
        for (name, pair) in &self.files {
            match look(&name.in_repository(repository), io::sink()) {
                Ok(now) if now == *pair.along(direction).0 => {}
                Ok(_) | Err(GitError::NotAFile(_)) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(self.moved_match(direction, repository)?
            && self.branches_match(direction, repository)?)
    }

    /// A folder for each repository inside this one. What is in it is not ours to bring or take.
    fn apply_inner_folders(
        &self,
        direction: Direction,
        repository: &Repository,
    ) -> Result<(), GitError> {
        for (name, pair) in &self.index {
            let (from, to) = pair.along(direction);
            let folder = name.in_repository(repository);
            if is_inner(to) {
                fs::create_dir_all(&folder)?;
            } else if is_inner(from) && fs::remove_dir(&folder).is_ok() {
                remove_empty_folders(&folder, repository.root());
            }
        }
        Ok(())
    }

    /// Goes from one of the states to the other.
    pub fn apply(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
        copies: &Copies,
    ) -> Result<(), GitError> {
        self.check_objects(direction, runner.repository(), copies)?;
        self.leave_worktree(direction, runner)?;
        self.leave_inner(direction, runner)?;
        let root = runner.repository().root();
        // First the ones that leave: one of them may be where a folder has to be.
        for (name, _, _) in self.moved(direction).filter(|(_, _, stays)| !stays) {
            copies.put(None, &name.in_repository(runner.repository()), root)?;
        }
        self.apply_inner_folders(direction, runner.repository())?;
        for (name, pair) in &self.files {
            copies.put(
                pair.along(direction).1.as_ref(),
                &name.in_repository(runner.repository()),
                root,
            )?;
        }
        self.apply_references(direction, runner)?;
        self.bring_worktree(direction, runner)?;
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
        if !self.index.is_empty() {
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
            runner.run_with(["update-index", "-z", "--index-info"], &input)?;
        }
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
                runner.run(["config", "--local", "--add", name, value])?;
            }
        }
        for (name, pair) in &self.bisect {
            let text = pair.along(direction).1.as_deref();
            let verb = if text.is_some() { "gravar" } else { "excluir" };
            runner.note(&format!("{verb} .git/{name}"), text.unwrap_or_default().as_bytes());
            runner.repository().put_bisect_file(name, text)?;
        }
        self.bring_inner(direction, runner)
    }

    fn apply_references(
        &self,
        direction: Direction,
        runner: &mut Runner<'_>,
    ) -> Result<(), GitError> {
        let (mut leave, mut others) = (String::new(), String::new());
        for (name, pair) in &self.references {
            match pair.along(direction) {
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
            runner.run_with(["update-ref", "-m", UNDO, "--stdin"], lines.as_bytes())?;
        }
        match self.head.as_ref().map(|pair| pair.along(direction).1) {
            Some(to) if to.starts_with("refs/") => {
                runner.run(["symbolic-ref", "-m", UNDO, "HEAD", to])?;
            }
            Some(to) => {
                runner.run(["update-ref", "-m", UNDO, "--no-deref", "HEAD", to])?;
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
