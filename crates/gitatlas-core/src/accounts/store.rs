use std::{io, path::PathBuf};

use serde::{Deserialize, Serialize};

use super::Place;
use crate::support::fs::{read_json, write_json};

/// One that worked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    #[serde(flatten)]
    pub place: Place,
    /// The private key.
    pub key: PathBuf,
    /// Made by GitAtlas, and used only here.
    pub is_own_key: bool,
    /// Who the server says it is. Not all of them do.
    pub person: Option<String>,
    /// The addresses with `https://` go through SSH.
    pub swaps_https: bool,
}

/// The accounts, in a file.
#[derive(Debug, Clone)]
pub struct AccountStore {
    file: PathBuf,
}

impl AccountStore {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    pub fn list(&self) -> io::Result<Vec<Account>> {
        read_json(&self.file)
    }

    /// Takes the place of the one with the same address.
    pub fn put(&self, account: Account) -> io::Result<Vec<Account>> {
        let mut accounts = self.list()?;
        match accounts.iter_mut().find(|it| it.place.host == account.place.host) {
            Some(old) => *old = account,
            None => accounts.push(account),
        }
        write_json(&self.file, &accounts)?;
        Ok(accounts)
    }

    pub fn remove(&self, host: &str) -> io::Result<Vec<Account>> {
        let mut accounts = self.list()?;
        accounts.retain(|account| account.place.host != host);
        write_json(&self.file, &accounts)?;
        Ok(accounts)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Site, *};

    #[test]
    fn there_is_one_account_for_each_address() {
        let folder = tempfile::tempdir().unwrap();
        let store = AccountStore::new(folder.path().join("a/accounts.json"));
        assert_eq!(store.list().unwrap(), []);
        let account = |place: Place, person: &str| Account {
            place,
            key: "/casa/.ssh/x".into(),
            is_own_key: true,
            person: Some(person.to_owned()),
            swaps_https: false,
        };
        store.put(account(Site::GitHub.into(), "ana")).unwrap();
        store.put(account(Place::new("github.com", "trabalho").unwrap(), "loja")).unwrap();
        store.put(account(Site::GitHub.into(), "bia")).unwrap();
        let people = |accounts: Vec<Account>| {
            accounts.into_iter().filter_map(|it| it.person).collect::<Vec<_>>()
        };
        assert_eq!(people(store.list().unwrap()), ["bia", "loja"]);
        assert_eq!(people(store.remove("github.com").unwrap()), ["loja"]);
        assert_eq!(people(store.list().unwrap()), ["loja"]);
    }
}
