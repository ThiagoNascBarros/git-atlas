//! The servers that a repository knows.

use super::{GitError, Network, Repository};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub fetch: String,
    /// `None` when it is the same as the one to fetch.
    pub push: Option<String>,
}

impl Repository {
    /// In the order they were added.
    pub fn remotes(&self) -> Result<Vec<Remote>, GitError> {
        let pattern = r"^remote\..*\.(url|pushurl)$";
        match self.run(["config", "--local", "-z", "--get-regexp", pattern]) {
            // Quiet: there is none.
            Err(GitError::Failed(text)) if text.is_empty() => Ok(Vec::new()),
            output => Ok(parse(&String::from_utf8_lossy(&output?))),
        }
    }

    /// Whether a fetch takes out of the list the branches that left the server.
    pub fn forgets_what_left(&self) -> bool {
        let value = self.run(["config", "--get", "--type=bool", "fetch.prune"]);
        value.is_ok_and(|value| value.trim_ascii() == b"true")
    }

    /// Asks the server for something small, to know that the address and the access work.
    pub fn test_remote(&self, network: &Network, name: &str) -> Result<(), GitError> {
        let mut git = self.command();
        git.args(["ls-remote", "--quiet", "--", name, "HEAD"]);
        network.run(&git)
    }
}

fn parse(output: &str) -> Vec<Remote> {
    let mut remotes = Vec::<Remote>::new();
    for (key, value) in output.split('\0').filter_map(|entry| entry.split_once('\n')) {
        let parts = key.strip_prefix("remote.").and_then(|it| it.rsplit_once('.'));
        let Some((name, kind)) = parts else { continue };
        let at = remotes.iter().position(|it| it.name == name).unwrap_or(remotes.len());
        if at == remotes.len() {
            remotes.push(Remote { name: name.to_owned(), ..Remote::default() });
        }
        let remote = &mut remotes[at];
        match kind {
            // With more than one address, Git fetches from the first.
            "url" if remote.fetch.is_empty() => value.clone_into(&mut remote.fetch),
            "pushurl" if remote.push.is_none() => remote.push = Some(value.to_owned()),
            _ => {}
        }
    }
    remotes
}
