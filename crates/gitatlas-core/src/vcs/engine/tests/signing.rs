use super::*;
use crate::vcs::git::{
    SignatureKind, SigningProblem, Verdict,
    testing::{SshKey, script},
};

fn ready() -> Bench {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bench
}

fn commit(bench: &Bench, unsigned: bool) -> Result<Entry, GitError> {
    bench.engine.commit_with(&NewCommit {
        message: "Dois".to_owned(),
        unsigned,
        ..NewCommit::default()
    })
}

/// Why it was not signed. Nothing may be different after it.
fn problem(bench: &Bench) -> SigningProblem {
    let before = bench.everything();
    let error = commit(bench, false).unwrap_err();
    assert_eq!(error.code(), "not-signed");
    assert_eq!(bench.everything(), before);
    match error {
        GitError::NotSigned { problem, output } => {
            assert!(!output.is_empty());
            problem
        }
        error => panic!("{error}"),
    }
}

#[test]
fn signs_as_the_configuration_says() {
    let bench = ready();
    let key = SshKey::new();
    key.sign_with(&bench.sandbox);
    commit(&bench, false).unwrap();
    let head = bench.sandbox.git(&["rev-parse", "HEAD"]);
    let signature = bench.sandbox.repository.signature(head.trim()).unwrap().unwrap();
    assert_eq!(signature.verdict, Verdict::Unconfirmed);
}

#[test]
fn tells_that_the_key_is_not_there_and_goes_without_it_only_once() {
    let bench = ready();
    let key = SshKey::new();
    key.sign_with(&bench.sandbox);
    let path = key.public();
    drop(key);
    assert_eq!(problem(&bench), SigningProblem::KeyMissing(path));
    commit(&bench, true).unwrap();
    let head = bench.sandbox.git(&["rev-parse", "HEAD"]);
    assert_eq!(bench.sandbox.repository.signature(head.trim()).unwrap(), None);
    // The configuration is as it was.
    bench.sandbox.write("a.txt", "três\n");
    bench.stage(&["a.txt"]).unwrap();
    assert!(matches!(problem(&bench), SigningProblem::KeyMissing(_)));
}

#[test]
fn tells_the_other_reasons_of_ssh() {
    let bench = ready();
    let key = SshKey::with_password("segredo");
    key.sign_with(&bench.sandbox);
    assert_eq!(problem(&bench), SigningProblem::Locked(SignatureKind::Ssh));
    bench.sandbox.git(&["config", "gpg.ssh.program", "/nowhere/ssh"]);
    assert_eq!(problem(&bench), SigningProblem::ProgramMissing("/nowhere/ssh".into()));
    bench.sandbox.git(&["config", "user.signingkey", ""]);
    assert_eq!(problem(&bench), SigningProblem::NoKeySet);
}

#[test]
fn tells_the_reasons_of_gpg() {
    let bench = ready();
    let home = tempfile::tempdir().unwrap();
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let gpg = home.path().join("gpg");
    script(&gpg, &format!("exec gpg --homedir '{}' \"$@\"", home.path().display()));
    for (name, value) in
        [("gpg.program", gpg.to_str().unwrap()), ("gpg.format", "openpgp"), ("commit.gpgsign", "1")]
    {
        bench.sandbox.git(&["config", name, value]);
    }
    // Without a choice, Git looks for the key of who commits.
    let ana = "Ana <ana@example.com>".to_owned();
    assert_eq!(problem(&bench), SigningProblem::KeyMissing(ana));
    bench.sandbox.git(&["config", "user.signingkey", "ABCD1234"]);
    assert_eq!(problem(&bench), SigningProblem::KeyMissing("ABCD1234".into()));
    bench.sandbox.git(&["config", "gpg.program", "/nowhere/gpg"]);
    assert_eq!(problem(&bench), SigningProblem::ProgramMissing("/nowhere/gpg".into()));
}

#[test]
fn what_is_not_about_signing_keeps_its_reason() {
    let bench = ready();
    SshKey::new().sign_with(&bench.sandbox);
    // Even with a key that would fail, a hook comes first.
    let hooks = bench.sandbox.path().join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    script(&hooks.join("pre-commit"), "echo não passou >&2; exit 3");
    let error = commit(&bench, false).unwrap_err();
    assert!(matches!(error, GitError::HookRefused { code: 3, .. }), "{error}");
    fs::remove_file(hooks.join("pre-commit")).unwrap();
    bench.unstage(&["a.txt"]).unwrap();
    assert!(matches!(commit(&bench, false), Err(GitError::NothingToCommit)));
}
