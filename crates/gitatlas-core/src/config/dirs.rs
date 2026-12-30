use std::{
    env,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use sha2::{Digest as _, Sha256};

/// Where the app keeps its files, following the XDG specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home: PathBuf,
    /// What the user chose.
    pub config: PathBuf,
    /// What the app remembers by itself: sizes, recent repositories, open tabs.
    pub state: PathBuf,
    /// What can be deleted without losing anything.
    pub cache: PathBuf,
}

impl AppDirs {
    /// `None` when the system does not report the home folder.
    pub fn from_env() -> Option<Self> {
        let home = env::home_dir().filter(|home| home.is_absolute())?;
        // The specification says to ignore relative values.
        let base = |variable: &str, default: &str| {
            env::var_os(variable)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| home.join(default))
                .join("gitatlas")
        };
        Some(Self {
            config: base("XDG_CONFIG_HOME", ".config"),
            state: base("XDG_STATE_HOME", ".local/state"),
            cache: base("XDG_CACHE_HOME", ".cache"),
            home,
        })
    }

    /// Everything inside one folder, for the tests.
    pub fn inside(folder: impl Into<PathBuf>) -> Self {
        let folder = folder.into();
        Self {
            home: folder.join("home"),
            config: folder.join("config"),
            state: folder.join("state"),
            cache: folder.join("cache"),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    pub fn layout_file(&self) -> PathBuf {
        self.state.join("layout.json")
    }

    pub fn session_file(&self) -> PathBuf {
        self.state.join("session.json")
    }

    /// Where the journal of the repository with these files is. It has copies of what was discarded.
    pub fn journal_folder(&self, root: &Path) -> PathBuf {
        self.state.join("repositories").join(key(root))
    }

    /// The messages to start from in this repository.
    pub fn templates_file(&self, root: &Path) -> PathBuf {
        self.config.join("templates").join(key(root)).with_extension("json")
    }

    /// What the user chose to see in the graph of this repository.
    pub fn graph_file(&self, root: &Path) -> PathBuf {
        self.config.join("graphs").join(key(root)).with_extension("json")
    }

    pub fn photos_folder(&self) -> PathBuf {
        self.cache.join("photos")
    }

    /// The accounts that were connected. Neither keys nor passwords are in it.
    pub fn accounts_file(&self) -> PathBuf {
        self.state.join("accounts.json")
    }

    pub fn recent_file(&self) -> PathBuf {
        self.state.join("recent.json")
    }
}

/// The name of a repository in the folders of the app.
fn key(root: &Path) -> String {
    let hash = Sha256::digest(root.as_os_str().as_bytes());
    hash.iter().take(16).map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_repository_has_its_own_journal() {
        let dirs = AppDirs::inside("/casa");
        let folder = |root: &str| dirs.journal_folder(Path::new(root));
        assert_eq!(folder("/a"), folder("/a"));
        assert_ne!(folder("/a"), folder("/b"));
        assert!(folder("/a").starts_with("/casa/state/repositories"));
    }
}
