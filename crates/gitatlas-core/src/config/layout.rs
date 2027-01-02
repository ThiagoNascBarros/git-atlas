use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::support::fs::{read_json, write_json};

/// Sizes of the panels, in pixels, and how their lists show.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub references: f32,
    pub changes: f32,
    /// Height of the panel with the differences.
    pub diff: f32,
    /// Files by folder, and not one after the other.
    pub files_as_tree: bool,
    /// The two versions of a file side by side, and not one below the other.
    pub diff_split: bool,
    pub closed_groups: ClosedGroups,
}

/// Groups of references that the user closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClosedGroups {
    pub local: bool,
    pub remote: bool,
    pub tags: bool,
    pub worktrees: bool,
    pub submodules: bool,
    pub stashes: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            references: 256.,
            changes: 352.,
            diff: 240.,
            files_as_tree: false,
            diff_split: false,
            closed_groups: ClosedGroups::default(),
        }
    }
}

impl Layout {
    pub const REFERENCES: (f32, f32) = (180., 480.);
    pub const CHANGES: (f32, f32) = (280., 640.);
    pub const DIFF: (f32, f32) = (120., 2000.);

    /// The file may have been edited by hand.
    fn clamped(self) -> Self {
        let clamp = |size: f32, (least, most): (f32, f32), default: f32| match size.is_finite() {
            true => size.clamp(least, most),
            false => default,
        };
        let default = Self::default();
        Self {
            references: clamp(self.references, Self::REFERENCES, default.references),
            changes: clamp(self.changes, Self::CHANGES, default.changes),
            diff: clamp(self.diff, Self::DIFF, default.diff),
            files_as_tree: self.files_as_tree,
            diff_split: self.diff_split,
            closed_groups: self.closed_groups,
        }
    }

    pub fn load(file: &Path) -> io::Result<Self> {
        read_json::<Self>(file).map(Self::clamped)
    }

    pub fn save(self, file: &Path) -> io::Result<()> {
        write_json(file, &self)
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;

    #[test]
    fn sizes_come_back_within_their_limits() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a/layout.json");
        assert_eq!(Layout::load(&file).unwrap(), Layout::default());
        let layout = Layout { references: 300., ..Layout::default() };
        layout.save(&file).unwrap();
        assert_eq!(Layout::load(&file).unwrap(), layout);
        std::fs::write(&file, r#"{"references": 5, "changes": 9000}"#).unwrap();
        let layout = Layout::load(&file).unwrap();
        assert_eq!((layout.references, layout.changes, layout.diff), (180., 640., 240.));
    }
}
