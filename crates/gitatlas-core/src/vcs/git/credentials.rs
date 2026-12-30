//! Where Git keeps passwords: a program of the user's choice, the credential helper.

use std::path::Path;

use super::{Git, GitError, repository::finish};

/// How the program of the user keeps passwords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeper {
    /// The one of the system, or another program that says how it keeps them.
    Vault,
    /// Anyone who reads the files of the user reads them.
    File,
    /// For some minutes.
    Memory,
}

impl Git {
    /// What keeps passwords for this address when Git is in this folder. `None` when nothing does.
    pub fn keeper(&self, folder: &Path, url: &str) -> Option<Keeper> {
        let arguments = ["config", "--get-urlmatch", "credential.helper", url];
        let output = self.command(folder).args(arguments).output().ok()?;
        let helper = String::from_utf8_lossy(&output.stdout);
        // `store --file=x` or `/usr/lib/git-core/git-credential-store`.
        let program = helper.split_whitespace().next()?;
        let name = program.rsplit('/').next()?;
        Some(match name.trim_start_matches("git-credential-") {
            "store" => Keeper::File,
            "cache" => Keeper::Memory,
            _ => Keeper::Vault,
        })
    }

    /// Takes a password that was typed out of where Git, in this folder, keeps them.
    pub fn forget_credential(
        &self,
        folder: &Path,
        url: &str,
        username: &str,
        password: &str,
    ) -> Result<(), GitError> {
        if [url, username, password].iter().any(|text| text.contains(['\n', '\0'])) {
            return Err(GitError::Unexpected("credential".to_owned()));
        }
        let mut git = self.command(folder);
        git.args(["credential", "reject"]);
        let input = format!("url={url}\nusername={username}\npassword={password}\n\n");
        finish(git, input.as_bytes()).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};

    const URL: &str = "https://loja.com";

    #[test]
    fn a_password_can_be_taken_out_of_where_git_keeps_it() {
        let (sandbox, git) = (Sandbox::new(), Git::default());
        let kept = sandbox.path().join("senhas");
        // Whatever this computer has does not count.
        sandbox.git(&["config", "credential.helper", ""]);
        assert_eq!(git.keeper(sandbox.path(), URL), None);
        let helper = format!("store --file={}", kept.display());
        sandbox.git(&["config", "--add", "credential.helper", &helper]);
        assert_eq!(git.keeper(sandbox.path(), URL), Some(Keeper::File));

        let line = "https://ana:segredo@loja.com\n";
        let other = "https://bruno:outro@loja.com\n";
        fs::write(&kept, format!("{line}{other}")).unwrap();
        git.forget_credential(sandbox.path(), URL, "ana", "segredo").unwrap();
        assert_eq!(fs::read_to_string(&kept).unwrap(), other);
        // It must not become another line of what Git reads.
        assert!(git.forget_credential(sandbox.path(), URL, "bruno\nx=y", "outro").is_err());
        assert_eq!(fs::read_to_string(&kept).unwrap(), other);
    }

    #[test]
    fn tells_how_passwords_are_kept() {
        let (sandbox, git) = (Sandbox::new(), Git::default());
        for (helper, expected) in [
            ("libsecret", Keeper::Vault),
            ("/usr/bin/git-credential-manager", Keeper::Vault),
            ("cache --timeout=60", Keeper::Memory),
            ("/usr/lib/git-core/git-credential-store", Keeper::File),
        ] {
            sandbox.git(&["config", "credential.helper", helper]);
            assert_eq!(git.keeper(sandbox.path(), URL), Some(expected), "{helper}");
        }
    }
}
