//! Git LFS: what it takes care of, and bringing and sending the content.

use std::{fs, path::PathBuf};

use super::{
    super::git::{GitError, Network, Repository},
    Engine, Entry, Runner,
};

/// Only what Git LFS needs to read and write the files, without its hooks.
const PREPARE: [&str; 4] = ["lfs", "install", "--local", "--skip-repo"];
/// Sends the content along with the commits.
const HOOK: &str = "pre-push";

impl Engine {
    /// From now on, the files with these names are for Git LFS.
    pub fn track_large(&self, pattern: &str) -> Result<Entry, GitError> {
        let pattern = pattern.trim();
        if self.has_rule(pattern)? {
            return Err(GitError::AlreadyTracked(pattern.to_owned()));
        }
        self.change_rules(format!("Rastrear {pattern} com o Git LFS"), |runner| {
            put_hooks(runner)?;
            if !is_ready(runner.repository()) {
                runner.run_with_patterns(PREPARE)?;
            }
            runner.run_with_patterns(["lfs", "track", "--", pattern])?;
            Ok(())
        })
    }

    pub fn untrack_large(&self, pattern: &str) -> Result<Entry, GitError> {
        self.change_rules(format!("Parar de rastrear {pattern}"), |runner| {
            runner.run_with_patterns(["lfs", "untrack", "--", pattern])?;
            Ok(())
        })
    }

    fn change_rules(
        &self,
        label: String,
        act: impl FnOnce(&mut Runner<'_>) -> Result<(), GitError>,
    ) -> Result<Entry, GitError> {
        self.perform(label, &[PathBuf::from(".gitattributes")], act)
    }

    fn has_rule(&self, pattern: &str) -> Result<bool, GitError> {
        let mut rules = self.repository().large_patterns()?.into_iter();
        Ok(rules.any(|it| it.is_of_root() && it.pattern == pattern))
    }

    /// Brings the content of the files that are checked out.
    pub fn download_large(&self, network: &Network) -> Result<(), GitError> {
        if !is_ready(self.repository()) {
            // Without it, the content comes but does not go to the files.
            self.online(network, "Preparar o Git LFS", &PREPARE)?;
        }
        self.online(network, "Baixar arquivos grandes", &["lfs", "pull"])
    }

    /// Sends all that the server does not have of the branch that is checked out, and tells which
    /// server it is.
    pub fn upload_large(&self, network: &Network) -> Result<String, GitError> {
        let repository = self.repository();
        let branch = repository.status()?.branch;
        let following = match &branch {
            Some(branch) => repository.following(branch)?.map(|it| it.remote),
            None => None,
        };
        let branch = branch.as_deref().unwrap_or("HEAD");
        let remote = following.map_or_else(|| repository.main_remote(branch), Ok)?;
        // Of every commit, and not only of the new ones: some may have been sent without it.
        let arguments = ["lfs", "push", "--all", &remote, branch];
        self.online(network, &format!("Enviar arquivos grandes para {remote}"), &arguments)?;
        Ok(remote)
    }
}

/// Git knows that these files go through Git LFS.
fn is_ready(repository: &Repository) -> bool {
    repository.run(["config", "--get", "filter.lfs.process"]).is_ok()
}

/// One that the user has stays as it is, and may already call Git LFS.
fn put_hooks(runner: &mut Runner<'_>) -> Result<(), GitError> {
    let result = runner.run_with_patterns(["lfs", "update"]);
    if let Err(error @ GitError::LfsMissing) = result {
        return Err(error);
    }
    let repository = runner.repository();
    let path = repository.run(["rev-parse", "--git-path", &format!("hooks/{HOOK}")])?;
    let path = repository.root().join(String::from_utf8_lossy(&path).trim_end());
    let hook = fs::read_to_string(path).unwrap_or_default();
    match hook.contains("git lfs") || hook.contains("git-lfs") {
        true => Ok(()),
        false => Err(GitError::HookInTheWay(HOOK.to_owned())),
    }
}
