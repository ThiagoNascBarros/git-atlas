//! Tags: making them, deleting them, and the same on a server.

use super::{
    super::git::{GitError, Network},
    Engine, Entry,
};

impl Engine {
    /// Marks a commit. With a message, the tag also keeps who made it and when.
    pub fn create_tag(&self, name: &str, target: &str, message: &str) -> Result<Entry, GitError> {
        let repository = self.repository();
        let reference = format!("refs/tags/{name}");
        let is_name = !name.starts_with('-') && name != "HEAD";
        if !is_name || repository.run(["check-ref-format", &reference]).is_err() {
            return Err(GitError::BadTagName(name.to_owned()));
        }
        if repository.run(["show-ref", "--verify", "--quiet", &reference]).is_ok() {
            return Err(GitError::TagExists(name.to_owned()));
        }
        let message = message.trim();
        if !message.is_empty() && repository.run(["var", "GIT_COMMITTER_IDENT"]).is_err() {
            return Err(GitError::IdentityMissing);
        }
        // Not the branch of the same name, and not a tag of a tag.
        let target = format!("{target}^{{commit}}");
        self.perform(format!("Criar tag {name}"), &[], |runner| {
            if message.is_empty() {
                // To sign it, Git would need a message.
                let light = ["-c", "tag.gpgSign=false", "tag", name, &target];
                return runner.run(light).map(|_| ());
            }
            // A line of the user may start with `#`.
            let tag = ["tag", "-a", "--cleanup=whitespace", "-F", "-", name, &target];
            runner.run_with(tag, message.as_bytes()).map(|_| ())
        })
    }

    pub fn delete_tag(&self, name: &str) -> Result<Entry, GitError> {
        self.perform(format!("Excluir tag {name}"), &[], |runner| {
            runner.run(["tag", "-d", name]).map(|_| ())
        })
    }

    /// There is no way back from this one: others may already have it.
    pub fn push_tag(&self, network: &Network, remote: &str, name: &str) -> Result<(), GitError> {
        let tag = format!("refs/tags/{name}");
        let label = format!("Enviar tag {name} para {remote}");
        self.online(network, &label, &["push", "--progress", remote, &tag])
    }

    /// Nor from this one. Fails with [`GitError::TagNotThere`] when the server does not have it.
    pub fn delete_remote_tag(
        &self,
        network: &Network,
        remote: &str,
        name: &str,
    ) -> Result<(), GitError> {
        let tag = format!("refs/tags/{name}");
        let label = format!("Excluir tag {name} de {remote}");
        let arguments = ["push", "--progress", "--delete", remote, &tag];
        self.online(network, &label, &arguments).map_err(|error| match error {
            GitError::AlreadyGone => GitError::TagNotThere(name.to_owned(), remote.to_owned()),
            error => error,
        })
    }
}
