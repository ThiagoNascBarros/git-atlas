use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::support::fs::{read_json, write_json};

/// What was open when the app closed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<PathBuf>,
    /// `None` when the start screen was in front.
    pub active: Option<usize>,
}

impl Session {
    pub fn load(file: &Path) -> io::Result<Self> {
        let mut session: Self = read_json(file)?;
        session.active = session.active.filter(|active| *active < session.tabs.len());
        Ok(session)
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(file, self)
    }
}

#[cfg(test)]
mod tests {
    use super::Session;

    #[test]
    fn an_active_tab_that_does_not_exist_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.json");
        let session = Session { tabs: vec!["/a".into(), "/b".into()], active: Some(1) };
        session.save(&file).unwrap();
        assert_eq!(Session::load(&file).unwrap(), session);
        std::fs::write(&file, r#"{"tabs": ["/a"], "active": 3}"#).unwrap();
        assert_eq!(Session::load(&file).unwrap().active, None);
    }
}
