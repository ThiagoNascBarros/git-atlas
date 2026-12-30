//! Joining branches (Atlas-023).

use super::{super::*, Bench, bench};
use crate::vcs::engine::{Joining, MergeWay, Place};

/// `outra` has two commits that `main` does not, over `a.txt` and `b.txt`. `main` has one of its
/// own over `file`. The user is at `main`.
fn apart(file: &str) -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "base\n", "Base");
    sandbox.commit("meu.txt", "um\n", "Meu");
    sandbox.git(&["switch", "-qc", "outra"]);
    sandbox.commit("a.txt", "deles\n", "Deles");
    sandbox.commit("b.txt", "deles\n", "Mais um");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit(file, "nosso\n", "Nosso");
    bench
}

fn joining(way: MergeWay) -> Joining {
    Joining { from: Place::Branch("outra".into()), into: "main".into(), way }
}

fn log(bench: &Bench, format: &str) -> String {
    bench.sandbox.git(&["log", "-1", &format!("--format={format}")]).trim().to_owned()
}

#[test]
fn joins_with_a_commit_that_goes_back_and_forth() {
    let bench = apart("c.txt");
    bench.sandbox.write("meu.txt", "alterado\n");
    bench.goes_back_and_forth(|engine| {
        let entry = engine.merge(&joining(MergeWay::Commit)).unwrap();
        assert_eq!((entry.label.as_str(), entry.can_undo), ("Mesclar outra em main", true));
    });
    assert_eq!(log(&bench, "%s"), "Merge branch 'outra'");
    assert_eq!(log(&bench, "%P").split(' ').count(), 2);
    assert_eq!(bench.sandbox.read("a.txt"), "deles\n");
    assert_eq!(bench.sandbox.read("meu.txt"), "alterado\n");
    let again = bench.engine.merge(&joining(MergeWay::Commit)).unwrap_err();
    assert_eq!(again.code(), "nothing-to-merge");
}

#[test]
fn makes_a_commit_even_when_it_could_just_move() {
    let bench = apart("c.txt");
    bench.sandbox.git(&["reset", "-q", "--hard", "HEAD~1"]);
    bench.engine.merge(&joining(MergeWay::Commit)).unwrap();
    assert_eq!(log(&bench, "%P").split(' ').count(), 2);
}

#[test]
fn joins_in_a_single_commit() {
    let bench = apart("c.txt");
    bench.goes_back_and_forth(|engine| {
        engine.merge(&joining(MergeWay::Squash)).unwrap();
    });
    assert_eq!(log(&bench, "%B"), "Merge branch 'outra' (squash)\n\n* Deles\n* Mais um");
    assert_eq!(log(&bench, "%P").split(' ').count(), 1);
    assert_eq!(bench.sandbox.read("b.txt"), "deles\n");
}

#[test]
fn a_single_commit_keeps_its_message() {
    let bench = apart("c.txt");
    bench.sandbox.git(&["branch", "-f", "outra", "outra~1"]);
    bench.engine.merge(&joining(MergeWay::Squash)).unwrap();
    assert_eq!(log(&bench, "%s"), "Deles");
}

#[test]
fn a_single_commit_never_stops_halfway() {
    let bench = apart("a.txt");
    let before = bench.everything();
    let error = bench.engine.merge(&joining(MergeWay::Squash)).unwrap_err();
    assert_eq!(error.code(), "merge-conflicts");
    assert!(error.to_string().contains("a.txt"), "{error}");
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("a.txt"), "nosso\n");
    assert!(!bench.sandbox.path().join("b.txt").exists());
    assert!(!bench.sandbox.path().join(".git/SQUASH_MSG").exists());
}

#[test]
fn only_moves_forward_when_it_can() {
    let bench = apart("c.txt");
    let error = bench.engine.merge(&joining(MergeWay::OnlyForward)).unwrap_err();
    assert_eq!(error.code(), "cannot-forward");
    bench.sandbox.git(&["reset", "-q", "--hard", "HEAD~1"]);
    // What is ready to commit is not in the way.
    bench.sandbox.write("meu.txt", "preparado\n");
    bench.stage(&["meu.txt"]).unwrap();
    bench.goes_back_and_forth(|engine| {
        engine.merge(&joining(MergeWay::OnlyForward)).unwrap();
    });
    assert_eq!(log(&bench, "%s"), "Mais um");
}

#[test]
fn moves_another_branch_without_leaving_this_one() {
    let bench = apart("c.txt");
    bench.sandbox.git(&["branch", "velha", "outra~1"]);
    let joining = Joining { into: "velha".into(), ..joining(MergeWay::OnlyForward) };
    bench.goes_back_and_forth(|engine| {
        engine.merge(&joining).unwrap();
    });
    let tip = |name| bench.sandbox.git(&["rev-parse", name]);
    assert_eq!(tip("velha"), tip("outra"));
    assert_eq!(bench.sandbox.repository.status().unwrap().branch.as_deref(), Some("main"));
}

#[test]
fn goes_to_the_branch_that_receives() {
    let bench = apart("c.txt");
    bench.sandbox.git(&["switch", "-q", "outra"]);
    bench.goes_back_and_forth(|engine| {
        engine.merge(&joining(MergeWay::Commit)).unwrap();
    });
    assert_eq!(bench.sandbox.repository.status().unwrap().branch.as_deref(), Some("main"));
    assert_eq!(log(&bench, "%s"), "Merge branch 'outra'");
}

#[test]
fn changes_in_the_way_stop_it() {
    let bench = apart("c.txt");
    bench.sandbox.write("a.txt", "alterado\n");
    bench.sandbox.write("b.txt", "novo\n");
    let error = bench.engine.merge(&joining(MergeWay::Commit)).unwrap_err();
    let GitError::ChangesInTheWay(files) = error else { panic!("{error}") };
    assert_eq!(files, [PathBuf::from("a.txt"), "b.txt".into()]);
    bench.sandbox.git(&["checkout", "-q", "a.txt"]);
    fs::remove_file(bench.sandbox.path().join("b.txt")).unwrap();
    bench.sandbox.write("meu.txt", "preparado\n");
    bench.stage(&["meu.txt"]).unwrap();
    let error = bench.engine.merge(&joining(MergeWay::Commit)).unwrap_err();
    assert_eq!(error.code(), "staged-left");
}

#[test]
fn stops_with_conflicts_and_can_be_cancelled() {
    let bench = apart("a.txt");
    bench.sandbox.write("meu.txt", "alterado\n");
    let before = bench.everything();
    let entry = bench.engine.merge(&joining(MergeWay::Commit)).unwrap();
    assert!(!entry.can_undo);
    let status = bench.sandbox.repository.status().unwrap();
    assert_eq!((status.conflicts.len(), status.operation.is_some()), (1, true));
    let error = bench.engine.merge(&joining(MergeWay::Commit)).unwrap_err();
    assert_eq!(error.code(), "operation-left");
    bench.sandbox.write("a.txt", "meio resolvido\n");
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("a.txt"), "nosso\n");
    assert_eq!(bench.sandbox.read("meu.txt"), "alterado\n");
}

#[test]
fn changes_in_the_way_of_another_branch_stop_it_too() {
    let bench = apart("c.txt");
    bench.sandbox.git(&["switch", "-qc", "longe", "main~1"]);
    // Only `main` has this one.
    bench.sandbox.write("c.txt", "novo\n");
    let before = bench.everything();
    let error = bench.engine.merge(&joining(MergeWay::Commit)).unwrap_err();
    let GitError::ChangesInTheWay(files) = error else { panic!("{error}") };
    assert_eq!(files, [PathBuf::from("c.txt")]);
    assert_eq!(bench.everything(), before);
}

#[test]
fn a_file_that_both_sides_made_is_a_conflict_and_not_lost_work() {
    let bench = apart("b.txt");
    let before = bench.everything();
    let entry = bench.engine.merge(&joining(MergeWay::Commit)).unwrap();
    assert!(!entry.can_undo);
    let conflicts = bench.sandbox.repository.status().unwrap().conflicts;
    assert_eq!(conflicts.iter().map(|it| it.path.to_str()).collect::<Vec<_>>(), [Some("b.txt")]);
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.everything(), before);
}

#[test]
fn says_why_it_cannot_join() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Um");
    sandbox.git(&["switch", "-qc", "outra"]);
    sandbox.commit("p/q", "um\n", "Pasta");
    sandbox.git(&["switch", "-q", "main"]);
    // Where the other one has a folder.
    sandbox.write("p", "novo\n");
    let error = bench.engine.merge(&joining(MergeWay::Commit)).unwrap_err();
    let GitError::ChangesInTheWay(files) = &error else { panic!("{error}") };
    assert_eq!(files, &[PathBuf::from("p")]);
    // Nothing in common.
    sandbox.git(&["checkout", "-q", "--orphan", "solta"]);
    sandbox.commit("a.txt", "outra\n", "Outra história");
    let from = Place::Branch("solta".into());
    let merge = Joining { from, ..joining(MergeWay::Commit) };
    assert_eq!(bench.engine.merge(&merge).unwrap_err().code(), "unrelated");
    let preview = sandbox.repository.merge_preview("main", "solta");
    assert_eq!(preview.unwrap_err().code(), "unrelated");
}
