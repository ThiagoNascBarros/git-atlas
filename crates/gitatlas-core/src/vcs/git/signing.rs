//! Why Git could not sign a commit.

use std::{env, fmt, path::Path, process::Command};

use super::{Repository, SignatureKind};

/// The most likely reason, with what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigningProblem {
    /// Nobody said which key to use.
    NoKeySet,
    /// The configuration points to a key that is not there.
    KeyMissing(String),
    /// The program that signs is not there.
    ProgramMissing(String),
    KeyExpired(String),
    /// There is a key, so it must be the password.
    Locked(SignatureKind),
    Unknown,
}

impl fmt::Display for SigningProblem {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKeySet => out.write_str(
                "Nenhuma chave foi escolhida. Rode: git config --global user.signingkey \
                 ~/.ssh/id_ed25519.pub",
            ),
            Self::KeyMissing(key) => write!(
                out,
                "A chave {key} não existe neste computador. Confira user.signingkey na \
                 configuração do Git."
            ),
            Self::ProgramMissing(program) => {
                write!(out, "O programa {program}, que assina, não foi encontrado. Instale-o.")
            }
            Self::KeyExpired(key) => {
                write!(out, "A chave {key} venceu. Renove a data dela ou escolha outra.")
            }
            Self::Locked(SignatureKind::Ssh) => out.write_str(
                "A chave existe, mas não abriu. Se ela tem senha, rode ssh-add no terminal e \
                 tente de novo.",
            ),
            Self::Locked(_) => out.write_str(
                "A chave existe, mas não abriu. Se ela tem senha, digite-a quando o gpg pedir.",
            ),
            Self::Unknown => out.write_str("O que o Git respondeu diz o motivo."),
        }
    }
}

impl Repository {
    /// Whether the configuration asks to sign every commit.
    pub(crate) fn signs_commits(&self) -> bool {
        let value = self.run(["config", "--type=bool", "--get", "commit.gpgsign"]);
        value.is_ok_and(|value| value.starts_with(b"true"))
    }

    /// Looks for what is wrong, because what the programs say changes with the language.
    pub(crate) fn signing_problem(&self) -> SigningProblem {
        let key = self.config("user.signingkey");
        let program = |names: &[&str], usual: &str| {
            names.iter().find_map(|name| self.config(name)).unwrap_or_else(|| usual.to_owned())
        };
        match self.config("gpg.format").as_deref() {
            Some("ssh") => {
                let Some(key) = key else {
                    let has_command = self.config("gpg.ssh.defaultKeyCommand").is_some();
                    return match has_command {
                        true => SigningProblem::Unknown,
                        false => SigningProblem::NoKeySet,
                    };
                };
                let program = program(&["gpg.ssh.program"], "ssh-keygen");
                // It may be the key itself, that the agent of SSH has.
                let is_path = !key.starts_with("ssh-") && !key.starts_with("key::");
                match () {
                    () if !is_installed(&program) => SigningProblem::ProgramMissing(program),
                    () if is_path && !self.root().join(&key).exists() => {
                        SigningProblem::KeyMissing(key)
                    }
                    () => SigningProblem::Locked(SignatureKind::Ssh),
                }
            }
            Some("x509") => {
                let program = program(&["gpg.x509.program"], "gpgsm");
                match is_installed(&program) {
                    true => SigningProblem::Unknown,
                    false => SigningProblem::ProgramMissing(program),
                }
            }
            _ => {
                let program = program(&["gpg.openpgp.program", "gpg.program"], "gpg");
                if !is_installed(&program) {
                    return SigningProblem::ProgramMissing(program);
                }
                let Some(key) = key.or_else(|| self.committer()) else {
                    return SigningProblem::Unknown;
                };
                let keys = Command::new(&program)
                    .args(["--batch", "--with-colons", "--list-secret-keys", "--", &key])
                    .output()
                    .map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
                match can_use(&keys.unwrap_or_default()) {
                    None => SigningProblem::KeyMissing(key),
                    Some(false) => SigningProblem::KeyExpired(key),
                    Some(true) => SigningProblem::Locked(SignatureKind::OpenPgp),
                }
            }
        }
    }

    /// The name and the email, as Git looks for them among the keys.
    fn committer(&self) -> Option<String> {
        let identity = self.run(["var", "GIT_COMMITTER_IDENT"]).ok()?;
        let identity = String::from_utf8_lossy(&identity).into_owned();
        Some(identity[..=identity.rfind('>')?].to_owned())
    }
}

fn is_installed(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let folders = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&folders).any(|folder| folder.join(program).is_file())
}

/// Whether there is a key that still can sign, from `gpg --with-colons`. `None` without any key.
fn can_use(keys: &str) -> Option<bool> {
    let states = keys.lines().filter_map(|line| line.strip_prefix("sec:")?.split(':').next());
    // Expired, revoked, disabled or invalid.
    let usable: Vec<_> = states.map(|state| !matches!(state, "e" | "r" | "d" | "i")).collect();
    (!usable.is_empty()).then(|| usable.contains(&true))
}

#[cfg(test)]
mod tests {
    use super::can_use;

    #[test]
    fn finds_the_state_of_a_gpg_key() {
        assert_eq!(can_use("sec:e:255:22:DD9F:17:1::u:::sc:::+::ed25519:::0:\n"), Some(false));
        assert_eq!(
            can_use("tru::1\nsec:u:255:22:DD9F:17:::u:::sc:::+::ed25519:::0:\n"),
            Some(true)
        );
        // One of them is enough.
        assert_eq!(can_use("sec:e:255\nsec:u:255\n"), Some(true));
        assert_eq!(can_use(""), None);
    }
}
