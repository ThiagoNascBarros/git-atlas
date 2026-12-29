//! The folders where the same repository is open, each with a branch of its own.

use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use super::{Change, GitError, Repository};

/// A folder of the repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// `None` outside a branch.
    pub branch: Option<String>,
    /// The commit; `None` before the first one.
    pub head: Option<String>,
    /// The one that is being read.
    pub is_here: bool,
    /// The one that has the repository inside: it only leaves with everything.
    pub is_main: bool,
    /// The folder is not there any more, or its disk is not.
    pub is_missing: bool,
    /// Why nobody may remove it, when someone asked for that. The reason may be empty.
    pub lock: Option<String>,
    /// How many files changed there, when someone asked to count them.
    pub changed: usize,
}

/// What nobody would find any more without a worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaving {
    /// The files with changes, each one once.
    pub files: Vec<Change>,
    /// Commits made there that no branch or tag has.
    pub lonely: usize,
    /// What Git ignores there, for who has to be told: with a folder in place of all that is in it.
    pub ignored: Vec<PathBuf>,
}

impl Worktree {
    /// The name of its folder.
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
    }

    /// From what `git worktree list --porcelain` says of it. `None` when it has no files.
    fn parse(text: &str) -> Option<Self> {
        let field = |name: &str| {
            text.lines().find_map(|line| match line.strip_prefix(name)? {
                "" => Some(""),
                value => value.strip_prefix(' '),
            })
        };
        let path = PathBuf::from(field("worktree")?);
        if field("bare").is_some() {
            return None;
        }
        Some(Self {
            is_missing: !path.exists(),
            path,
            branch: field("branch")
                .map(|name| name.strip_prefix("refs/heads/").unwrap_or(name).to_owned()),
            head: field("HEAD").filter(|it| it.contains(|it| it != '0')).map(str::to_owned),
            lock: field("locked").map(str::to_owned),
            ..Self::default()
        })
    }
}

impl Repository {
    /// The main one comes first, even when it is not this one.
    pub fn worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        let output = self.run(["worktree", "list", "--porcelain"])?;
        let output = String::from_utf8_lossy(&output);
        let all = output.split("\n\n").enumerate();
        let all = all
            .filter_map(|(at, text)| Some(Worktree { is_main: at == 0, ..Worktree::parse(text)? }));
        let mut all: Vec<_> = all.collect();
        let is_here = |path: &Path| {
            path == self.root() || path.canonicalize().is_ok_and(|path| path == self.root())
        };
        if let Some(here) = all.iter_mut().find(|it| is_here(&it.path)) {
            here.is_here = true;
        } else if let Some(main) = all.first_mut().filter(|it| it.is_main) {
            // In a submodule, Git tells where the repository is, and not its files.
            (main.path, main.is_here, main.is_missing) = (self.root().to_owned(), true, false);
        }
        Ok(all)
    }

    /// The other folder that has this branch checked out.
    pub(crate) fn branch_elsewhere(&self, branch: &str) -> Result<Option<PathBuf>, GitError> {
        let mut others = self.worktrees()?.into_iter().filter(|it| !it.is_here);
        let other = others.find(|it| it.branch.as_deref() == Some(branch));
        Ok(other.map(|it| it.path))
    }

    /// The same, with how many files changed in each of the others. That may take a while.
    pub fn worktrees_with_changes(&self) -> Result<Vec<Worktree>, GitError> {
        let mut all = self.worktrees()?;
        for other in all.iter_mut().filter(|it| !it.is_here && !it.is_missing) {
            // One that cannot be read, such as in a disk that just left, is still in the list.
            other.changed = self.at(&other.path).status().map_or(0, |it| it.changed_files());
        }
        Ok(all)
    }

    /// What Git ignores here and would not bring back, with only the folder when all of it is.
    pub(crate) fn ignored(&self) -> Result<Vec<PathBuf>, GitError> {
        let list = ["ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"];
        let output = self.run(list)?;
        let paths = output.split(|byte| *byte == 0).filter(|path| !path.is_empty());
        Ok(paths.map(|path| PathBuf::from(OsStr::from_bytes(path))).collect())
    }

    /// What goes away with one of its folders.
    pub fn leaving(&self, worktree: &Worktree) -> Result<Leaving, GitError> {
        match worktree.is_missing {
            false => self.at(&worktree.path).leaving_here(None),
            true => {
                let head = worktree.head.as_deref().filter(|_| worktree.branch.is_none());
                Ok(Leaving { lonely: self.lonely(head, None)?, ..Leaving::default() })
            }
        }
    }

    /// What goes away with this folder. `known` is a commit that is somewhere else too.
    pub(super) fn leaving_here(&self, known: Option<&str>) -> Result<Leaving, GitError> {
        let status = self.status()?;
        let head = if status.branch.is_none() { self.head()? } else { None };
        let lonely = self.lonely(head.as_deref(), known)?;
        let mut files = [status.conflicts, status.staged, status.changes].concat();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.dedup_by(|a, b| a.path == b.path);
        Ok(Leaving { files, lonely, ignored: Vec::new() })
    }

    /// How many commits only this one has.
    fn lonely(&self, head: Option<&str>, known: Option<&str>) -> Result<usize, GitError> {
        let Some(head) = head else { return Ok(0) };
        let others = ["--not", "--branches", "--remotes", "--tags"].into_iter().chain(known);
        let count = self.run(["rev-list", "--count", head].into_iter().chain(others))?;
        let count = String::from_utf8_lossy(&count).trim().to_owned();
        count.parse().map_err(|_| GitError::Unexpected(count))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};
    use crate::vcs::git::ChangeKind;

    /// With two branches, and a place for other folders.
    fn sandbox() -> (Sandbox, tempfile::TempDir, PathBuf) {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["branch", "fix/abas"]);
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().canonicalize().unwrap();
        (sandbox, place, folder)
    }

    #[test]
    fn a_repository_is_always_in_one_folder() {
        let (sandbox, ..) = sandbox();
        let head = sandbox.git(&["rev-parse", "HEAD"]).trim().to_owned();
        let only = Worktree {
            path: sandbox.repository.root().to_owned(),
            branch: Some("main".into()),
            head: Some(head),
            is_here: true,
            is_main: true,
            ..Worktree::default()
        };
        assert_eq!(sandbox.repository.worktrees().unwrap(), [only]);
        let empty = Sandbox::new().repository.worktrees();
        assert_eq!(empty.unwrap()[0].head, None);
    }

    #[test]
    fn lists_the_others_and_how_they_are() {
        let (sandbox, _place, folder) = sandbox();
        let at = |name: &str| folder.join(name);
        let add =
            |arguments: &[&str]| sandbox.git(&[&["worktree", "add", "-q"], arguments].concat());
        add(&[at("com espaço").to_str().unwrap(), "fix/abas"]);
        add(&["--detach", at("solta").to_str().unwrap()]);
        add(&["-b", "sumida", at("sumida").to_str().unwrap()]);
        sandbox.git(&[
            "worktree",
            "lock",
            "--reason",
            "disco externo",
            at("solta").to_str().unwrap(),
        ]);
        fs::remove_dir_all(at("sumida")).unwrap();
        let all = sandbox.repository.worktrees().unwrap();
        let told = |it: &Worktree| {
            (it.name(), it.branch.clone(), it.is_here, it.is_main, it.is_missing, it.lock.clone())
        };
        let mut found: Vec<_> = all.iter().skip(1).map(told).collect();
        found.sort();
        let branch = |name: &str| Some(name.to_owned());
        assert_eq!(
            found,
            [
                ("com espaço".into(), branch("fix/abas"), false, false, false, None),
                ("solta".into(), None, false, false, false, Some("disco externo".into())),
                ("sumida".into(), branch("sumida"), false, false, true, None),
            ]
        );
        assert!(all[0].is_here && all[0].is_main);
        // From the other side, the first one is still the main one.
        let there = Repository::find(sandbox.repository.git(), &at("com espaço")).unwrap().unwrap();
        let all = there.worktrees().unwrap();
        assert!(all[0].is_main && !all[0].is_here);
        let here: Vec<_> = all.iter().filter(|it| it.is_here).map(Worktree::name).collect();
        assert_eq!(here, ["com espaço"]);
        let main = there.branch_elsewhere("main").unwrap();
        assert_eq!(main.as_deref(), Some(sandbox.repository.root()));
        assert_eq!(there.branch_elsewhere("fix/abas").unwrap(), None);
    }

    #[test]
    fn a_bare_repository_is_not_a_folder_to_open() {
        let (sandbox, _place, folder) = sandbox();
        let bare = folder.join("loja.git");
        let clone = ["clone", "-q", "--bare", ".", bare.to_str().unwrap()];
        sandbox.git(&clone);
        let there = folder.join("loja");
        let git_dir = format!("--git-dir={}", bare.display());
        sandbox.git(&[&git_dir, "worktree", "add", "-q", there.to_str().unwrap(), "main"]);
        let there = Repository::find(sandbox.repository.git(), &there).unwrap().unwrap();
        let all = there.worktrees().unwrap();
        assert_eq!(all.len(), 1);
        assert!(all[0].is_here && !all[0].is_main);
    }

    #[test]
    fn tells_what_would_be_lost() {
        let (sandbox, _place, folder) = sandbox();
        let there = folder.join("abas");
        sandbox.git(&["worktree", "add", "-q", there.to_str().unwrap(), "fix/abas"]);
        let find = || sandbox.repository.worktrees().unwrap().pop().unwrap();
        assert_eq!(sandbox.repository.leaving(&find()).unwrap(), Leaving::default());
        let count = || sandbox.repository.worktrees_with_changes().unwrap().pop().unwrap().changed;
        assert_eq!(count(), 0);
        // One of them is staged and then changed again.
        fs::write(there.join("a.txt"), "dois\n").unwrap();
        let git = |arguments: &[&str]| {
            sandbox.git(&[&["-C", there.to_str().unwrap()], arguments].concat());
        };
        git(&["add", "a.txt"]);
        fs::write(there.join("a.txt"), "três\n").unwrap();
        fs::write(there.join("novo.txt"), "novo\n").unwrap();
        let lost = sandbox.repository.leaving(&find()).unwrap();
        let files: Vec<_> =
            lost.files.iter().map(|it| (it.path.to_str().unwrap(), it.kind)).collect();
        assert_eq!(files, [("a.txt", ChangeKind::Modified), ("novo.txt", ChangeKind::Untracked)]);
        assert_eq!(lost.lonely, 0);
        assert_eq!(count(), 2);
        // A commit outside a branch would have no name.
        git(&["checkout", "-q", "--detach"]);
        git(&["commit", "-q", "-a", "-m", "Solto"]);
        let lost = sandbox.repository.leaving(&find()).unwrap();
        assert_eq!((lost.files.len(), lost.lonely), (1, 1));
        // Without the folder, only the commits are left to lose.
        fs::remove_dir_all(&there).unwrap();
        let lost = sandbox.repository.leaving(&find()).unwrap();
        assert_eq!((lost.files.len(), lost.lonely), (0, 1));
    }
}
