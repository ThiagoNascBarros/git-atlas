//! What the configuration of a repository says about its branches and its servers.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize, Serializer};

use super::super::git::{GitError, Repository, without_hidden, without_password};

/// A value of the configuration. The address of a server may have a password or a key in it, that
/// never goes to a file of the app: after closing it, only Git and the user know it.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Setting(String);

pub type Settings = BTreeMap<String, Vec<Setting>>;

impl Serialize for Setting {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&without_password(&self.0))
    }
}

impl fmt::Debug for Setting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&without_password(&self.0), formatter)
    }
}

impl Setting {
    /// What to give to Git, and whether a secret is missing in it.
    pub fn known(&self) -> (String, bool) {
        match without_hidden(&self.0) {
            Some(address) => (address, true),
            None => (self.0.clone(), false),
        }
    }

    /// As far as it can be told, when the secret of one of them is not known.
    fn is_same(&self, other: &Self) -> bool {
        let bare = |it: &Self| {
            let shown = without_password(&it.0);
            without_hidden(&shown).unwrap_or(shown)
        };
        self == other || (self.known().1 || other.known().1) && bare(self) == bare(other)
    }
}

pub fn are_same(one: Option<&Vec<Setting>>, other: Option<&Vec<Setting>>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => {
            one.len() == other.len() && one.iter().zip(other).all(|(a, b)| a.is_same(b))
        }
        (one, other) => one == other,
    }
}

pub fn read_settings(repository: &Repository) -> Result<Settings, GitError> {
    let names = r"^((branch|gitflow|remote)\.|fetch\.prune$)";
    let output = match repository.run(["config", "--local", "-z", "--get-regexp", names]) {
        // Quiet: there is nothing about any of them.
        Err(GitError::Failed(text)) if text.is_empty() => return Ok(Settings::new()),
        output => String::from_utf8_lossy(&output?).into_owned(),
    };
    let mut settings = Settings::new();
    for (name, value) in output.split('\0').filter_map(|entry| entry.split_once('\n')) {
        settings.entry(name.to_owned()).or_default().push(Setting(value.to_owned()));
    }
    Ok(settings)
}
