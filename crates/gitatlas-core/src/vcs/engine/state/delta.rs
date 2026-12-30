//! What changed from one state to the other, and how to go along it.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs, io,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    super::{
        super::git::{GitError, Repository, UNDO},
        copies::{Copies, Copy, look, remove_empty_folders},
        runner::Runner,
        settings::{Setting, are_same, read_settings},
        submodules::Inner,
        worktrees::NewWorktree,
    },
    Direction, Name, Pair, SERVERS, Stash,
};

const SECRET_LOST: &str = "O endereço do remoto voltou sem a senha, que o GitAtlas não guarda. O Git \
                           vai pedir de novo.";

pub(super) type Differences<K, V> = Vec<(K, Pair<Option<V>>)>;

pub(super) fn differences<K: Ord + Clone, V: PartialEq + Clone>(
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
    pub(super) head: Option<Pair<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) references: Differences<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) index: Differences<Name, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) stashes: Option<Pair<Vec<Stash>>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) files: Differences<Name, Copy>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) branches: Differences<String, Vec<Setting>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) bisect: Differences<String, String>,
    /// The folder that came along with a new branch, and the branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) worktree: Option<(Name, String)>,
    /// The submodule that came or left with its folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) inner: Option<(Name, Inner)>,
    /// The files of the work tree went along with the index, except these and the ones in `files`.
    /// Git has what was in them, so they need no copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) still: Option<BTreeSet<Name>>,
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
        let files =
            || self.files.iter().map(|(name, pair)| (name, pair.along(direction).1.as_ref()));
        let (stay, leave): (Vec<_>, Vec<_>) = files().partition(|(_, copy)| copy.is_some());
        for (name, copy) in leave {
            copies.put(copy, &name.in_repository(runner.repository()), root)?;
        }
        self.apply_inner_folders(direction, runner.repository())?;
        for (name, copy) in stay {
            copies.put(copy, &name.in_repository(runner.repository()), root)?;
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
        for (name, pair) in &self.bisect {
            let text = pair.along(direction).1.as_deref();
            let verb = if text.is_some() { "gravar" } else { "excluir" };
            runner.note(&format!("{verb} .git/{name}"), text.unwrap_or_default().as_bytes());
            runner.repository().put_bisect_file(name, text)?;
        }
        self.bring_inner(direction, runner)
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
            runner.run(["update-ref", "-m", UNDO, "--no-deref", "-d", name])?;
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
            runner.run_with(["update-ref", "-m", UNDO, "--stdin"], lines.as_bytes())?;
        }
        for (name, to) in pointers.iter().filter_map(|(name, (_, to))| Some((name, to.as_ref()?))) {
            let is_pointer = is_name(Some(to));
            let command = if is_pointer { "symbolic-ref" } else { "update-ref" };
            runner.run([command, "-m", UNDO, name, to])?;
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
