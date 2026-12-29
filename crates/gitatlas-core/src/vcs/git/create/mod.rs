//! Repositories that are not on this computer yet: a copy of another one, or a new one.

mod files;

use std::{
    fs,
    path::{Path, PathBuf},
};

pub use self::files::{Ignore, License};
use super::{Git, GitError, Network, check, check_address};

/// How much of the history comes when not all of it is wanted.
const RECENT: &str = "--depth=50";

/// A repository to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRepository {
    /// Must not exist or must be empty.
    pub folder: PathBuf,
    pub ignore: Option<Ignore>,
    pub license: Option<License>,
    /// The first one.
    pub branch: String,
}

impl Git {
    /// Copies a repository to `folder`, which must not exist or must be empty. With `is_recent`,
    /// only the last commits come. What did not finish is deleted, but it stays when only the files
    /// were not written: that is [`GitError::FilesMissing`].
    pub fn clone_repository(
        &self,
        network: &Network,
        address: &str,
        folder: &Path,
        is_recent: bool,
    ) -> Result<(), GitError> {
        check_address(address)?;
        let made = Made::check(folder)?;
        let mut git = self.command(made.parent);
        git.args(["clone", "--progress"]);
        if is_recent {
            // The other branches too, or else they would never come.
            git.args([RECENT, "--no-single-branch"]);
        }
        git.arg("--").arg(address.trim()).arg(folder);
        match network.run(&git) {
            Err(error @ GitError::FilesMissing(_)) => {
                // Git leaves everything as if it was to be deleted. What matters is told below.
                self.command(folder).args(["reset", "-q"]).output().ok();
                Err(error)
            }
            result => made.keep_if(result),
        }
    }

    /// Makes a repository with its first files, ready for the first commit.
    pub fn create_repository(&self, new: &NewRepository) -> Result<(), GitError> {
        let made = Made::check(&new.folder)?;
        made.keep_if(self.create(made.parent, new))
    }

    fn create(&self, parent: &Path, new: &NewRepository) -> Result<(), GitError> {
        let mut valid = self.command(parent);
        valid.args(["check-ref-format", "--branch", &new.branch]);
        if check(valid.output()).is_err() {
            return Err(GitError::BadBranchName(new.branch.clone()));
        }
        // By hand: `--initial-branch` is newer than the oldest Git that works here.
        check(self.command(&new.folder).args(["init", "-q"]).output())?;
        let head = format!("refs/heads/{}", new.branch);
        check(self.command(&new.folder).args(["symbolic-ref", "HEAD", &head]).output())?;
        let mut names = Vec::new();
        if let Some(ignore) = new.ignore {
            fs::write(new.folder.join(".gitignore"), ignore.text())?;
            names.push(".gitignore");
        }
        if let Some(license) = new.license {
            let owner = self.setting(&new.folder, "user.name");
            fs::write(new.folder.join("LICENSE"), license.text(owner.as_deref()))?;
            names.push("LICENSE");
        }
        if !names.is_empty() {
            check(self.command(&new.folder).args(["add", "--"]).args(names).output())?;
        }
        Ok(())
    }

    /// The name Git was told to give to the first branch, or `main`.
    pub fn first_branch(&self, home: &Path) -> String {
        self.setting(home, "init.defaultBranch").unwrap_or_else(|| "main".to_owned())
    }

    fn setting(&self, folder: &Path, name: &str) -> Option<String> {
        let value = check(self.command(folder).args(["config", "--get", name]).output()).ok()?;
        let value = String::from_utf8_lossy(&value).trim().to_owned();
        (!value.is_empty()).then_some(value)
    }
}

/// A folder where something is being made.
struct Made<'a> {
    folder: &'a Path,
    parent: &'a Path,
    /// The ones that were not there, starting with the innermost.
    new: Vec<&'a Path>,
}

impl<'a> Made<'a> {
    fn check(folder: &'a Path) -> Result<Self, GitError> {
        let existed = folder.symlink_metadata().is_ok();
        let is_empty = || fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none());
        if existed && !is_empty() {
            return Err(GitError::FolderTaken(folder.to_path_buf()));
        }
        let new = folder.ancestors().take_while(|it| it.symlink_metadata().is_err()).collect();
        let made = Self { folder, parent: folder.parent().unwrap_or(folder), new };
        // Git would do it, but its answer is not for who reads.
        let result = fs::create_dir_all(folder);
        made.keep_if(result.map_err(|error| GitError::folder_not_made(folder, &error)))?;
        Ok(made)
    }

    /// Git also cleans up, except when it does not get the time to.
    fn keep_if<T>(&self, result: Result<T, GitError>) -> Result<T, GitError> {
        if result.is_err() {
            // It was empty: all there is came from here.
            for path in fs::read_dir(self.folder).into_iter().flatten().flatten() {
                let path = path.path();
                match path.is_dir() && !path.is_symlink() {
                    true => fs::remove_dir_all(path).ok(),
                    false => fs::remove_file(path).ok(),
                };
            }
            for folder in &self.new {
                // Not when someone put something there.
                fs::remove_dir(folder).ok();
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::{
        super::{Repository, testing::Sandbox},
        *,
    };

    fn count(folder: &Path) -> String {
        let repository = Repository::find(&Git::default(), folder).unwrap().unwrap();
        let count = repository.run(["rev-list", "--count", "--all"]).unwrap();
        String::from_utf8(count).unwrap().trim().to_owned()
    }

    #[test]
    fn clones_all_or_only_what_is_recent() {
        let sandbox = Sandbox::new();
        for number in 0..60 {
            sandbox.git(&["commit", "-q", "--allow-empty", "-m", &number.to_string()]);
        }
        let server = sandbox.with_server();
        let address = format!("file://{}", server.path().display());
        let (git, quiet, dir) = (Git::default(), Network::silent(), tempfile::tempdir().unwrap());
        let folder = dir.path().join("a/loja");
        git.clone_repository(&quiet, &address, &folder, false).unwrap();
        assert_eq!(count(&folder), "60");
        let recent = dir.path().join("recente");
        fs::create_dir(&recent).unwrap();
        git.clone_repository(&quiet, &address, &recent, true).unwrap();
        assert_eq!(count(&recent), "50");
        let error = git.clone_repository(&quiet, &address, &recent, true).unwrap_err();
        assert_eq!(error.code(), "folder-taken");
        assert_eq!(count(&recent), "50");
    }

    #[test]
    fn a_clone_that_did_not_finish_leaves_nothing_behind() {
        let (git, dir) = (Git::default(), tempfile::tempdir().unwrap());
        let folder = dir.path().join("loja");
        assert!(git.clone_repository(&Network::silent(), "/nada", &folder, false).is_err());
        assert!(!folder.exists());

        // Accepts the connection and never answers.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("git://127.0.0.1:{}/loja", silent.local_addr().unwrap().port());
        // This one was there before.
        fs::create_dir(&folder).unwrap();
        let network = Network::silent();
        let (cancel, place) = (network.cancel.clone(), folder.clone());
        let cloning =
            thread::spawn(move || git.clone_repository(&network, &address, &place, false));
        let _connection = silent.accept().unwrap();
        cancel.cancel();
        assert_eq!(cloning.join().unwrap().unwrap_err().code(), "cancelled");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn a_clone_that_only_missed_the_files_stays() {
        let sandbox = Sandbox::new();
        sandbox.commit("a", "um\n", "Um");
        sandbox.commit(".gitattributes", "a filter=ruim\n", "Filtro");
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("config");
        let filter = "[filter \"ruim\"]\nsmudge = false\nclean = cat\nrequired = true\n";
        fs::write(&settings, filter).unwrap();
        let program = dir.path().join("git");
        let settings_of = format!("GIT_CONFIG_GLOBAL='{}'", settings.display());
        fs::write(&program, format!("#!/bin/sh\n{settings_of} exec git \"$@\"\n")).unwrap();
        let only_me = std::os::unix::fs::PermissionsExt::from_mode(0o700);
        fs::set_permissions(&program, only_me).unwrap();
        let (git, folder) = (Git::new(&program), dir.path().join("x/loja"));
        let address = sandbox.path().to_str().unwrap();
        let error = git.clone_repository(&Network::silent(), address, &folder, false).unwrap_err();
        assert_eq!(error.code(), "files-missing");
        let text = error.to_string();
        assert!(text.contains("smudge filter ruim failed"), "{text}");
        assert!(!text.contains("git restore") && !text.contains("Clone succeeded"), "{text}");
        assert_eq!(count(&folder), "2");
        // Discarding brings what is missing, once the filter works.
        let status = Repository::find(&git, &folder).unwrap().unwrap().status().unwrap();
        assert!(status.staged.is_empty() && !status.changes.is_empty());
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_not_the_fault_of_git() {
        let (git, dir) = (Git::default(), tempfile::tempdir().unwrap());
        fs::write(dir.path().join("arquivo"), "").unwrap();
        let clone = |folder: &str| {
            let folder = dir.path().join(folder);
            git.clone_repository(&Network::silent(), "/nada", &folder, false).unwrap_err()
        };
        let error = clone("arquivo/loja");
        assert_eq!(error.code(), "folder-not-made");
        assert!(error.to_string().contains("há um arquivo no caminho"), "{error}");
        // The folders above it that were made for it go too, and the others stay.
        fs::create_dir(dir.path().join("minha")).unwrap();
        clone("minha/a/b/loja");
        assert!(dir.path().join("minha").exists() && !dir.path().join("minha/a").exists());
    }

    #[test]
    fn a_new_repository_is_ready_for_the_first_commit() {
        let (git, dir) = (Git::default(), tempfile::tempdir().unwrap());
        let new = NewRepository {
            folder: dir.path().join("a/loja"),
            ignore: Some(Ignore::Rust),
            license: Some(License::Mit),
            branch: "trunk".into(),
        };
        git.create_repository(&new).unwrap();
        let repository = Repository::find(&git, &new.folder).unwrap().unwrap();
        let status = repository.status().unwrap();
        assert_eq!(status.branch.as_deref(), Some("trunk"));
        let staged: Vec<_> = status.staged.iter().map(|it| it.path.to_str().unwrap()).collect();
        assert_eq!(staged, [".gitignore", "LICENSE"]);
        assert!(status.changes.is_empty());
        assert_eq!(git.create_repository(&new).unwrap_err().code(), "folder-taken");

        let empty = NewRepository {
            folder: dir.path().join("vazio"),
            ignore: None,
            license: None,
            branch: "main".into(),
        };
        git.create_repository(&empty).unwrap();
        assert_eq!(fs::read_dir(&empty.folder).unwrap().count(), 1);
        let wrong =
            NewRepository { folder: dir.path().join("errado"), branch: "a..b".into(), ..empty };
        assert_eq!(git.create_repository(&wrong).unwrap_err().code(), "bad-branch-name");
        assert!(!wrong.folder.exists());
    }
}
