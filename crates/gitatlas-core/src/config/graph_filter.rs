use std::{collections::BTreeSet, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{
    support::fs::{read_json, write_json},
    vcs::git::{References, Tips},
};

/// What the user chose to see in the graph of a repository. The names are whole, as in
/// `refs/heads/main`, and one that ends with a slash is for all that is under it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphFilter {
    /// With any, the graph only has these.
    pub only: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
    /// The ones that come first in their groups.
    pub pinned: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphChange {
    /// Only this one, whatever was there before.
    Only(String),
    /// This one too.
    Join(String),
    Leave(String),
    Hide(String),
    Show(String),
    Pin(String),
    Unpin(String),
    /// The pinned ones stay.
    ShowAll,
}

/// All the stashes. Each one has no name that lasts.
pub const STASHES: &str = "refs/stash/";
pub const TAGS: &str = "refs/tags/";

impl GraphFilter {
    pub fn load(file: &Path) -> io::Result<Self> {
        read_json(file)
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(file, self)
    }

    pub fn change(&mut self, change: GraphChange) {
        match change {
            GraphChange::Only(name) => {
                self.hidden.remove(&name);
                self.only = BTreeSet::from([name]);
            }
            GraphChange::Join(name) => {
                self.hidden.remove(&name);
                self.only.insert(name);
            }
            GraphChange::Leave(name) => {
                self.only.remove(&name);
            }
            GraphChange::Hide(name) => {
                self.only.remove(&name);
                self.hidden.insert(name);
            }
            GraphChange::Show(name) => {
                // If it was hidden with its group, the group comes back.
                self.hidden.retain(|hidden| !covers(hidden, &name));
            }
            GraphChange::Pin(name) => {
                self.pinned.insert(name);
            }
            GraphChange::Unpin(name) => {
                self.pinned.remove(&name);
            }
            GraphChange::ShowAll => {
                self.only.clear();
                self.hidden.clear();
            }
        }
    }

    /// Without the names that do not exist now. They may come back, so who saves keeps them.
    pub fn existing(&self, references: &References) -> Self {
        let names = names(references);
        let keep = |chosen: &BTreeSet<String>| {
            let exists = |it: &&String| names.iter().any(|name| covers(it, name));
            chosen.iter().filter(exists).cloned().collect()
        };
        Self { only: keep(&self.only), hidden: keep(&self.hidden), pinned: keep(&self.pinned) }
    }

    /// The graph has less than everything.
    pub fn is_active(&self) -> bool {
        !self.only.is_empty() || !self.hidden.is_empty()
    }

    pub fn is_hidden(&self, name: &str) -> bool {
        self.hidden.iter().any(|hidden| covers(hidden, name))
    }

    /// The chosen ones and, of each branch, the one it follows on the server.
    pub fn alone(&self, references: &References) -> BTreeSet<String> {
        let mut alone = self.only.clone();
        for branch in &references.local {
            let upstream = references
                .remote
                .iter()
                .find(|remote| branch.upstream.as_deref() == Some(remote.full_name().as_str()));
            if let Some(upstream) = upstream.filter(|_| self.only.contains(&branch.reference())) {
                alone.insert(upstream.reference());
            }
        }
        alone
    }

    /// Where the history starts from. Only of a filter that [`Self::existing`] made.
    pub fn tips(&self, references: &References) -> Tips {
        if self.only.is_empty() {
            Tips::Without(self.hidden.iter().cloned().collect())
        } else {
            Tips::Only(self.alone(references).into_iter().collect())
        }
    }

    /// What is checked out is always there, unless the user chose others.
    pub fn has_head(&self, references: &References) -> bool {
        self.only.is_empty()
            || references.current().is_some_and(|it| self.only.contains(&it.reference()))
    }

    pub fn has_stashes(&self) -> bool {
        self.only.is_empty() && !self.hidden.contains(STASHES)
    }
}

fn covers(chosen: &str, name: &str) -> bool {
    chosen == name || chosen.ends_with('/') && name.starts_with(chosen)
}

/// Every name that can be chosen.
fn names(references: &References) -> Vec<String> {
    let local = references.local.iter().map(|it| it.reference());
    let remote = references.remote.iter().map(|it| it.reference());
    let tags = references.tags.iter().map(|it| it.reference());
    let stashes = references.stashes.first().map(|_| STASHES.to_owned());
    local.chain(remote).chain(tags).chain(stashes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vcs::git::{LocalBranch, RemoteBranch, Tag};

    fn references() -> References {
        let local = |name: &str, upstream: Option<&str>, is_current| LocalBranch {
            name: name.into(),
            upstream: upstream.map(Into::into),
            is_current,
            ..LocalBranch::default()
        };
        let remote = |name: &str| RemoteBranch {
            remote: "origin".into(),
            name: name.into(),
            hash: "a".into(),
        };
        References {
            local: vec![local("develop", Some("origin/develop"), false), local("x", None, true)],
            remote: vec![remote("develop"), remote("y")],
            tags: vec![Tag { name: "v1".into(), hash: "a".into() }],
            ..References::default()
        }
    }

    fn filter(changes: impl IntoIterator<Item = GraphChange>) -> GraphFilter {
        let mut filter = GraphFilter::default();
        changes.into_iter().for_each(|change| filter.change(change));
        filter
    }

    #[test]
    fn a_branch_alone_brings_its_side_on_the_server() {
        let develop = || "refs/heads/develop".to_owned();
        let one = filter([GraphChange::Hide(develop()), GraphChange::Only(develop())]);
        let tips = ["refs/heads/develop", "refs/remotes/origin/develop"].map(String::from);
        assert_eq!(one.tips(&references()), Tips::Only(tips.into()));
        assert!(!one.has_head(&references()) && !one.has_stashes() && !one.is_hidden(&develop()));
        let mut both = one.clone();
        both.change(GraphChange::Join("refs/heads/x".into()));
        assert!(both.has_head(&references()));
        both.change(GraphChange::Leave("refs/heads/x".into()));
        assert_eq!(both, one);
    }

    #[test]
    fn a_hidden_group_has_all_that_is_under_it() {
        let hidden = ["refs/remotes/origin/", TAGS].map(|it| GraphChange::Hide(it.into()));
        let mut hidden = filter(hidden);
        assert!(hidden.is_hidden("refs/remotes/origin/y") && hidden.is_hidden("refs/tags/v1"));
        assert!(!hidden.is_hidden("refs/heads/x") && hidden.has_stashes());
        assert!(!hidden.is_hidden("refs/remotes/origin2/y"));
        hidden.change(GraphChange::Show("refs/remotes/origin/y".into()));
        assert!(!hidden.is_hidden("refs/remotes/origin/develop"));
        hidden.change(GraphChange::Pin("refs/heads/x".into()));
        hidden.change(GraphChange::ShowAll);
        assert!(!hidden.is_active());
        assert_eq!(hidden, filter([GraphChange::Pin("refs/heads/x".into())]));
    }

    #[test]
    fn what_is_gone_does_not_count_but_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a/graph.json");
        let saved = filter([
            GraphChange::Only("refs/heads/foi".into()),
            GraphChange::Hide(TAGS.into()),
            GraphChange::Hide(STASHES.into()),
        ]);
        saved.save(&file).unwrap();
        let read = GraphFilter::load(&file).unwrap();
        assert_eq!(read, saved);
        let existing = read.existing(&references());
        assert!(existing.only.is_empty() && existing.has_head(&references()));
        assert_eq!(existing.tips(&references()), Tips::Without(vec![TAGS.into()]));
    }
}
