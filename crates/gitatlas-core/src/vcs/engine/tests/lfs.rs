use std::sync::{Arc, Mutex};

use super::*;
use crate::vcs::git::{Cancel, Git, Repository, testing::script};

const RULE: &str = "*.psd filter=lfs diff=lfs merge=lfs -text\n";

/// With `a.psd` in Git LFS, sent to a server.
fn sent() -> (Bench, tempfile::TempDir) {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let server = bench.sandbox.with_server();
    let address = format!("file://{}", server.path().display());
    bench.sandbox.git(&["remote", "set-url", "origin", &address]);
    bench.engine.track_large("*.psd").unwrap();
    bench.sandbox.git(&["add", ".gitattributes"]);
    bench.sandbox.commit("a.psd", &"x".repeat(2000), "Capa");
    (bench, server)
}

fn is_note(sandbox: &Sandbox, name: &str) -> bool {
    sandbox.read(name).starts_with("version https://git-lfs")
}

#[test]
fn tracks_and_stops_and_goes_back() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.goes_back_and_forth(|engine| {
        engine.track_large(" *.psd ").unwrap();
    });
    assert_eq!(bench.sandbox.read(".gitattributes"), RULE);
    // The computer was not ready for it: nothing else has to be done.
    bench.sandbox.commit("a.psd", &"x".repeat(2000), "Capa");
    assert!(bench.sandbox.git(&["cat-file", "blob", ":a.psd"]).starts_with("version"));
    assert!(bench.sandbox.path().join(".git/hooks/pre-push").exists());
    assert_eq!(bench.engine.track_large("*.psd").unwrap_err().code(), "already-tracked");
    bench.engine.track_large("fotos novas/*.raw").unwrap();
    bench.sandbox.git(&["add", ".gitattributes"]);
    bench.goes_back_and_forth(|engine| {
        engine.untrack_large("fotos novas/*.raw").unwrap();
    });
    assert_eq!(bench.sandbox.read(".gitattributes"), RULE);
    let labels: Vec<_> = bench.engine.entries().unwrap().into_iter().map(|it| it.label).collect();
    assert_eq!(labels[0], "Rastrear *.psd com o Git LFS");
    assert_eq!(labels.last().unwrap(), "Parar de rastrear fotos novas/*.raw");
}

#[test]
fn a_hook_of_the_user_stays() {
    let bench = bench();
    let hook = bench.sandbox.path().join(".git/hooks/pre-push");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    script(&hook, "exit 0");
    let before = fs::read_to_string(&hook).unwrap();
    // Without it, a push would leave the content behind.
    assert_eq!(bench.engine.track_large("*.psd").unwrap_err().code(), "hook-in-the-way");
    assert_eq!(fs::read_to_string(&hook).unwrap(), before);
    assert!(!bench.sandbox.path().join(".gitattributes").exists());
    script(&hook, "git lfs pre-push \"$@\"");
    bench.engine.track_large("*.psd").unwrap();
}

#[test]
fn hooks_in_the_project_also_go_back() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.git(&["config", "core.hooksPath", ".husky"]);
    fs::create_dir(bench.sandbox.path().join(".husky")).unwrap();
    script(&bench.sandbox.path().join(".husky/pre-commit"), "exit 0");
    bench.goes_back_and_forth(|engine| {
        engine.track_large("*.psd").unwrap();
        assert!(engine.repository().root().join(".husky/pre-push").exists());
    });
    assert!(bench.sandbox.path().join(".husky/pre-push").exists());
    bench.engine.undo().unwrap();
    let hooks = fs::read_dir(bench.sandbox.path().join(".husky")).unwrap();
    let hooks: Vec<_> = hooks.map(|it| it.unwrap().file_name()).collect();
    assert_eq!(hooks, ["pre-commit"]);
}

#[test]
fn a_pattern_that_git_ignores_is_refused() {
    let bench = bench();
    let error = bench.engine.track_large(" !*.psd").unwrap_err();
    assert_eq!(error.code(), "pattern-negated");
    assert!(!bench.sandbox.path().join(".gitattributes").exists());
}

#[test]
fn sends_and_brings_the_content() {
    let (bench, server) = sent();
    let stored = server.path().join("lfs/objects");
    let told = Arc::new(Mutex::new(Vec::new()));
    let network = || {
        let told = told.clone();
        Network::new(Cancel::default(), move |progress| told.lock().unwrap().push(progress))
    };
    assert_eq!(bench.engine.upload_large(&network()).unwrap(), "origin");
    assert!(stored.exists());
    assert!(told.lock().unwrap().iter().any(|it| it.stage == "Enviando arquivos grandes"));
    // A push takes the content along.
    fs::remove_dir_all(&stored).unwrap();
    bench.engine.push(&network(), "main", None).unwrap();
    assert!(stored.exists());

    // Someone else, whose computer was not ready when it came.
    let mut other = bench_of(Sandbox::colleague(server.path()));
    let address = format!("file://{}", server.path().display());
    other.sandbox.git(&["remote", "set-url", "origin", &address]);
    assert!(is_note(&other.sandbox, "a.psd"));
    told.lock().unwrap().clear();
    other.engine.download_large(&network()).unwrap();
    assert_eq!(other.sandbox.read("a.psd").len(), 2000);
    let status = other.sandbox.repository.status().unwrap();
    assert_eq!(status.changed_files(), 0);
    let last = told.lock().unwrap().last().cloned().unwrap();
    assert_eq!((last.stage, last.percent), ("Baixando arquivos grandes", Some(100)));
    assert!(last.detail.starts_with("1 de 1"), "{}", last.detail);

    // The server lost it.
    fs::remove_dir_all(&stored).unwrap();
    other = bench_of(Sandbox::colleague(server.path()));
    other.sandbox.git(&["remote", "set-url", "origin", &address]);
    let error = other.engine.download_large(&Network::silent()).unwrap_err();
    assert_eq!(error.code(), "content-missing");
    assert!(is_note(&other.sandbox, "a.psd"));
}

#[test]
fn needs_a_server_and_the_program() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let error = bench.engine.upload_large(&Network::silent()).unwrap_err();
    assert_eq!(error.code(), "no-remote");

    let without = bench._folder.path().join("git-sem-lfs");
    script(
        &without,
        "for it in \"$@\"; do [ \"$it\" = lfs ] && { echo \"git: 'lfs' is not a git command. See \
         'git --help'.\" >&2; exit 1; }; done\nexec git \"$@\"",
    );
    let git = Git::new(without);
    let repository = Repository::find(&git, bench.sandbox.path()).unwrap().unwrap();
    assert!(!repository.large_files().unwrap().is_installed);
    let engine = Engine::new(repository, bench._folder.path().join("outro"));
    assert_eq!(engine.track_large("*.psd").unwrap_err().code(), "lfs-missing");
    let error = engine.download_large(&Network::silent()).unwrap_err();
    assert_eq!(error.code(), "lfs-missing");
}
