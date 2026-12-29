//! The servers of a repository (Atlas-032).

use super::{super::*, Bench, bench};
use crate::vcs::git::{Network, Remote, testing::Sandbox};

fn remote(name: &str, fetch: &str, push: Option<&str>) -> Remote {
    Remote { name: name.into(), fetch: fetch.into(), push: push.map(Into::into) }
}

/// A repository that is on a server, with a branch that follows the one there.
fn followed() -> (Bench, tempfile::TempDir) {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let server = bench.sandbox.with_server();
    (bench, server)
}

fn upstream(bench: &Bench) -> String {
    let format = "--format=%(upstream)";
    bench.sandbox.git(&["for-each-ref", format, "refs/heads/main"]).trim().to_owned()
}

/// What `goes_back_and_forth` does not see.
fn configuration(bench: &Bench) -> String {
    let mut lines: Vec<_> = Vec::new();
    let output = bench.sandbox.git(&["config", "--local", "--list"]);
    lines.extend(output.lines().filter(|it| it.starts_with("remote.") || it.starts_with("fetch.")));
    lines.sort_unstable();
    lines.join("\n")
}

#[test]
fn adds_a_server_and_goes_back() {
    let (bench, _server) = followed();
    let before = configuration(&bench);
    let new = remote("casa.minha", "git@github.com:ana/loja.git", Some("/srv/loja.git"));
    bench.engine.add_remote(&new).unwrap();
    assert_eq!(bench.sandbox.repository.remotes().unwrap()[1], new);
    let after = configuration(&bench);
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(configuration(&bench), before);
    bench.engine.redo().unwrap().unwrap();
    assert_eq!(configuration(&bench), after);
    let error = bench.engine.add_remote(&new).unwrap_err();
    assert_eq!(error.code(), "remote-exists");
}

#[test]
fn refuses_names_and_addresses_that_do_not_work() {
    let bench = bench();
    for name in ["", "a b", "-x", "a..b"] {
        let error = bench.engine.add_remote(&remote(name, "/x", None)).unwrap_err();
        assert_eq!(error.code(), "bad-remote-name", "{name}");
    }
    let run = remote("x", "ext::sh -c id", None);
    assert_eq!(bench.engine.add_remote(&run).unwrap_err().code(), "bad-address");
    let push = remote("x", "/x", Some("--upload-pack=x"));
    assert_eq!(bench.engine.add_remote(&push).unwrap_err().code(), "bad-address");
    assert!(bench.sandbox.repository.remotes().unwrap().is_empty());
}

#[test]
fn a_new_name_takes_the_branches_along_and_comes_back() {
    let (bench, server) = followed();
    let address = server.path().to_string_lossy().into_owned();
    let before = configuration(&bench);
    bench.goes_back_and_forth(|engine| {
        engine.edit_remote("origin", &remote("casa", &address, Some("/srv/x.git"))).unwrap();
    });
    assert_eq!(upstream(&bench), "refs/remotes/casa/main");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(configuration(&bench), before);
    assert_eq!(upstream(&bench), "refs/remotes/origin/main");
    // Without an address of its own to send to, it uses the other one.
    bench.engine.edit_remote("origin", &remote("origin", "/y", Some("/z"))).unwrap();
    bench.engine.edit_remote("origin", &remote("origin", "/y", None)).unwrap();
    assert_eq!(bench.sandbox.repository.remotes().unwrap(), [remote("origin", "/y", None)]);
    bench.engine.add_remote(&remote("outro", "/z", None)).unwrap();
    let error = bench.engine.edit_remote("outro", &remote("origin", "/z", None)).unwrap_err();
    assert_eq!(error.code(), "remote-exists");
}

#[test]
fn a_server_that_leaves_comes_back_with_its_branches() {
    let (bench, _server) = followed();
    let before = configuration(&bench);
    bench.goes_back_and_forth(|engine| {
        engine.remove_remote("origin").unwrap();
    });
    assert_eq!(configuration(&bench), "");
    assert_eq!(bench.sandbox.git(&["for-each-ref", "refs/remotes"]), "");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(configuration(&bench), before);
    assert_eq!(upstream(&bench), "refs/remotes/origin/main");
    bench.engine.fetch(&Network::silent()).unwrap();
}

#[test]
fn undoing_a_new_server_takes_what_came_from_it() {
    let (bench, server) = followed();
    let address = server.path().to_string_lossy().into_owned();
    bench.engine.add_remote(&remote("casa", &address, None)).unwrap();
    bench.engine.fetch_from(&Network::silent(), "casa").unwrap();
    assert!(bench.sandbox.git(&["for-each-ref"]).contains("refs/remotes/casa/main"));
    bench.engine.undo().unwrap().unwrap();
    let left = bench.sandbox.git(&["for-each-ref", "--format=%(refname)", "refs/remotes"]);
    assert_eq!(left.trim(), "refs/remotes/origin/main");
}

#[test]
fn what_someone_fetches_meanwhile_is_not_part_of_the_operation() {
    let (bench, server) = followed();
    let bruno = Sandbox::colleague(server.path());
    bruno.commit("b.txt", "um\n", "Dois");
    bruno.git(&["push", "-q", "origin", "HEAD:main"]);
    let there = || bench.sandbox.git(&["rev-parse", "refs/remotes/origin/main"]);
    let old = there();
    let fetch = |runner: &mut Runner<'_>| {
        bench.sandbox.git(&["fetch", "-q"]);
        runner.run(["branch", "x"]).map(|_| ())
    };
    bench.engine.perform("Criar branch x", &[], fetch).unwrap();
    bench.engine.undo().unwrap().unwrap();
    assert_ne!(there(), old);
}

#[test]
fn a_fetch_forgets_the_branches_that_left_only_when_asked() {
    let (bench, server) = followed();
    let bruno = Sandbox::colleague(server.path());
    let branches = || bench.sandbox.git(&["for-each-ref", "--format=%(refname:short)"]);
    bruno.git(&["push", "-q", "origin", "HEAD:refs/heads/x"]);
    bench.engine.fetch(&Network::silent()).unwrap();
    bruno.git(&["push", "-q", "origin", "--delete", "x"]);
    assert!(!bench.sandbox.repository.forgets_what_left());
    bench.engine.fetch(&Network::silent()).unwrap();
    assert!(branches().contains("origin/x"));
    bench.engine.forget_what_left(true).unwrap();
    assert!(bench.sandbox.repository.forgets_what_left());
    bench.engine.fetch(&Network::silent()).unwrap();
    assert!(!branches().contains("origin/x"));
    bench.engine.undo().unwrap().unwrap();
    assert!(!bench.sandbox.repository.forgets_what_left());
}

#[test]
fn a_password_in_the_address_is_not_in_the_journal_commands() {
    let bench = bench();
    let new = remote("x", "https://ana:segredo@servidor/loja.git", None);
    let entry = bench.engine.add_remote(&new).unwrap();
    let lines: Vec<_> = entry.commands.iter().map(|it| it.line.as_str()).collect();
    let lines = lines.join("\n");
    assert!(lines.contains("https://ana:***@servidor/loja.git"), "{lines}");
    assert!(!lines.contains("segredo"), "{lines}");
}

#[test]
fn tests_a_server_without_changing_anything() {
    let (bench, server) = followed();
    let git = &bench.sandbox.repository;
    let before = bench.everything();
    git.test_remote(&Network::silent(), "origin").unwrap();
    // One without commits also answers.
    let empty = tempfile::tempdir().unwrap();
    let path = empty.path().to_string_lossy().into_owned();
    bench.sandbox.git(&["init", "-q", "--bare", &path]);
    bench.engine.add_remote(&remote("vazio", &path, None)).unwrap();
    git.test_remote(&Network::silent(), "vazio").unwrap();
    drop(server);
    let error = git.test_remote(&Network::silent(), "origin").unwrap_err();
    assert_eq!(error.code(), "repository-missing");
    assert_eq!(bench.everything(), before);
}
