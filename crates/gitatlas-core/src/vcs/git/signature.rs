//! Who signed a commit, as Git and the keys of this computer tell.

use std::collections::HashMap;

use super::{GitError, Repository, check, spawn_error};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureKind {
    OpenPgp,
    Ssh,
    X509,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It matches, and the key is trusted.
    Good,
    /// It matches, but nobody said here whose key it is.
    Unconfirmed,
    /// It matches, but the signature or the key is past its date.
    Expired,
    /// It matches, but the owner gave up the key.
    Revoked,
    /// The public key is not in this computer.
    NoKey,
    /// What checks this kind of signature is missing or failed.
    Unchecked,
    /// The commit changed after it was signed.
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub kind: SignatureKind,
    pub verdict: Verdict,
    pub signer: Option<String>,
    /// The fingerprint, or what is known of it.
    pub key: Option<String>,
}

impl Repository {
    /// The signature of a commit, already checked. `None` when nobody signed it.
    pub fn signature(&self, hash: &str) -> Result<Option<Signature>, GitError> {
        // Most commits have none, and then there is no need for the programs that check.
        let commit = self.run(["cat-file", "commit", hash])?;
        let Some(kind) = kind_of(&String::from_utf8_lossy(&commit)) else { return Ok(None) };
        let config = self.config_outside()?;
        let outside = |name: &str| config.get(name).map(String::as_str);
        let gpg = outside("gpg.openpgp.program").or(outside("gpg.program")).unwrap_or("gpg");
        let mut options = vec![
            format!("gpg.program={gpg}"),
            format!("gpg.openpgp.program={gpg}"),
            format!("gpg.x509.program={}", outside("gpg.x509.program").unwrap_or("gpgsm")),
            format!("gpg.ssh.program={}", outside("gpg.ssh.program").unwrap_or("ssh-keygen")),
        ];
        let list = self.config("gpg.ssh.allowedSignersFile");
        if !list.is_some_and(|list| self.root().join(list).is_file()) {
            // Without a list Git does not even check, and it still can tell what was changed.
            options.push("gpg.ssh.allowedSignersFile=/dev/null".to_owned());
        }
        let mut command = self.reader();
        command.args(options.iter().flat_map(|option| ["-c", option]));
        command.args(["show", "--no-patch", "--format=%G?%x1f%GS%x1f%GF%x1f%GK%x1f%GG"]);
        let output = check(command.args(["--end-of-options", hash]).output())?;
        Ok(Some(parse(kind, &String::from_utf8_lossy(&output))))
    }

    /// What the configuration says, with `~` as the folder of the user.
    pub(super) fn config(&self, name: &str) -> Option<String> {
        let value = self.run(["config", "--type=path", "--get", name]).ok()?;
        let value = String::from_utf8_lossy(&value).trim_end_matches('\n').to_owned();
        (!value.is_empty()).then_some(value)
    }

    /// The `gpg.` part of the configuration, without the one of the repository: a downloaded one
    /// must not pick a program to run.
    fn config_outside(&self) -> Result<HashMap<String, String>, GitError> {
        let mut command = self.reader();
        command.env("GIT_DIR", "/dev/null").args(["config", "--null", "--get-regexp", r"^gpg\."]);
        // It fails when there is nothing.
        let output = command.output().map_err(spawn_error)?.stdout;
        let text = String::from_utf8_lossy(&output);
        let pairs = text.split('\0').filter_map(|pair| pair.split_once('\n'));
        Ok(pairs.map(|(name, value)| (name.to_owned(), value.to_owned())).collect())
    }
}

/// The kind that the headers of a commit tell.
fn kind_of(commit: &str) -> Option<SignatureKind> {
    let headers = commit.lines().take_while(|line| !line.is_empty());
    let mut signatures = headers.filter_map(|line| {
        let (name, value) = line.split_once(' ')?;
        matches!(name, "gpgsig" | "gpgsig-sha256").then_some(value)
    });
    let start = signatures.next()?;
    Some(match () {
        () if start.contains("SSH SIGNATURE") => SignatureKind::Ssh,
        () if start.contains("SIGNED MESSAGE") => SignatureKind::X509,
        () => SignatureKind::OpenPgp,
    })
}

/// Reads `%G?%x1f%GS%x1f%GF%x1f%GK%x1f%GG`.
fn parse(kind: SignatureKind, text: &str) -> Signature {
    let mut fields = text.splitn(5, '\u{1f}').map(str::trim);
    let mut next = || fields.next().unwrap_or_default().to_owned();
    let (letter, signer, fingerprint, key, said) = (next(), next(), next(), next(), next());
    let verdict = match letter.as_str() {
        "G" => Verdict::Good,
        "U" => Verdict::Unconfirmed,
        "X" | "Y" => Verdict::Expired,
        "R" => Verdict::Revoked,
        "E" => Verdict::NoKey,
        // Git also says that it is bad when the program that checks is missing, or is too old.
        "B" => match kind {
            SignatureKind::Ssh if !said.contains("Signature verification failed") => {
                Verdict::Unchecked
            }
            _ if said.is_empty() => Verdict::Unchecked,
            _ => Verdict::Bad,
        },
        _ => Verdict::Unchecked,
    };
    let known = |text: String| (!text.is_empty()).then_some(text);
    Signature { kind, verdict, signer: known(signer), key: known(fingerprint).or(known(key)) }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::testing::{Sandbox, SshKey};
    use super::*;

    fn signed() -> (Sandbox, SshKey, String) {
        let (sandbox, key) = (Sandbox::new(), SshKey::new());
        key.sign_with(&sandbox);
        let hash = sandbox.commit_hash("a.txt", "um\n", "Assinado");
        (sandbox, key, hash)
    }

    #[test]
    fn a_commit_without_signature_has_none() {
        let sandbox = Sandbox::new();
        // The message may talk about one.
        let hash =
            sandbox.commit_hash("a.txt", "um\n", "a\n\ngpgsig -----BEGIN SSH SIGNATURE-----");
        assert_eq!(sandbox.repository.signature(&hash).unwrap(), None);
    }

    #[test]
    fn a_trusted_key_makes_it_good() {
        let (sandbox, key, hash) = signed();
        key.trust(&sandbox, "ana@example.com");
        let signature = sandbox.repository.signature(&hash).unwrap().unwrap();
        assert_eq!((signature.kind, signature.verdict), (SignatureKind::Ssh, Verdict::Good));
        assert_eq!(signature.signer.as_deref(), Some("ana@example.com"));
        assert!(signature.key.unwrap().starts_with("SHA256:"));
    }

    #[test]
    fn without_a_list_of_keys_it_still_matches() {
        let (sandbox, _key, hash) = signed();
        let signature = sandbox.repository.signature(&hash).unwrap().unwrap();
        assert_eq!((signature.verdict, signature.signer), (Verdict::Unconfirmed, None));
        assert!(signature.key.unwrap().starts_with("SHA256:"));
    }

    #[test]
    fn a_changed_commit_is_bad() {
        let (sandbox, key, hash) = signed();
        key.trust(&sandbox, "ana@example.com");
        let text = sandbox.git(&["cat-file", "commit", &hash]);
        sandbox.write("fake", &text.replace("Assinado", "Trocado"));
        let fake = sandbox.git(&["hash-object", "-t", "commit", "-w", "fake"]);
        let signature = sandbox.repository.signature(fake.trim()).unwrap().unwrap();
        assert_eq!(signature.verdict, Verdict::Bad);
    }

    #[test]
    fn the_repository_does_not_pick_the_program_that_checks() {
        let (sandbox, _key, hash) = signed();
        let program = sandbox.path().join("programa");
        let ran = sandbox.path().join("rodou");
        crate::vcs::git::testing::script(&program, &format!("touch '{}'", ran.display()));
        for name in ["gpg.program", "gpg.ssh.program", "gpg.openpgp.program"] {
            sandbox.git(&["config", name, program.to_str().unwrap()]);
        }
        sandbox.git(&["config", "log.showSignature", "true"]);
        let signature = sandbox.repository.signature(&hash).unwrap().unwrap();
        assert_eq!(signature.verdict, Verdict::Unconfirmed);
        // Neither do the other ways to read a commit, that Git would mix with its answer.
        assert_eq!(sandbox.repository.commit_details(&hash).unwrap().commit.hash, hash);
        assert!(!ran.exists());
        fs::remove_file(program).unwrap();
    }

    #[test]
    fn knows_each_kind() {
        let commit = |name: &str| format!("tree 1\ngpgsig -----BEGIN {name}-----\n x\n\na");
        assert_eq!(kind_of(&commit("SSH SIGNATURE")), Some(SignatureKind::Ssh));
        assert_eq!(kind_of(&commit("PGP SIGNATURE")), Some(SignatureKind::OpenPgp));
        assert_eq!(kind_of(&commit("SIGNED MESSAGE")), Some(SignatureKind::X509));
        let sha256 = commit("PGP SIGNATURE").replace("gpgsig", "gpgsig-sha256");
        assert_eq!(kind_of(&sha256), Some(SignatureKind::OpenPgp));
        assert_eq!(kind_of("tree 1\n\ngpgsig -----BEGIN PGP SIGNATURE-----"), None);
    }

    #[test]
    fn reads_every_answer_of_git() {
        use SignatureKind::{OpenPgp, Ssh};
        let verdict = |kind, text: &str| parse(kind, &text.replace('|', "\u{1f}")).verdict;
        for (letter, expected) in [
            ("G", Verdict::Good),
            ("U", Verdict::Unconfirmed),
            ("X", Verdict::Expired),
            ("Y", Verdict::Expired),
            ("R", Verdict::Revoked),
            ("E", Verdict::NoKey),
            ("B", Verdict::Bad),
            ("N", Verdict::Unchecked),
        ] {
            assert_eq!(verdict(OpenPgp, &format!("{letter}|Ana|F1|K1|gpg: ...")), expected);
        }
        // Git says the same of a program that is missing or that does not know how to check.
        assert_eq!(verdict(OpenPgp, "B||||"), Verdict::Unchecked);
        assert_eq!(verdict(Ssh, "B||||unknown option -- Y\nusage:"), Verdict::Unchecked);
        assert_eq!(verdict(Ssh, "B||||Signature verification failed: x"), Verdict::Bad);
        // Without the public key there is no fingerprint, only the short name.
        assert_eq!(parse(OpenPgp, "E\u{1f}\u{1f}\u{1f}DD9F").key.as_deref(), Some("DD9F"));
    }
}
