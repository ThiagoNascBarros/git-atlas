use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    support::fs::{read_json, write_json},
    tools::ToolSettings,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// Follows the system until the user picks one.
    #[default]
    System,
    Light,
    Dark,
}

/// What the user chose. Every field has a default, so old files keep working.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// The icons of the buttons stay still.
    pub reduce_motion: bool,
    /// Asks servers for the photos of the authors, which tells them who they are.
    pub author_photos: bool,
    /// `None` is the one the system finds.
    pub git_program: Option<PathBuf>,
    /// The programs that solve conflicts and compare files.
    pub tools: ToolSettings,
}

impl Settings {
    pub fn load(file: &Path) -> io::Result<Self> {
        read_json(file)
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(file, self)
    }
}

#[cfg(test)]
mod tests {
    use super::{Settings, ThemeChoice, ToolSettings};
    use crate::tools::{ToolChoice, ToolSetting};

    #[test]
    fn a_choice_is_kept_and_unknown_fields_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        assert_eq!(Settings::load(&file).unwrap(), Settings::default());
        let settings = Settings {
            theme: ThemeChoice::Dark,
            reduce_motion: true,
            author_photos: true,
            git_program: Some("/opt/git".into()),
            tools: ToolSettings {
                merge: ToolSetting { choice: ToolChoice::KDiff3, command: "x \"$MERGED\"".into() },
                ..ToolSettings::default()
            },
        };
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file).unwrap(), settings);
        std::fs::write(&file, r#"{"from_the_future": 1, "theme": "light"}"#).unwrap();
        assert_eq!(Settings::load(&file).unwrap().theme, ThemeChoice::Light);
    }
}
