//! Which files are selected: one, that is open, or several of the same section.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use gitatlas_core::vcs::git::Change;
use gpui_kit::Modifiers;

use super::{Section, SectionKind};

/// What a click does to the ones that were already selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    Alone,
    /// Joins or leaves the others.
    Toggle,
    /// All from the last one chosen up to this one.
    UpTo,
}

impl From<Modifiers> for Reach {
    fn from(modifiers: Modifiers) -> Self {
        match modifiers {
            it if it.shift => Self::UpTo,
            it if it.control || it.platform => Self::Toggle,
            _ => Self::Alone,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Selection {
    /// The one that is open.
    lead: Option<(SectionKind, PathBuf)>,
    /// Where a range starts.
    anchor: PathBuf,
    /// With the lead, and in its section.
    all: HashSet<PathBuf>,
}

impl Selection {
    pub fn lead(&self) -> Option<&(SectionKind, PathBuf)> {
        self.lead.as_ref()
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn has(&self, kind: SectionKind, path: &Path) -> bool {
        self.lead.as_ref().is_some_and(|(section, _)| *section == kind) && self.all.contains(path)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// `shown` are the files of the section that are in sight, in order. `false` when the file was
    /// only taken out of the selection, so there is nothing to open.
    pub fn pick(&mut self, kind: SectionKind, path: &Path, reach: Reach, shown: &[&Path]) -> bool {
        let is_same_section = self.lead.as_ref().is_some_and(|(section, _)| *section == kind);
        let place = |path: &Path| shown.iter().position(|it| *it == path);
        match reach {
            Reach::Toggle if is_same_section => {
                self.anchor = path.to_path_buf();
                if self.all.len() > 1 && self.all.remove(path) {
                    return false;
                }
                self.all.insert(path.to_path_buf());
            }
            Reach::UpTo
                if is_same_section
                    && let (Some(from), Some(to)) = (place(&self.anchor), place(path)) =>
            {
                let range = &shown[from.min(to)..=from.max(to)];
                self.all = range.iter().map(|path| path.to_path_buf()).collect();
            }
            _ => {
                self.anchor = path.to_path_buf();
                self.all = HashSet::from([path.to_path_buf()]);
            }
        }
        self.lead = Some((kind, path.to_path_buf()));
        true
    }

    /// Lets go of the files that are no longer there.
    pub fn keep_existing(&mut self, sections: &[Section]) {
        let Some((kind, lead)) = &self.lead else { return };
        let files = sections.iter().find(|section| section.kind == *kind);
        let files: HashSet<&PathBuf> =
            files.iter().flat_map(|it| &it.files).map(|change| &change.path).collect();
        if files.contains(lead) {
            self.all.retain(|path| files.contains(path));
        } else {
            self.clear();
        }
    }

    /// What a button beside this file is for: all of the selection, if it is in it.
    pub fn with(&self, section: &Section, change: &Change) -> Vec<Change> {
        if !self.has(section.kind, &change.path) {
            return vec![change.clone()];
        }
        section.files.iter().filter(|it| self.all.contains(&it.path)).cloned().collect()
    }
}
