use std::{env, path::PathBuf};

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

    pub fn photos_folder(&self) -> PathBuf {
        self.cache.join("photos")
    }

    pub fn recent_file(&self) -> PathBuf {
        self.state.join("recent.json")
    }
}
