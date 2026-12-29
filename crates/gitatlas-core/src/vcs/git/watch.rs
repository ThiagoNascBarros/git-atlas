//! Tells when something changes in a repository, wherever it came from.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    io::Write as _,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
};

use notify::{
    Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _,
    event::{CreateKind, ModifyKind, RenameMode},
};

use super::{GitError, Repository, check, spawn_error};

/// Linux gives each user a limited number of folders to watch, shared by every program.
const MOST_FOLDERS: usize = 10_000;

/// What may be different. It is a hint: the way to know is to read it again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changed {
    /// A file, or what is staged.
    pub files: bool,
    /// A branch, a tag or what is checked out.
    pub references: bool,
    /// Folders that nobody is watching yet.
    pub new_folders: Vec<PathBuf>,
}

impl Changed {
    pub fn everything() -> Self {
        Self { files: true, references: true, new_folders: Vec::new() }
    }

    pub fn join(&mut self, other: Self) {
        self.files |= other.files;
        self.references |= other.references;
        self.new_folders.extend(other.new_folders);
    }

    fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

/// Stops when dropped.
pub struct Watcher {
    repository: Repository,
    watcher: Mutex<Watched>,
}

struct Watched {
    system: RecommendedWatcher,
    folders: HashSet<PathBuf>,
}

impl Watched {
    fn add(&mut self, folder: PathBuf) -> notify::Result<()> {
        if self.folders.len() < MOST_FOLDERS && !self.folders.contains(&folder) {
            match self.system.watch(&folder, RecursiveMode::NonRecursive) {
                // It may have just left.
                Err(error) if matches!(error.kind, notify::ErrorKind::PathNotFound) => {}
                Err(error) => return Err(error),
                Ok(()) => {
                    self.folders.insert(folder);
                }
            }
        }
        Ok(())
    }
}

impl Watcher {
    /// Blocks while it looks for the folders. `tell` runs in another thread.
    pub fn new(
        repository: Repository,
        tell: impl Fn(Changed) + Send + 'static,
    ) -> Result<Self, GitError> {
        let folders = repository.run(["rev-parse", "--absolute-git-dir", "--git-common-dir"])?;
        let mut folders = folders.split(|byte| *byte == b'\n').map(|line| {
            // The second one may be relative.
            repository.root().join(Path::new(OsStr::from_bytes(line)))
        });
        let own = folders.next().unwrap_or_default();
        let common = folders.next().unwrap_or_default();
        let common = fs::canonicalize(&common).unwrap_or(common);
        let git = [own.clone(), common.clone()];
        let handler = move |event: notify::Result<Event>| {
            let changed = match event {
                Ok(event) => tell_apart(&event, &git),
                // Such as too many events at once: some were lost.
                Err(_) => Changed::everything(),
            };
            if !changed.is_nothing() {
                tell(changed);
            }
        };
        let system = notify::recommended_watcher(handler).map_err(watch_error)?;
        let mut watched = Watched { system, folders: HashSet::new() };
        watched.add(own).map_err(watch_error)?;
        watched.add(common.clone()).map_err(watch_error)?;
        // Where the branches are, and what each of the other folders has checked out.
        for folder in ["refs", "worktrees"].map(|it| common.join(it)) {
            for folder in folders_in(&folder) {
                watched.add(folder).map_err(watch_error)?;
            }
        }
        for folder in repository.folders()? {
            watched.add(folder).map_err(watch_error)?;
        }
        Ok(Self { repository, watcher: Mutex::new(watched) })
    }

    /// Watches folders that were just made, and what is in them. Blocks.
    pub fn add(&self, folders: Vec<PathBuf>) -> Result<(), GitError> {
        let folders = self.repository.not_ignored(folders)?;
        let mut watched = self.watcher.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for folder in folders.iter().flat_map(|folder| folders_in(folder)) {
            // If the same path was here before, the system forgot it when it left.
            watched.folders.remove(&folder);
            watched.add(folder).map_err(watch_error)?;
        }
        Ok(())
    }
}

fn watch_error(error: notify::Error) -> GitError {
    GitError::Unexpected(error.to_string())
}

fn tell_apart(event: &Event, git: &[PathBuf; 2]) -> Changed {
    let mut changed = Changed::default();
    if matches!(event.kind, EventKind::Access(_)) {
        return changed;
    }
    let may_be_new = matches!(
        event.kind,
        EventKind::Create(CreateKind::Folder | CreateKind::Any)
            | EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Both))
    );
    for path in &event.paths {
        let inside = git.iter().filter_map(|folder| path.strip_prefix(folder).ok());
        // The closest one, because the folder of a worktree is inside the common one.
        let Some(inside) = inside.min_by_key(|path| path.components().count()) else {
            changed.files = true;
            if may_be_new && path.is_dir() {
                changed.new_folders.push(path.clone());
            }
            continue;
        };
        // Git writes on the side and then puts it in place.
        if inside.extension().is_some_and(|extension| extension == "lock") {
            continue;
        }
        let first = inside.iter().next().unwrap_or_default();
        match first.to_string_lossy().as_ref() {
            "HEAD" | "refs" | "packed-refs" | "config" | "worktrees" => {
                changed.references = true;
            }
            // What a merge and the like leave while they do not end.
            "index" | "MERGE_HEAD" | "CHERRY_PICK_HEAD" | "REVERT_HEAD" | "rebase-merge"
            | "rebase-apply" | "BISECT_LOG" => changed.files = true,
            _ => continue,
        }
        if (first == "refs" || first == "worktrees") && may_be_new && path.is_dir() {
            changed.new_folders.push(path.clone());
        }
    }
    changed
}

/// A folder and all that are in it.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![folder.to_path_buf()];
    let mut at = 0;
    while let Some(folder) = found.get(at).cloned()
        && found.len() < MOST_FOLDERS
    {
        at += 1;
        let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
        let folders = entries.filter(|it| it.file_type().is_ok_and(|kind| kind.is_dir()));
        found.extend(folders.map(|it| it.path()).filter(|it| !it.ends_with(".git")));
    }
    found
}

impl Repository {
    /// The folders with files that are not ignored, from the top to the bottom.
    fn folders(&self) -> Result<Vec<PathBuf>, GitError> {
        let arguments = ["ls-files", "-z", "--cached", "--others", "--exclude-standard"];
        let files = self.run(arguments)?;
        let mut folders = HashSet::from([PathBuf::new()]);
        for file in files.split(|byte| *byte == 0).filter(|file| !file.is_empty()) {
            let folder = Path::new(OsStr::from_bytes(file)).parent();
            for folder in folder.into_iter().flat_map(Path::ancestors) {
                if !folders.insert(folder.to_path_buf()) {
                    break;
                }
            }
        }
        let mut folders: Vec<_> = folders.into_iter().collect();
        folders.sort_by_key(|folder| folder.components().count());
        Ok(folders.into_iter().map(|folder| self.root().join(folder)).collect())
    }

    fn not_ignored(&self, paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, GitError> {
        let mut child = self
            .command()
            // This command refuses the option. The paths are absolute, so none is a pattern.
            .env("GIT_LITERAL_PATHSPECS", "0")
            .args(["check-ignore", "-z", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(spawn_error)?;
        // Few and short: they fit in the pipe, and nobody waits for anybody.
        let input = paths.iter().take(500).flat_map(|path| {
            path.as_os_str().as_bytes().iter().copied().chain([0]).collect::<Vec<_>>()
        });
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&input.collect::<Vec<_>>())?;
        }
        let output = child.wait_with_output().map_err(spawn_error)?;
        let ignored = match output.status.code() {
            // None of them is.
            Some(1) => Vec::new(),
            _ => check(Ok(output))?,
        };
        let ignored: HashSet<&[u8]> = ignored.split(|byte| *byte == 0).collect();
        let is_ignored = |path: &PathBuf| ignored.contains(path.as_os_str().as_bytes());
        Ok(paths.into_iter().filter(|path| !is_ignored(path)).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc::{Receiver, channel},
        time::Duration,
    };

    use super::super::testing::Sandbox;
    use super::*;

    fn watch(sandbox: &Sandbox) -> (Watcher, Receiver<Changed>) {
        let (sender, receiver) = channel();
        let tell = move |changed| {
            sender.send(changed).ok();
        };
        (Watcher::new(sandbox.repository.clone(), tell).unwrap(), receiver)
    }

    /// Everything told until nothing else comes for a while.
    fn told(receiver: &Receiver<Changed>) -> Changed {
        let mut all = Changed::default();
        while let Ok(changed) = receiver.recv_timeout(Duration::from_millis(300)) {
            all.join(changed);
        }
        all
    }

    fn sandbox() -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit(".gitignore", "alvo/\n", "Ignora");
        sandbox.commit("src/a.txt", "um\n", "Um");
        sandbox.write("alvo/x.txt", "um\n");
        sandbox
    }

    #[test]
    fn tells_files_from_references() {
        let sandbox = sandbox();
        let (_watcher, receiver) = watch(&sandbox);
        sandbox.write("src/a.txt", "dois\n");
        let changed = told(&receiver);
        assert_eq!((changed.files, changed.references), (true, false));
        sandbox.git(&["branch", "outra"]);
        let changed = told(&receiver);
        assert_eq!((changed.files, changed.references), (false, true));
        sandbox.git(&["commit", "-qam", "Dois"]);
        let changed = told(&receiver);
        assert_eq!((changed.files, changed.references), (true, true));
    }

    #[test]
    fn what_is_ignored_and_reading_say_nothing() {
        let sandbox = sandbox();
        let (_watcher, receiver) = watch(&sandbox);
        sandbox.write("alvo/x.txt", "dois\n");
        sandbox.write("alvo/novo/y.txt", "dois\n");
        sandbox.repository.status().unwrap();
        sandbox.repository.references().unwrap();
        assert_eq!(told(&receiver), Changed::default());
    }

    #[test]
    fn a_new_folder_can_be_watched_too() {
        let sandbox = sandbox();
        let (watcher, receiver) = watch(&sandbox);
        sandbox.write("nova/b.txt", "um\n");
        sandbox.git(&["branch", "pasta/ramo"]);
        let changed = told(&receiver);
        assert_eq!(changed.new_folders.len(), 2, "{changed:?}");
        watcher.add(changed.new_folders).unwrap();
        told(&receiver);
        sandbox.write("nova/b.txt", "dois\n");
        assert!(told(&receiver).files);
        sandbox.git(&["branch", "pasta/outro"]);
        assert!(told(&receiver).references);
    }

    #[test]
    fn other_folders_of_the_repository_are_news() {
        let sandbox = sandbox();
        let place = tempfile::tempdir().unwrap();
        let there = place.path().join("outra");
        let (watcher, receiver) = watch(&sandbox);
        sandbox.git(&["worktree", "add", "-q", "--detach", there.to_str().unwrap()]);
        let changed = told(&receiver);
        assert!(changed.references, "{changed:?}");
        watcher.add(changed.new_folders).unwrap();
        told(&receiver);
        // What is staged there says that something changed.
        fs::write(there.join("src/a.txt"), "dois\n").unwrap();
        sandbox.git(&["-C", there.to_str().unwrap(), "add", "."]);
        assert!(told(&receiver).references);
        sandbox.git(&["worktree", "remove", "--force", there.to_str().unwrap()]);
        assert!(told(&receiver).references);
    }
}
