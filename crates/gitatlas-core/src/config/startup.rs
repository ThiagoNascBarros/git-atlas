use std::{
    io,
    path::{Path, PathBuf},
};

use super::{AppDirs, Layout, Session, Settings};
use crate::accounts::Computer;

/// Everything the first window needs from the disk, read before there is an interface to block.
#[derive(Debug, Clone, PartialEq)]
pub struct Startup {
    pub dirs: AppDirs,
    pub settings: Settings,
    pub layout: Layout,
    pub session: Session,
    /// The SSH of the user.
    pub computer: Computer,
    /// The executable of the app, that Git runs to ask for a password. Without it, Git does not ask.
    pub program: Option<PathBuf>,
    /// The folder asked for in the command line.
    pub open: Option<PathBuf>,
    /// What could not be read. The defaults took its place.
    pub problems: Vec<String>,
}

impl Startup {
    pub fn load(dirs: AppDirs) -> Self {
        let mut problems = Vec::new();
        let settings = or_default(Settings::load, &dirs.settings_file(), &mut problems);
        let layout = or_default(Layout::load, &dirs.layout_file(), &mut problems);
        let session = or_default(Session::load, &dirs.session_file(), &mut problems);
        let computer = Computer::new(&dirs.home);
        Self { computer, dirs, settings, layout, session, program: None, open: None, problems }
    }
}

fn or_default<T: Default>(
    load: impl FnOnce(&Path) -> io::Result<T>,
    file: &Path,
    problems: &mut Vec<String>,
) -> T {
    load(file).unwrap_or_else(|error| {
        problems.push(format!("Não foi possível ler {}: {error}", file.display()));
        T::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cannot_be_read_does_not_stop_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::inside(dir.path());
        assert!(Startup::load(dirs.clone()).problems.is_empty());
        // A folder where the file should be.
        std::fs::create_dir_all(dirs.settings_file()).unwrap();
        let startup = Startup::load(dirs);
        assert_eq!(startup.settings, Settings::default());
        assert_eq!(startup.problems.len(), 1);
    }
}
