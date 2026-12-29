//! Taking the commits of a branch to another place.

use super::*;

/// On `x`, with two commits, away from `main`, that has another one in another file.
fn apart() -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\ndois\ntrês\n", "Base");
    sandbox.git(&["switch", "-qc", "x"]);
    sandbox.commit("b.txt", "um\n", "Um");
    sandbox.commit("c.txt", "um\n", "Dois");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "UM\ndois\ntrês\n", "Main");
    sandbox.git(&["switch", "-q", "x"]);
    bench
}

fn titles(bench: &Bench) -> Vec<String> {
    let output = bench.sandbox.git(&["log", "--format=%s"]);
    output.lines().map(str::to_owned).collect()
}

#[test]
fn a_branch_goes_to_the_top_of_another_and_back() {
    let bench = apart();
    bench.goes_back_and_forth(|engine| {
        let entry = engine.rebase("refs/heads/main", "main").unwrap();
        assert_eq!((entry.label.as_str(), entry.can_undo), ("Rebasear x sobre main", true));
        assert_eq!(entry.notice, None);
    });
    assert_eq!(titles(&bench), ["Dois", "Um", "Main", "Base"]);
}

#[test]
fn the_changes_of_the_user_wait_and_come_back() {
    let bench = apart();
    bench.sandbox.write("a.txt", "um\ndois\nTRÊS\n");
    bench.sandbox.write("b.txt", "dois\n");
    bench.stage(&["b.txt"]).unwrap();
    bench.sandbox.write("solto.txt", "solto\n");
    bench.goes_back_and_forth(|engine| {
        assert_eq!(engine.rebase("main", "main").unwrap().notice, None);
    });
    assert_eq!(bench.sandbox.read("a.txt"), "UM\ndois\nTRÊS\n");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "um\ndois\nTRÊS\n");
    assert_eq!(bench.sandbox.read("solto.txt"), "solto\n");
}

#[test]
fn changes_that_do_not_fit_stay_in_a_stash() {
    let bench = apart();
    bench.sandbox.write("a.txt", "meu\ndois\ntrês\n");
    let before = bench.everything();
    let entry = bench.engine.rebase("main", "main").unwrap();
    assert!(entry.notice.unwrap().contains("stash"));
    assert_eq!(bench.sandbox.git(&["stash", "list"]).lines().count(), 1);
    assert_eq!(titles(&bench), ["Dois", "Um", "Main", "Base"]);
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("a.txt"), "meu\ndois\ntrês\n");
}

#[test]
fn a_conflict_stops_it_and_the_end_is_undone_whole() {
    let bench = apart();
    bench.sandbox.commit("a.txt", "meu\ndois\ntrês\n", "Conflito");
    let before = bench.everything();
    let entry = bench.engine.rebase("main", "main").unwrap();
    assert!(!entry.can_undo && entry.is_halfway);
    bench.sandbox.write("a.txt", "os dois\n");
    bench.stage(&["a.txt"]).unwrap();
    let entry = bench.engine.continue_operation(None).unwrap();
    assert!(entry.can_undo && !entry.is_halfway);
    assert_eq!(titles(&bench), ["Conflito", "Dois", "Um", "Main", "Base"]);
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.everything(), before);
}

#[test]
fn a_new_file_in_the_way_stops_it_before_it_starts() {
    let bench = apart();
    bench.sandbox.git(&["switch", "-q", "main"]);
    bench.sandbox.commit("novo.txt", "de main\n", "Novo");
    bench.sandbox.git(&["switch", "-q", "x"]);
    bench.sandbox.write("novo.txt", "meu\n");
    let before = bench.everything();
    let error = bench.engine.rebase("main", "main").unwrap_err();
    assert_eq!(error.code(), "changes-in-the-way");
    assert_eq!(bench.everything(), before);
}

#[test]
fn the_configuration_does_not_change_what_it_does() {
    let bench = apart();
    bench.sandbox.git(&["config", "rebase.backend", "apply"]);
    bench.sandbox.git(&["config", "rebase.autoSquash", "true"]);
    bench.sandbox.git(&["config", "rebase.updateRefs", "true"]);
    bench.sandbox.git(&["branch", "outra", "x~1"]);
    let other = bench.sandbox.git(&["rev-parse", "outra"]);
    bench.sandbox.commit("b.txt", "dois\n", "fixup! Um");
    bench.engine.rebase("main", "main").unwrap();
    assert_eq!(bench.sandbox.git(&["rev-parse", "outra"]), other);
    assert_eq!(titles(&bench), ["fixup! Um", "Dois", "Um", "Main", "Base"]);
}
