//! Adding, changing and removing servers.

use super::{
    super::git::{GitError, Remote, check_address},
    Engine, Entry, Runner,
};

impl Engine {
    pub fn add_remote(&self, remote: &Remote) -> Result<Entry, GitError> {
        self.check_remote(remote, None)?;
        self.perform(format!("Adicionar o remoto {}", remote.name), &[], |runner| {
            runner.run(["remote", "add", "--", &remote.name, remote.fetch.trim()])?;
            set_push_address(runner, remote, None)
        })
    }

    /// Changes the remote `name` into `remote`.
    pub fn edit_remote(&self, name: &str, remote: &Remote) -> Result<Entry, GitError> {
        let old = self.check_remote(remote, Some(name))?.unwrap_or_default();
        self.perform(format!("Alterar o remoto {name}"), &[], |runner| {
            if name != remote.name {
                runner.run(["remote", "rename", "--", name, &remote.name])?;
            }
            // One that has several addresses keeps them while nobody changes the first.
            if old.fetch != remote.fetch.trim() {
                runner.run(["remote", "set-url", "--", &remote.name, remote.fetch.trim()])?;
            }
            set_push_address(runner, remote, old.push.as_deref())
        })
    }

    /// Its branches leave the list. On the server, nothing changes.
    pub fn remove_remote(&self, name: &str) -> Result<Entry, GitError> {
        self.perform(format!("Remover o remoto {name}"), &[], |runner| {
            runner.run(["remote", "remove", "--", name]).map(drop)
        })
    }

    /// Whether a fetch takes out of the list the branches that left the server.
    pub fn forget_what_left(&self, forget: bool) -> Result<Entry, GitError> {
        let label = match forget {
            true => "Tirar da lista as branches apagadas no remoto",
            false => "Manter na lista as branches apagadas no remoto",
        };
        self.perform(label, &[], |runner| {
            let value = if forget { "true" } else { "false" };
            runner.run(["config", "--local", "--replace-all", "fetch.prune", value]).map(drop)
        })
    }

    /// Returns how the one called `current` is now.
    fn check_remote(
        &self,
        remote: &Remote,
        current: Option<&str>,
    ) -> Result<Option<Remote>, GitError> {
        let name = &remote.name;
        let reference = format!("refs/remotes/{name}/x");
        if name.starts_with('-') || self.repository().run(["check-ref-format", &reference]).is_err()
        {
            return Err(GitError::BadRemoteName(name.clone()));
        }
        let mut remotes = self.repository().remotes()?;
        let old = remotes.iter().find(|it| Some(it.name.as_str()) == current);
        // Git takes others, such as `../loja.git`: one that was already there stays.
        let stays = |address: &&String| {
            old.is_some_and(|old| old.fetch == **address || old.push.as_ref() == Some(*address))
        };
        let addresses = [Some(&remote.fetch), remote.push.as_ref()].into_iter().flatten();
        addresses.filter(|it| !stays(it)).try_for_each(|it| check_address(it))?;
        if Some(name.as_str()) != current && remotes.iter().any(|it| it.name == *name) {
            return Err(GitError::RemoteExists(name.clone()));
        }
        let at = remotes.iter().position(|it| Some(it.name.as_str()) == current);
        Ok(at.map(|at| remotes.swap_remove(at)))
    }
}

fn set_push_address(
    runner: &mut Runner<'_>,
    remote: &Remote,
    old: Option<&str>,
) -> Result<(), GitError> {
    let key = format!("remote.{}.pushurl", remote.name);
    match remote.push.as_deref().map(str::trim) {
        new if new == old => Ok(()),
        Some(new) => runner.run(["config", "--local", "--replace-all", &key, new]).map(drop),
        None => runner.run(["config", "--local", "--unset-all", &key]).map(drop),
    }
}
