//! Fetching, pulling and pushing (Atlas-030).

use std::{fs, os::unix::fs::PermissionsExt as _};

use super::{super::*, Bench, bench};
use crate::vcs::git::{Network, PullMode, testing::Sandbox};

/// Ana's repository, a server with its `main` and Bruno's copy.
fn together() -> (Bench, Sandbox, tempfile::TempDir) {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let server = bench.sandbox.with_server();
    let bruno = Sandbox::colleague(server.path());
    (bench, bruno, server)
}

#[test]
fn a_tag_that_comes_does_not_stop_going_back() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bench.sandbox.git(&["tag", "v1"]);
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.sandbox.repository.status().unwrap().staged, []);
    assert_eq!(bench.sandbox.git(&["tag"]), "v1\n");
}

#[test]
fn a_tag_that_someone_moved_does_not_go_back() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let make = |runner: &mut Runner<'_>| runner.run(["tag", "v1"]).map(|_| ());
    bench.engine.perform("Criar tag v1", &[], make).unwrap();
    bench.sandbox.git(&["tag", "-f", "-m", "Outra", "v1"]);
    assert_eq!(bench.engine.undo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.sandbox.git(&["tag"]), "v1\n");
}

/// What was done, from the oldest to the newest, with the last command of each one.
fn journal(bench: &Bench) -> Vec<(String, String)> {
    let line = |entry: &Entry| entry.commands.last().map(|it| it.line.clone());
    let entries = bench.engine.entries().unwrap();
    entries.iter().map(|it| (it.label.clone(), line(it).unwrap_or_default())).collect()
}

fn subjects(sandbox: &Sandbox, branch: &str) -> Vec<String> {
    let log = sandbox.git(&["log", "--format=%s", branch, "--"]);
    log.lines().map(str::to_owned).collect()
}

fn current(bench: &Bench) -> String {
    bench.sandbox.git(&["branch", "--show-current"]).trim().to_owned()
}

/// Bruno commits this file on `main` and sends it.
fn bruno_sends(bruno: &Sandbox, name: &str, text: &str) {
    bruno.commit(name, text, &format!("Bruno: {name}"));
    bruno.git(&["push", "-q", "origin", "HEAD:main"]);
}

fn quiet() -> Network {
    Network::silent()
}

#[test]
fn a_fetch_brings_news_and_is_not_something_to_undo() {
    let (bench, bruno, _server) = together();
    bench.sandbox.write("a.txt", "dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bruno_sends(&bruno, "b.txt", "um\n");
    bruno.git(&["tag", "v1"]);
    bruno.git(&["push", "-q", "--tags", "origin"]);
    assert_eq!(bench.sandbox.repository.last_fetch(), None);
    bench.engine.fetch(&quiet()).unwrap();
    let status = bench.sandbox.repository.status().unwrap();
    assert_eq!((status.behind, status.staged.len()), (1, 1));
    assert_eq!(bench.sandbox.git(&["tag"]), "v1\n");
    assert!(bench.sandbox.repository.last_fetch().is_some());
    let (label, line) = journal(&bench).pop().unwrap();
    assert_eq!(label, "Buscar");
    assert!(line.ends_with(" fetch --progress origin"), "{line}");
    assert_eq!(bench.engine.undo().unwrap().unwrap().label, "Preparar a.txt");
}

#[test]
fn without_a_server_it_says_so() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    assert_eq!(bench.engine.fetch(&quiet()).unwrap_err().code(), "no-remote");
    assert_eq!(bench.engine.push(&quiet(), "main", None).unwrap_err().code(), "no-remote");
    let error = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap_err();
    assert_eq!(error.code(), "no-upstream");
}

#[test]
fn pulls_the_current_branch_and_goes_back() {
    let (bench, bruno, _server) = together();
    bruno_sends(&bruno, "b.txt", "um\n");
    bench.engine.fetch(&quiet()).unwrap();
    bench.sandbox.write("a.txt", "alterado\n");
    bench.stage(&["a.txt"]).unwrap();
    bench.goes_back_and_forth(|engine| {
        let pulled = engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
        assert_eq!(pulled.received, [("main".to_owned(), 1)]);
        assert_eq!(pulled.entry.unwrap().label, "Puxar main");
    });
    assert_eq!(bench.sandbox.read("b.txt"), "um\n");
    assert_eq!(bench.sandbox.read("a.txt"), "alterado\n");
    let pulled = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
    assert!(pulled.received.is_empty() && pulled.entry.is_none());
}

#[test]
fn pulls_a_branch_while_in_another() {
    let (bench, bruno, _server) = together();
    bench.sandbox.git(&["switch", "-qc", "x"]);
    bench.sandbox.write("a.txt", "no meio de algo\n");
    bench.stage(&["a.txt"]).unwrap();
    bruno_sends(&bruno, "b.txt", "um\n");
    bench.engine.fetch(&quiet()).unwrap();
    bench.goes_back_and_forth(|engine| {
        let pulled = engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
        assert_eq!(pulled.received, [("main".to_owned(), 1)]);
    });
    assert_eq!(subjects(&bench.sandbox, "main"), ["Bruno: b.txt", "Um"]);
    assert_eq!(current(&bench), "x");
    assert_eq!(bench.sandbox.read("a.txt"), "no meio de algo\n");
    assert!(!bench.sandbox.path().join("b.txt").exists());
}

#[test]
fn a_branch_with_commits_of_its_own_needs_to_be_checked_out() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bench.sandbox.git(&["switch", "-qc", "x"]);
    bruno_sends(&bruno, "b.txt", "um\n");
    let error = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap_err();
    assert_eq!(error.code(), "diverged");
    assert_eq!(subjects(&bench.sandbox, "main"), ["Meu", "Um"]);
}

#[test]
fn a_branch_open_in_another_folder_stays() {
    let (bench, bruno, _server) = together();
    bench.sandbox.git(&["switch", "-qc", "x"]);
    let folder = tempfile::tempdir().unwrap();
    let other = folder.path().join("outra");
    bench.sandbox.git(&["worktree", "add", "-q", other.to_str().unwrap(), "main"]);
    bruno_sends(&bruno, "b.txt", "um\n");
    let error = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap_err();
    assert_eq!(error.code(), "branch-elsewhere");
    assert_eq!(subjects(&bench.sandbox, "main"), ["Um"]);
}

#[test]
fn both_sides_can_be_joined_with_a_merge() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bruno_sends(&bruno, "b.txt", "um\n");
    bench.engine.fetch(&quiet()).unwrap();
    bench.sandbox.write("c.txt", "alterado\n");
    bench.goes_back_and_forth(|engine| {
        engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
    });
    assert_eq!(bench.sandbox.git(&["show", "-s", "--format=%P"]).split_whitespace().count(), 2);
    let message = bench.sandbox.git(&["show", "-s", "--format=%B"]);
    assert_eq!(message.trim(), "Merge remote-tracking branch 'origin/main'");
    // Who wants the commits in the message gets each one once.
    bench.engine.undo().unwrap().unwrap();
    bench.sandbox.git(&["config", "merge.log", "true"]);
    bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
    let message = bench.sandbox.git(&["show", "-s", "--format=%B"]);
    assert_eq!(message.matches("Bruno: b.txt").count(), 1, "{message}");
    assert_eq!(bench.sandbox.read("b.txt"), "um\n");
    assert_eq!(bench.sandbox.read("c.txt"), "alterado\n");
}

#[test]
fn a_merge_needs_nothing_prepared() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bruno_sends(&bruno, "b.txt", "um\n");
    bench.sandbox.write("c.txt", "alterado\n");
    bench.stage(&["c.txt"]).unwrap();
    let error = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap_err();
    assert_eq!(error.code(), "staged-left");
    assert_eq!(subjects(&bench.sandbox, "main"), ["Meu", "Um"]);
}

#[test]
fn my_commits_can_go_on_top_with_what_is_not_committed() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bruno_sends(&bruno, "b.txt", "um\n");
    bench.engine.fetch(&quiet()).unwrap();
    bench.sandbox.write("c.txt", "preparado\n");
    bench.stage(&["c.txt"]).unwrap();
    bench.sandbox.write("c.txt", "alterado\n");
    bench.sandbox.write("novo.txt", "novo\n");
    bench.goes_back_and_forth(|engine| {
        engine.pull(&quiet(), "main", PullMode::Rebase).unwrap();
    });
    assert_eq!(subjects(&bench.sandbox, "main"), ["Meu", "Bruno: b.txt", "Um"]);
    assert_eq!(bench.sandbox.git(&["show", ":c.txt"]), "preparado\n");
    assert_eq!(bench.sandbox.read("c.txt"), "alterado\n");
    assert_eq!(bench.sandbox.repository.stashes().unwrap(), []);
}

#[test]
fn only_going_forward_joins_nothing() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bruno_sends(&bruno, "b.txt", "um\n");
    let error = bench.engine.pull(&quiet(), "main", PullMode::OnlyForward).unwrap_err();
    assert_eq!(error.code(), "diverged");
    assert_eq!(subjects(&bench.sandbox, "main"), ["Meu", "Um"]);
}

#[test]
fn a_pull_never_writes_over_changes() {
    let (bench, bruno, _server) = together();
    bruno_sends(&bruno, "a.txt", "do Bruno\n");
    bruno_sends(&bruno, "novo.txt", "do Bruno\n");
    bench.sandbox.write("a.txt", "meu\n");
    bench.sandbox.write("novo.txt", "meu\n");
    // Git would write over an ignored one without a word.
    bench.sandbox.write(".git/info/exclude", "novo.txt\n");
    for mode in [PullMode::Merge, PullMode::Rebase] {
        let error = bench.engine.pull(&quiet(), "main", mode).unwrap_err();
        let GitError::ChangesInTheWay(files) = &error else { panic!("{error}") };
        assert_eq!(files, &[PathBuf::from("a.txt"), "novo.txt".into()]);
    }
    assert_eq!(bench.sandbox.read("a.txt"), "meu\n");
    assert_eq!(bench.sandbox.read("novo.txt"), "meu\n");
}

#[test]
fn a_merge_stops_at_the_conflicts() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("a.txt", "meu\n", "Meu");
    bruno_sends(&bruno, "a.txt", "do Bruno\n");
    let pulled = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
    assert_eq!(pulled.conflicts, 1);
    let status = bench.sandbox.repository.status().unwrap();
    assert_eq!((status.conflicts.len(), status.operation.is_some()), (1, true));
    let error = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap_err();
    assert_eq!(error.code(), "operation-left");
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "meu\n");
    assert!(bench.sandbox.repository.status().unwrap().operation.is_none());
}

#[test]
fn a_pull_that_a_hook_stops_says_why() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("b.txt", "meu\n", "Meu");
    bruno_sends(&bruno, "c.txt", "do Bruno\n");
    let hook = bench.sandbox.path().join(".git/hooks/commit-msg");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho 'Falta o ticket.' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let pulled = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap();
    let entry = pulled.entry.unwrap();
    assert_eq!((pulled.conflicts, entry.can_undo), (0, false));
    assert!(entry.notice.unwrap().contains("Falta o ticket."));
}

#[test]
fn a_rebase_with_conflicts_changes_nothing() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("a.txt", "meu\n", "Meu");
    bench.sandbox.commit("c.txt", "um\n", "Outro");
    bruno_sends(&bruno, "a.txt", "do Bruno\n");
    bench.engine.fetch(&quiet()).unwrap();
    bench.sandbox.write("c.txt", "alterado\n");
    let before = bench.everything();
    let error = bench.engine.pull(&quiet(), "main", PullMode::Rebase).unwrap_err();
    assert_eq!(error.code(), "rebase-conflicts");
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("c.txt"), "alterado\n");
}

#[test]
fn pulls_every_branch_that_only_has_to_go_forward() {
    let (bench, bruno, _server) = together();
    for name in ["frente", "minha", "parada"] {
        bench.sandbox.git(&["branch", name]);
        bench.sandbox.git(&["push", "-q", "-u", "origin", name]);
    }
    bench.sandbox.git(&["branch", "so-aqui"]);
    bench.sandbox.git(&["switch", "-q", "minha"]);
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bench.sandbox.git(&["switch", "-q", "main"]);
    bruno_sends(&bruno, "b.txt", "um\n");
    bruno.git(&["push", "-q", "origin", "HEAD:frente", "HEAD:minha"]);
    bench.engine.fetch(&quiet()).unwrap();
    bench.goes_back_and_forth(|engine| {
        let pulled = engine.pull_all(&quiet(), PullMode::Merge).unwrap();
        assert_eq!(pulled.received, [("frente".to_owned(), 1), ("main".to_owned(), 1)]);
        assert_eq!(pulled.left, ["minha"]);
    });
    assert_eq!(subjects(&bench.sandbox, "frente"), ["Bruno: b.txt", "Um"]);
    assert_eq!(subjects(&bench.sandbox, "minha"), ["Meu", "Um"]);
    assert_eq!(bench.sandbox.read("b.txt"), "um\n");
}

#[test]
fn sends_a_new_branch_and_follows_it() {
    let (bench, _bruno, server) = together();
    // Git makes it follow `origin/main`, and what is sent must not go there.
    bench.sandbox.git(&["switch", "-q", "-c", "feature/x", "--track", "origin/main"]);
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bench.sandbox.git(&["switch", "-q", "main"]);
    let sent = bench.engine.push(&quiet(), "feature/x", None).unwrap();
    assert_eq!((sent.remote.as_str(), sent.is_new), ("origin", true));
    let there = |name: &str| {
        let mut git = std::process::Command::new("git");
        let output = git
            .current_dir(server.path())
            .args(["log", "--format=%s", name, "--"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!((there("feature/x").as_str(), there("main").as_str()), ("Meu\nUm\n", "Um\n"));
    let references = bench.sandbox.repository.references().unwrap();
    let branch = references.local.iter().find(|it| it.name == "feature/x").unwrap();
    assert_eq!(branch.upstream.as_deref(), Some("origin/feature/x"));
    let sent = bench.engine.push(&quiet(), "feature/x", None).unwrap();
    assert!(!sent.is_new && sent.had_all);
    bench.sandbox.git(&["switch", "-q", "feature/x"]);
    bench.sandbox.commit("c.txt", "dois\n", "Outro");
    assert!(!bench.engine.push(&quiet(), "feature/x", None).unwrap().had_all);
    // What is on the server does not come back.
    assert!(bench.engine.undo().unwrap().is_none());
}

#[test]
fn a_refused_push_can_be_forced_only_over_what_was_seen() {
    let (bench, bruno, _server) = together();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    bruno_sends(&bruno, "b.txt", "um\n");
    let error = bench.engine.push(&quiet(), "main", None).unwrap_err();
    assert_eq!(error.code(), "push-rejected");
    bench.engine.fetch(&quiet()).unwrap();
    let lost = bench.sandbox.repository.only_on_server("main").unwrap();
    let names: Vec<_> = lost.commits.iter().map(|it| it.subject.as_str()).collect();
    assert_eq!((lost.count, names), (1, vec!["Bruno: b.txt"]));
    // Someone sends more after it was seen, and even a fetch does not let it be lost.
    bruno_sends(&bruno, "d.txt", "um\n");
    bench.engine.fetch(&quiet()).unwrap();
    let error = bench.engine.push(&quiet(), "main", Some(&lost.tip)).unwrap_err();
    assert_eq!(error.code(), "lease-broken");
    let lost = bench.sandbox.repository.only_on_server("main").unwrap();
    bench.engine.push(&quiet(), "main", Some(&lost.tip)).unwrap();
    bruno.git(&["fetch", "-q"]);
    assert_eq!(subjects(&bruno, "origin/main"), ["Meu", "Um"]);
}

#[test]
fn tells_what_the_server_said_when_it_refuses() {
    let (bench, _bruno, server) = together();
    let hook = server.path().join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\necho 'A main está protegida'\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    let error = bench.engine.push(&quiet(), "main", None).unwrap_err();
    assert_eq!(error.code(), "push-refused");
    assert!(error.to_string().contains("A main está protegida"), "{error}");
}

#[test]
fn how_to_join_comes_from_the_configuration() {
    let bench = bench();
    let mode = || bench.sandbox.repository.pull_mode("main");
    assert_eq!(mode(), PullMode::Merge);
    bench.sandbox.git(&["config", "pull.rebase", "true"]);
    assert_eq!(mode(), PullMode::Rebase);
    bench.sandbox.git(&["config", "branch.main.rebase", "false"]);
    assert_eq!(mode(), PullMode::Merge);
    // As in Git, it goes before the others.
    bench.sandbox.git(&["config", "pull.ff", "only"]);
    assert_eq!(mode(), PullMode::OnlyForward);
}

#[test]
fn a_quiet_fetch_only_goes_when_it_is_time_and_leaves_no_trace_in_the_journal() {
    let (bench, bruno, _server) = together();
    let minutes = |minutes: u64| std::time::Duration::from_secs(60 * minutes);
    let entries = bench.engine.entries().unwrap().len();
    bruno_sends(&bruno, "b.txt", "um\n");
    assert!(bench.engine.fetch_quietly(&quiet(), minutes(5), &[]).unwrap());
    assert_eq!(bench.sandbox.repository.status().unwrap().behind, 1);
    bruno_sends(&bruno, "c.txt", "um\n");
    assert!(!bench.engine.fetch_quietly(&quiet(), minutes(5), &[]).unwrap());
    assert!(bench.engine.fetch_quietly(&quiet(), minutes(0), &[]).unwrap());
    assert_eq!(bench.sandbox.repository.status().unwrap().behind, 2);
    assert_eq!(bench.engine.entries().unwrap().len(), entries);
}

#[test]
fn a_quiet_fetch_without_a_server_does_nothing() {
    let bench = bench();
    assert!(!bench.engine.fetch_quietly(&quiet(), std::time::Duration::ZERO, &[]).unwrap());
}

#[test]
fn a_quiet_fetch_goes_on_after_a_failure_and_leaves_out_who_refused() {
    let (bench, bruno, _server) = together();
    bench.sandbox.git(&["remote", "add", "casa", "/nao/existe"]);
    bruno_sends(&bruno, "b.txt", "um\n");
    let zero = std::time::Duration::ZERO;
    let error = bench.engine.fetch_quietly(&quiet(), zero, &[]).unwrap_err();
    let GitError::Servers(failures) = error else { panic!("{error}") };
    let failures: Vec<_> = failures.iter().map(|(name, why)| (name.as_str(), why.code())).collect();
    assert_eq!(failures, [("casa", "repository-missing")]);
    assert_eq!(bench.sandbox.repository.status().unwrap().behind, 1);
    let casa = "casa".to_owned();
    assert!(bench.engine.fetch_quietly(&quiet(), zero, std::slice::from_ref(&casa)).unwrap());
    assert!(!bench.engine.fetch_quietly(&quiet(), zero, &[casa, "origin".into()]).unwrap());
}

#[test]
fn a_fetch_that_failed_does_not_count() {
    let (bench, _bruno, server) = together();
    drop(server);
    bench.sandbox.git(&["remote", "add", "outro", "/nao/existe"]);
    bench.engine.fetch(&quiet()).unwrap_err();
    assert_eq!(bench.sandbox.repository.last_fetch(), None);
}

/// The same, with a fork of Ana, where Git sends what she does.
fn with_fork(key: &str) -> (Bench, Sandbox, [tempfile::TempDir; 2]) {
    let (bench, bruno, server) = together();
    let fork = tempfile::tempdir().unwrap();
    let folder = fork.path().to_str().unwrap();
    bench.sandbox.git(&["init", "-q", "--bare", "--initial-branch=main", folder]);
    bench.sandbox.git(&["remote", "add", "fork", folder]);
    bench.sandbox.git(&["config", key, "fork"]);
    (bench, bruno, [server, fork])
}

fn upstream(bench: &Bench, branch: &str) -> Option<String> {
    let references = bench.sandbox.repository.references().unwrap();
    references.local.into_iter().find(|it| it.name == branch).unwrap().upstream
}

#[test]
fn sends_to_the_fork_that_git_would_send_to() {
    for key in ["remote.pushDefault", "branch.main.pushRemote"] {
        let (bench, _bruno, _servers) = with_fork(key);
        bench.sandbox.commit("c.txt", "um\n", "Meu");
        let sent = bench.engine.push(&quiet(), "main", None).unwrap();
        assert_eq!((sent.remote.as_str(), sent.is_new, sent.had_all), ("fork", true, false));
        assert_eq!(subjects(&bench.sandbox, "fork/main"), ["Meu", "Um"], "{key}");
        bench.engine.fetch(&quiet()).unwrap();
        assert_eq!(subjects(&bench.sandbox, "origin/main"), ["Um"], "{key}");
        // It is still from the project that it receives.
        assert_eq!(upstream(&bench, "main").as_deref(), Some("origin/main"));
        let sent = bench.engine.push(&quiet(), "main", None).unwrap();
        assert!(!sent.is_new && sent.had_all);
    }
    let (bench, _bruno, _servers) = with_fork("remote.pushDefault");
    bench.sandbox.git(&["switch", "-q", "-c", "x"]);
    bench.engine.push(&quiet(), "x", None).unwrap();
    assert_eq!(upstream(&bench, "x").as_deref(), Some("fork/x"));
    bench.sandbox.git(&["switch", "-q", "-c", "y", "--track", "origin/main"]);
    bench.engine.push(&quiet(), "y", None).unwrap();
    assert_eq!(upstream(&bench, "y").as_deref(), Some("origin/main"));
}

#[test]
fn a_fork_that_refuses_is_the_one_that_is_looked_at() {
    let (bench, _bruno, [_server, fork]) = with_fork("remote.pushDefault");
    bench.engine.push(&quiet(), "main", None).unwrap();
    let carla = Sandbox::colleague(fork.path());
    bruno_sends(&carla, "b.txt", "um\n");
    bench.sandbox.commit("c.txt", "um\n", "Meu");
    let error = bench.engine.push(&quiet(), "main", None).unwrap_err();
    assert_eq!(error.code(), "push-rejected");
    let there = bench.sandbox.repository.destination("main").unwrap();
    assert_eq!((there.remote.as_str(), there.is_gone), ("fork", false));
    bench.engine.fetch_from(&quiet(), &there.remote).unwrap();
    let lost = bench.sandbox.repository.only_on_server("main").unwrap();
    assert_eq!((lost.count, lost.commits[0].subject.as_str()), (1, "Bruno: b.txt"));

    let pulled = bench.engine.pull_before_push(&quiet(), "main", PullMode::Merge).unwrap();
    assert_eq!(pulled.received, [("main".to_owned(), 1)]);
    bench.engine.undo().unwrap().unwrap();
    bench.engine.push(&quiet(), "main", Some(&lost.tip)).unwrap();
    assert_eq!(subjects(&bench.sandbox, "fork/main"), ["Meu", "Um"]);
}

/// A copy of a server that had nothing, and what Bruno sent there after it.
fn before_the_first_commit() -> (Bench, Sandbox, tempfile::TempDir) {
    let bench = bench();
    let server = tempfile::tempdir().unwrap();
    let folder = server.path().to_str().unwrap();
    bench.sandbox.git(&["init", "-q", "--bare", "--initial-branch=main", folder]);
    bench.sandbox.git(&["remote", "add", "origin", folder]);
    bench.sandbox.git(&["config", "branch.main.remote", "origin"]);
    bench.sandbox.git(&["config", "branch.main.merge", "refs/heads/main"]);
    let bruno = Sandbox::new();
    bruno.git(&["remote", "add", "origin", folder]);
    bruno_sends(&bruno, "b.txt", "um\n");
    (bench, bruno, server)
}

#[test]
fn the_first_commits_can_come_from_the_server() {
    let (bench, _bruno, _server) = before_the_first_commit();
    let error = bench.engine.push(&quiet(), "main", None).unwrap_err();
    assert_eq!(error.code(), "nothing-to-send");
    bench.engine.fetch(&quiet()).unwrap();
    bench.sandbox.write("meu.txt", "meu\n");
    bench.stage(&["meu.txt"]).unwrap();
    bench.goes_back_and_forth(|engine| {
        let pulled = engine.pull(&quiet(), "main", PullMode::Rebase).unwrap();
        assert_eq!(pulled.received, [("main".to_owned(), 1)]);
    });
    assert_eq!(bench.sandbox.read("b.txt"), "um\n");
    let status = bench.sandbox.repository.status().unwrap();
    assert_eq!((status.has_commits, status.staged.len()), (true, 1));

    let (bench, _bruno, _server) = before_the_first_commit();
    let pulled = bench.engine.pull_all(&quiet(), PullMode::Merge).unwrap();
    assert_eq!(pulled.received, [("main".to_owned(), 1)]);
}

#[test]
fn the_first_commits_do_not_write_over_files() {
    let (bench, _bruno, _server) = before_the_first_commit();
    bench.sandbox.write("b.txt", "meu\n");
    for _ in 0..2 {
        let error = bench.engine.pull(&quiet(), "main", PullMode::Merge).unwrap_err();
        assert_eq!(error.code(), "changes-in-the-way");
        assert_eq!(bench.sandbox.read("b.txt"), "meu\n");
        // And also when Git was told about it.
        bench.stage(&["b.txt"]).unwrap();
    }
}
