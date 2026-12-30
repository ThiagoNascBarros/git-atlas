//! Finishing a feature, a release and a hotfix (Atlas-028).

use super::{super::*, Bench, bench};
use crate::vcs::git::{Flow, References};

/// `develop` has one commit more than `main`, and `branch` has one more than `develop`. The user is
/// at `branch`.
fn started(branch: &str) -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "base\n", "Base");
    sandbox.commit("meu.txt", "um\n", "Meu");
    sandbox.git(&["switch", "-qc", "develop"]);
    sandbox.commit("b.txt", "develop\n", "Desenvolve");
    sandbox.git(&["switch", "-qc", branch]);
    sandbox.commit("c.txt", "novo\n", "Novo");
    bench
}

fn finish(bench: &Bench, branch: &str, delete: bool) -> Result<Entry, GitError> {
    let plan = bench.sandbox.repository.finish_plan(branch)?;
    bench.engine.finish_flow(&plan, delete)
}

fn references(bench: &Bench) -> References {
    bench.sandbox.repository.references().unwrap()
}

fn log(bench: &Bench, revision: &str, format: &str) -> String {
    let format = format!("--format={format}");
    bench.sandbox.git(&["log", "-1", &format, revision]).trim().to_owned()
}

fn commit_of(bench: &Bench, revision: &str) -> String {
    let revision = format!("{revision}^{{commit}}");
    bench.sandbox.git(&["rev-parse", &revision]).trim().to_owned()
}

#[test]
fn finishes_a_feature() {
    let bench = started("feature/Atlas-001");
    bench.sandbox.write("meu.txt", "alterado\n");
    let main = commit_of(&bench, "main");
    bench.goes_back_and_forth(|_| {
        let entry = finish(&bench, "feature/Atlas-001", true).unwrap();
        assert_eq!((entry.label.as_str(), entry.can_undo), ("Concluir feature/Atlas-001", true));
    });
    let after = references(&bench);
    assert_eq!(after.current().unwrap().name, "develop");
    assert_eq!((after.local.len(), after.tags.len()), (2, 0));
    assert_eq!(log(&bench, "develop", "%s"), "Merge branch 'feature/Atlas-001' into develop");
    assert_eq!(commit_of(&bench, "main"), main);
    assert_eq!(bench.sandbox.read("meu.txt"), "alterado\n");
}

#[test]
fn finishes_a_release_with_its_tag_and_goes_back_to_develop() {
    let bench = started("release/0.4.0");
    bench.goes_back_and_forth(|_| {
        finish(&bench, "release/0.4.0", true).unwrap();
    });
    let after = references(&bench);
    assert_eq!(after.current().unwrap().name, "develop");
    assert_eq!(after.tags[0].name, "v0.4.0");
    assert_eq!(commit_of(&bench, "v0.4.0"), commit_of(&bench, "main"));
    assert_eq!(log(&bench, "main", "%s"), "Merge branch 'release/0.4.0'");
    assert_eq!(log(&bench, "develop", "%s"), "Merge tag 'v0.4.0' into develop");
    assert_eq!(bench.sandbox.git(&["cat-file", "-t", "v0.4.0"]).trim(), "tag");
    assert!(after.local.iter().all(|it| it.name != "release/0.4.0"));
}

#[test]
fn stops_at_develop_with_conflicts_and_keeps_the_branch() {
    let bench = started("release/0.4.0");
    let sandbox = &bench.sandbox;
    sandbox.git(&["switch", "-q", "develop"]);
    sandbox.commit("c.txt", "outro\n", "Outro");
    sandbox.git(&["switch", "-q", "release/0.4.0"]);
    let before = bench.everything();
    let plan = sandbox.repository.finish_plan("release/0.4.0").unwrap();
    if let Some(files) = &plan.receivers[1].conflicts {
        assert_eq!(files, &[PathBuf::from("c.txt")]);
    }
    let entry = bench.engine.finish_flow(&plan, true).unwrap();
    assert!(!entry.can_undo);
    assert!(entry.notice.unwrap().contains("A branch release/0.4.0 continua."));
    assert_eq!(references(&bench).tags[0].name, "v0.4.0");
    sandbox.write("c.txt", "os dois\n");
    bench.stage(&["c.txt"]).unwrap();
    bench.engine.continue_operation(None).unwrap();
    assert_eq!(log(&bench, "develop", "%s"), "Merge tag 'v0.4.0' into develop");
    assert_eq!(references(&bench).local.len(), 3);
    // All of it is one thing to undo, tag and `main` included.
    assert_eq!(bench.engine.undo().unwrap().unwrap().label, "Concluir release/0.4.0");
    assert_eq!(bench.everything(), before);
}

#[test]
fn aborting_what_stopped_takes_everything_back() {
    let bench = started("release/0.4.0");
    let sandbox = &bench.sandbox;
    sandbox.git(&["switch", "-q", "develop"]);
    sandbox.commit("c.txt", "outro\n", "Outro");
    sandbox.git(&["switch", "-q", "release/0.4.0"]);
    sandbox.write("meu.txt", "alterado\n");
    let before = bench.everything();
    finish(&bench, "release/0.4.0", true).unwrap();
    // What someone else does meanwhile is not lost.
    sandbox.git(&["branch", "de-fora", "main~1"]);
    bench.engine.cancel_operation().unwrap();
    sandbox.git(&["branch", "-D", "de-fora"]);
    assert_eq!(bench.everything(), before);
    assert_eq!(sandbox.read("meu.txt"), "alterado\n");
}

#[test]
fn does_nothing_when_main_would_have_conflicts() {
    let bench = started("hotfix/0.3.1");
    let sandbox = &bench.sandbox;
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("c.txt", "outro\n", "Outro");
    let before = bench.everything();
    let error = finish(&bench, "hotfix/0.3.1", true).unwrap_err();
    assert_eq!(error.code(), "flow-conflicts");
    assert!(error.to_string().contains("Mescle main em hotfix/0.3.1"), "{error}");
    assert_eq!(bench.everything(), before);
}

#[test]
fn first_brings_what_the_server_has() {
    let bench = started("release/0.4.0");
    let sandbox = &bench.sandbox;
    let _server = sandbox.with_server();
    sandbox.git(&["push", "-q", "-u", "origin", "develop"]);
    // Someone sent one more commit to `main`, and `develop` is only on the server.
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("d.txt", "deles\n", "Deles");
    sandbox.git(&["push", "-q", "origin", "main"]);
    let there = commit_of(&bench, "main");
    sandbox.git(&["reset", "-q", "--hard", "HEAD~1"]);
    sandbox.git(&["switch", "-q", "release/0.4.0"]);
    sandbox.git(&["branch", "-q", "-D", "develop"]);
    bench.goes_back_and_forth(|_| {
        finish(&bench, "release/0.4.0", true).unwrap();
    });
    assert_eq!(log(&bench, "main", "%P").split(' ').next(), Some(there.as_str()));
    let after = references(&bench);
    assert_eq!(after.current().unwrap().upstream.as_deref(), Some("origin/develop"));

    let names = ["main", "develop"].map(str::to_owned);
    bench.engine.push_flow(&Network::silent(), "origin", &names, Some("v0.4.0")).unwrap();
    let sent = sandbox.git(&["ls-remote", "origin"]);
    assert!(sent.contains(&commit_of(&bench, "develop")) && sent.contains("refs/tags/v0.4.0"));
}

#[test]
fn refuses_what_has_to_be_solved_before() {
    let bench = started("release/0.4.0");
    let sandbox = &bench.sandbox;
    let code = |branch: &str| finish(&bench, branch, true).unwrap_err().code();
    assert_eq!(code("develop"), "not-flow");
    sandbox.git(&["branch", "feature/vazia", "develop"]);
    assert_eq!(code("feature/vazia"), "nothing-to-merge");
    sandbox.git(&["tag", "v0.4.0"]);
    assert_eq!(code("release/0.4.0"), "tag-exists");
    sandbox.git(&["tag", "-d", "v0.4.0"]);
    sandbox.write("c.txt", "alterado\n");
    assert_eq!(code("release/0.4.0"), "changes-in-the-way");
    sandbox.git(&["checkout", "-q", "--", "c.txt"]);
    sandbox.write("meu.txt", "alterado\n");
    sandbox.git(&["add", "meu.txt"]);
    assert_eq!(code("release/0.4.0"), "staged-left");
    sandbox.git(&["reset", "-q", "--hard"]);
    let _server = sandbox.with_server();
    sandbox.git(&["push", "-q", "-u", "origin", "develop:develop"]);
    sandbox.git(&["switch", "-q", "develop"]);
    sandbox.git(&["commit", "-q", "--amend", "-m", "Outra história"]);
    assert_eq!(code("release/0.4.0"), "branches-apart");
    sandbox.git(&["switch", "-q", "release/0.4.0"]);
    sandbox.git(&["branch", "-q", "-D", "develop"]);
    sandbox.git(&["update-ref", "-d", "refs/remotes/origin/develop"]);
    assert_eq!(code("release/0.4.0"), "branch-missing");
}

#[test]
fn changes_the_names_and_takes_them_back() {
    let bench = started("tarefa/x");
    let flow = || references(&bench).flow;
    let names = Flow { feature: "tarefa/".into(), tag: String::new(), ..Flow::default() };
    bench.engine.set_flow(&names).unwrap();
    assert_eq!(flow(), names);
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(flow(), Flow::default());
    bench.engine.redo().unwrap().unwrap();
    assert_eq!(flow(), names);
    for bad in [
        Flow { feature: String::new(), ..names.clone() },
        Flow { feature: "release/".into(), ..names.clone() },
        Flow { develop: "main".into(), ..names.clone() },
        Flow { tag: "com espaço ".into(), ..names.clone() },
    ] {
        assert_eq!(bench.engine.set_flow(&bad).unwrap_err().code(), "bad-flow");
    }
}
