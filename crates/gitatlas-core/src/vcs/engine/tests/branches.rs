//! Switching, creating, renaming and deleting branches (Atlas-022).

use super::{super::*, Bench, bench};
use crate::vcs::{
    engine::{Carry, Place},
    git::Network,
};

fn local(name: &str) -> Place {
    Place::Branch(name.to_owned())
}

/// `main` and `outra`, that differ in `a.txt`, `sai.txt` and `pasta/nova.txt`.
fn two_branches() -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Um");
    sandbox.commit("b.txt", "um\n", "Dois");
    sandbox.commit("sai.txt", "um\n", "Três");
    sandbox.git(&["switch", "-qc", "outra"]);
    sandbox.commit("a.txt", "outra\n", "Outra");
    sandbox.commit("pasta/nova.txt", "nova\n", "Nova");
    sandbox.git(&["rm", "-q", "sai.txt"]);
    sandbox.git(&["commit", "-qm", "Sai"]);
    sandbox.git(&["switch", "-q", "main"]);
    bench
}

fn branch(bench: &Bench) -> Option<String> {
    bench.sandbox.repository.status().unwrap().branch
}

fn config(bench: &Bench) -> Vec<u8> {
    bench.sandbox.repository.run(["config", "--get-regexp", "^branch"]).unwrap_or_default()
}

#[test]
fn switches_and_comes_back_with_the_files() {
    let bench = two_branches();
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("outra"), Carry::IfItFits).unwrap();
    });
    assert_eq!(branch(&bench).as_deref(), Some("outra"));
    assert_eq!(bench.sandbox.read("a.txt"), "outra\n");
    assert_eq!(bench.sandbox.read("pasta/nova.txt"), "nova\n");
    assert!(!bench.sandbox.path().join("sai.txt").exists());
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "um\n");
    assert_eq!(bench.sandbox.read("sai.txt"), "um\n");
    // Git keeps no empty folder, and neither does going back.
    assert!(!bench.sandbox.path().join("pasta").exists());
}

#[test]
fn switching_back_never_loses_what_was_written_after() {
    let bench = two_branches();
    bench.engine.switch(&local("outra"), Carry::IfItFits).unwrap();
    bench.sandbox.write("a.txt", "escrito depois\n");
    assert_eq!(bench.engine.undo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.sandbox.read("a.txt"), "escrito depois\n");
    bench.sandbox.write("a.txt", "outra\n");
    bench.sandbox.write("sai.txt", "outro com este nome\n");
    assert_eq!(bench.engine.undo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.sandbox.read("sai.txt"), "outro com este nome\n");
}

#[test]
fn changes_that_fit_go_along() {
    let bench = two_branches();
    bench.sandbox.write("b.txt", "preparado\n");
    bench.stage(&["b.txt"]).unwrap();
    bench.sandbox.write("b.txt", "alterado\n");
    bench.sandbox.write("novo.txt", "novo\n");
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("outra"), Carry::IfItFits).unwrap();
    });
    assert_eq!(bench.sandbox.read("b.txt"), "alterado\n");
    assert_eq!(bench.sandbox.git(&["show", ":b.txt"]), "preparado\n");
}

#[test]
fn changes_in_the_way_stop_it_and_can_be_put_away() {
    let bench = two_branches();
    bench.sandbox.write("a.txt", "alterado\n");
    bench.sandbox.write("novo.txt", "novo\n");
    let error = bench.engine.switch(&local("outra"), Carry::IfItFits).unwrap_err();
    let GitError::ChangesInTheWay(files) = &error else { panic!("{error}") };
    assert_eq!(files, &[PathBuf::from("a.txt")]);
    assert_eq!(branch(&bench).as_deref(), Some("main"));
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("outra"), Carry::PutAway).unwrap();
    });
    assert_eq!(bench.sandbox.repository.status().unwrap().changed_files(), 0);
    assert_eq!(bench.sandbox.repository.stashes().unwrap().len(), 1);
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "alterado\n");
    assert_eq!(bench.sandbox.read("novo.txt"), "novo\n");
}

#[test]
fn changes_in_the_way_can_be_joined() {
    let bench = two_branches();
    let lines = |second: &str, last: &str| format!("1\n{second}\n3\n4\n5\n6\n7\n{last}\n");
    bench.sandbox.commit("c.txt", &lines("2", "8"), "Linhas");
    bench.sandbox.git(&["switch", "-qc", "linhas"]);
    bench.sandbox.commit("c.txt", &lines("deles", "8"), "Deles");
    bench.sandbox.git(&["switch", "-q", "main"]);
    bench.sandbox.write("c.txt", &lines("2", "meu"));
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("linhas"), Carry::Join).unwrap();
    });
    assert_eq!(bench.sandbox.read("c.txt"), lines("deles", "meu"));
    assert_eq!(bench.sandbox.repository.stashes().unwrap(), []);
}

#[test]
fn joining_with_conflicts_keeps_the_changes_put_away() {
    let bench = two_branches();
    bench.sandbox.write("a.txt", "alterado\n");
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("outra"), Carry::Join).unwrap();
    });
    let status = bench.sandbox.repository.status().unwrap();
    assert_eq!((status.branch.as_deref(), status.conflicts.len()), (Some("outra"), 1));
    assert_eq!(bench.sandbox.repository.stashes().unwrap().len(), 1);
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "alterado\n");
}

#[test]
fn a_file_that_git_does_not_know_is_never_written_over() {
    let bench = two_branches();
    bench.sandbox.write(".gitignore", "pasta/\n");
    bench.sandbox.write("pasta/nova.txt", "minha\n");
    for carry in [Carry::IfItFits, Carry::PutAway, Carry::Join] {
        assert!(bench.engine.switch(&local("outra"), carry).is_err(), "{carry:?}");
        assert_eq!(bench.sandbox.read("pasta/nova.txt"), "minha\n");
        assert_eq!(branch(&bench).as_deref(), Some("main"));
        assert_eq!(bench.sandbox.repository.stashes().unwrap(), []);
    }
}

#[test]
fn switches_to_a_remote_branch_and_to_a_commit() {
    let bench = two_branches();
    let _server = bench.sandbox.with_server();
    bench.sandbox.git(&["push", "-q", "origin", "outra"]);
    bench.sandbox.git(&["branch", "-qD", "outra"]);
    let remote = Place::Remote { remote: "origin".into(), name: "outra".into() };
    let before = config(&bench);
    bench.goes_back_and_forth(|engine| {
        engine.switch(&remote, Carry::IfItFits).unwrap();
    });
    let references = bench.sandbox.repository.references().unwrap();
    assert_eq!(references.current().unwrap().upstream.as_deref(), Some("origin/outra"));
    bench.engine.undo().unwrap();
    assert_eq!(config(&bench), before);
    bench.engine.redo().unwrap();
    // The branch is here now, so it only goes there.
    bench.engine.switch(&local("main"), Carry::IfItFits).unwrap();
    bench.engine.switch(&remote, Carry::IfItFits).unwrap();
    assert_eq!(branch(&bench).as_deref(), Some("outra"));
    let first = bench.sandbox.git(&["rev-parse", "main~2"]).trim().to_owned();
    bench.goes_back_and_forth(|engine| {
        engine.switch(&Place::Commit(first.clone()), Carry::IfItFits).unwrap();
    });
    assert_eq!(branch(&bench), None);
}

#[test]
fn creates_a_branch_here_or_from_another_place() {
    let bench = two_branches();
    bench.sandbox.write("b.txt", "alterado\n");
    bench.goes_back_and_forth(|engine| {
        engine.create_branch("feature/x", None, true, Carry::IfItFits).unwrap();
    });
    assert_eq!(branch(&bench).as_deref(), Some("feature/x"));
    bench.goes_back_and_forth(|engine| {
        engine.create_branch("daqui", Some("outra"), true, Carry::IfItFits).unwrap();
    });
    assert_eq!(bench.sandbox.read("a.txt"), "outra\n");
    bench.goes_back_and_forth(|engine| {
        engine.create_branch("quieta", Some("main"), false, Carry::IfItFits).unwrap();
    });
    assert_eq!(branch(&bench).as_deref(), Some("daqui"));
    let code = |name: &str| {
        let error = bench.engine.create_branch(name, None, true, Carry::IfItFits).unwrap_err();
        error.code()
    };
    assert_eq!(code("main"), "branch-exists");
    assert_eq!(code("com espaço"), "bad-branch-name");
    assert_eq!(code("-x"), "bad-branch-name");
}

#[test]
fn renames_and_deletes_with_what_they_follow() {
    let bench = two_branches();
    let _server = bench.sandbox.with_server();
    bench.sandbox.git(&["push", "-q", "-u", "origin", "outra"]);
    bench.sandbox.git(&["config", "branch.outra.rebase", "true"]);
    let before = config(&bench);
    bench.goes_back_and_forth(|engine| {
        engine.rename_branch("main", "principal").unwrap();
    });
    assert_eq!(branch(&bench).as_deref(), Some("principal"));
    bench.engine.undo().unwrap();
    // One name becomes the folder of the other.
    bench.goes_back_and_forth(|engine| {
        engine.rename_branch("outra", "outra/mais").unwrap();
    });
    bench.engine.undo().unwrap();
    bench.goes_back_and_forth(|engine| {
        engine.delete_branch("outra").unwrap();
    });
    bench.engine.undo().unwrap();
    let sorted = |text: Vec<u8>| {
        let text = String::from_utf8(text).unwrap();
        let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
        lines.sort();
        lines
    };
    assert_eq!(sorted(config(&bench)), sorted(before));
    assert_eq!(bench.engine.delete_branch("main").unwrap_err().code(), "branch-in-use");
}

#[test]
fn tells_what_only_a_branch_has() {
    let bench = two_branches();
    let repository = &bench.sandbox.repository;
    assert_eq!(repository.only_in_branch("outra").unwrap(), 3);
    assert_eq!(repository.only_in_branch("main").unwrap(), 0);
    bench.sandbox.git(&["branch", "copia", "outra~1"]);
    assert_eq!(repository.only_in_branch("outra").unwrap(), 1);
}

#[test]
fn deletes_a_branch_of_the_server() {
    let bench = two_branches();
    let _server = bench.sandbox.with_server();
    bench.sandbox.git(&["push", "-q", "-u", "origin", "outra"]);
    bench.engine.delete_remote_branch(&Network::silent(), "origin", "outra").unwrap();
    assert_eq!(bench.sandbox.git(&["ls-remote", "origin", "outra"]), "");
    let references = bench.sandbox.repository.references().unwrap();
    assert!(references.remote.iter().all(|branch| branch.name != "outra"));
    assert!(references.local.iter().any(|it| it.name == "outra" && it.upstream_gone));
    bench.engine.delete_remote_branch(&Network::silent(), "origin", "outra").unwrap();
}

/// `main` has the file `p`, and `pasta` a folder in its place.
fn file_and_folder() -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("p", "um\n", "Arquivo");
    sandbox.git(&["switch", "-qc", "pasta"]);
    sandbox.git(&["rm", "-q", "p"]);
    sandbox.commit("p/q", "um\n", "Pasta");
    sandbox.git(&["switch", "-q", "main"]);
    bench
}

#[test]
fn a_file_becomes_a_folder_and_comes_back() {
    let bench = file_and_folder();
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("pasta"), Carry::IfItFits).unwrap();
    });
    assert_eq!(bench.sandbox.read("p/q"), "um\n");
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("main"), Carry::IfItFits).unwrap();
    });
    assert_eq!(bench.sandbox.read("p"), "um\n");
}

#[test]
fn a_changed_file_where_a_folder_comes_is_put_away() {
    let bench = file_and_folder();
    bench.sandbox.write("p", "trabalho de horas\n");
    let error = bench.engine.switch(&local("pasta"), Carry::IfItFits).unwrap_err();
    assert_eq!(error.code(), "changes-in-the-way");
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("pasta"), Carry::PutAway).unwrap();
    });
    assert_eq!(bench.sandbox.read("p/q"), "um\n");
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("p"), "trabalho de horas\n");
}

#[test]
fn a_new_file_where_a_folder_comes_is_put_away() {
    let bench = file_and_folder();
    bench.sandbox.git(&["rm", "-q", "p"]);
    bench.sandbox.git(&["commit", "-qm", "Sem p"]);
    bench.sandbox.write("p", "novo\n");
    for carry in [Carry::IfItFits, Carry::Join] {
        let error = bench.engine.switch(&local("pasta"), carry).unwrap_err();
        let GitError::ChangesInTheWay(files) = &error else { panic!("{error}") };
        assert_eq!(files, &[PathBuf::from("p")]);
    }
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("pasta"), Carry::PutAway).unwrap();
    });
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("p"), "novo\n");
}

#[test]
fn new_files_in_a_folder_where_a_file_comes_are_put_away() {
    let bench = file_and_folder();
    bench.sandbox.git(&["switch", "-q", "pasta"]);
    bench.sandbox.write("p/novo", "novo\n");
    let error = bench.engine.switch(&local("main"), Carry::IfItFits).unwrap_err();
    let GitError::ChangesInTheWay(files) = &error else { panic!("{error}") };
    assert_eq!(files, &[PathBuf::from("p/novo")]);
    bench.goes_back_and_forth(|engine| {
        engine.switch(&local("main"), Carry::PutAway).unwrap();
    });
    assert_eq!(bench.sandbox.read("p"), "um\n");
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("p/novo"), "novo\n");
    // What Git ignores stays out of the stash, so it would be lost.
    bench.sandbox.write(".git/info/exclude", "novo\n");
    let error = bench.engine.switch(&local("main"), Carry::PutAway).unwrap_err();
    assert_eq!(error.code(), "changes-in-the-way");
    assert_eq!(bench.sandbox.read("p/novo"), "novo\n");
}

#[test]
fn going_back_sees_what_was_written_in_the_new_folder() {
    let bench = file_and_folder();
    bench.engine.switch(&local("pasta"), Carry::IfItFits).unwrap();
    bench.sandbox.write("p/novo", "depois\n");
    assert_eq!(bench.engine.undo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.sandbox.read("p/novo"), "depois\n");
    fs::remove_file(bench.sandbox.path().join("p/novo")).unwrap();
    bench.engine.undo().unwrap().unwrap();
    // And a file where the folder has to come back.
    fs::remove_file(bench.sandbox.path().join("p")).unwrap();
    bench.sandbox.git(&["rm", "-q", "--cached", "p"]);
    bench.sandbox.git(&["commit", "-qm", "Sem p"]);
    bench.engine.switch(&local("pasta"), Carry::IfItFits).unwrap();
    bench.engine.undo().unwrap().unwrap();
    bench.sandbox.write("p", "depois\n");
    assert_eq!(bench.engine.redo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.sandbox.read("p"), "depois\n");
}

#[test]
fn a_repository_without_commits_only_changes_the_branch() {
    let bench = bench();
    let create = |name, switch| bench.engine.create_branch(name, None, switch, Carry::IfItFits);
    assert_eq!(create("nova", false).unwrap_err().code(), "no-commits");
    create("nova", true).unwrap();
    assert_eq!(branch(&bench).as_deref(), Some("nova"));
}
