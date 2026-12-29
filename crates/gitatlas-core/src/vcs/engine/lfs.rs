//! Git LFS: what it takes care of, and bringing and sending the content.

use std::{
    fs,
    path::{Component, PathBuf},
};

use super::{
    super::git::{GitError, Network, Repository},
    Engine, Entry, Runner,
};

/// Only what Git LFS needs to read and write the files, without its hooks.
const PREPARE: [&str; 4] = ["lfs", "install", "--local", "--skip-repo"];
/// Sends the content along with the commits.
const HOOK: &str = "pre-push";
/// All that Git LFS may write.
const HOOKS: [&str; 4] = [HOOK, "post-checkout", "post-commit", "post-merge"];
const RULES: &str = ".gitattributes";

impl Engine {
    /// From now on, the files with these names are for Git LFS.
    pub fn track_large(&self, pattern: &str) -> Result<Entry, GitError> {
        let pattern = pattern.trim();
        if pattern.starts_with('!') {
            return Err(GitError::PatternNegated(pattern.to_owned()));
        }
        if self.has_rule(pattern)? {
            return Err(GitError::AlreadyTracked(pattern.to_owned()));
        }
        let mut files = vec![PathBuf::from(RULES)];
        files.extend(hooks_in_the_project(self.repository())?);
        self.perform(format!("Rastrear {pattern} com o Git LFS"), &files, |runner| {
            put_hooks(runner)?;
            if !is_ready(runner.repository()) {
                runner.run_with_patterns(PREPARE)?;
            }
            runner.run_with_patterns(["lfs", "track", "--", pattern])?;
            Ok(())
        })
    }

    pub fn untrack_large(&self, pattern: &str) -> Result<Entry, GitError> {
        self.perform(format!("Parar de rastrear {pattern}"), &[RULES.into()], |runner| {
            runner.run_with_patterns(["lfs", "untrack", "--", pattern])?;
            Ok(())
        })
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
    let hook = fs::read_to_string(hook_folder(runner.repository())?.join(HOOK));
    let hook = hook.unwrap_or_default();
    match hook.contains("git lfs") || hook.contains("git-lfs") {
        true => Ok(()),
        false => Err(GitError::HookInTheWay(HOOK.to_owned())),
    }
}

fn hook_folder(repository: &Repository) -> Result<PathBuf, GitError> {
    let path = repository.run(["rev-parse", "--git-path", "hooks"])?;
    Ok(repository.root().join(String::from_utf8_lossy(&path).trim_end_matches('\n')))
}

/// Some projects keep their hooks among the files, and what is written there would go into a commit.
fn hooks_in_the_project(repository: &Repository) -> Result<Vec<PathBuf>, GitError> {
    let folder = hook_folder(repository)?;
    let Ok(folder) = folder.strip_prefix(repository.root()) else { return Ok(Vec::new()) };
    let is_a_file_of_git = folder.starts_with(".git");
    let goes_out = folder.components().any(|it| it == Component::ParentDir);
    Ok(match is_a_file_of_git || goes_out {
        true => Vec::new(),
        false => HOOKS.iter().map(|hook| folder.join(hook)).collect(),
    })
}
