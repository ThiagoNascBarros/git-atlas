//! Taking the commits of a branch to another place.

use super::{
    super::rebase::{Step, StepAction},
    *,
};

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

/// `x`, with its four commits from the first to the last, all of them about other files.
fn four() -> (Bench, Vec<String>) {
    let bench = apart();
    bench.sandbox.commit("d.txt", "um\n", "Três\n\nCom descrição.");
    bench.sandbox.commit("e.txt", "um\n", "Quatro");
    let hashes = bench.sandbox.git(&["rev-list", "--reverse", "x~4..x"]);
    let hashes = hashes.lines().map(str::to_owned).collect();
    (bench, hashes)
}

fn steps(steps: &[(&String, StepAction)]) -> Vec<Step> {
    let steps = steps
        .iter()
        .map(|(commit, action)| Step { commit: (*commit).clone(), action: action.clone() });
    steps.collect()
}

#[test]
fn commits_are_arranged_and_go_back() {
    use StepAction::*;
    let (bench, hashes) = four();
    let [one, two, three, four] = &hashes[..] else { panic!() };
    bench.sandbox.write("a.txt", "um\ndois\nTRÊS\n");
    let author = bench.sandbox.git(&["log", "-1", "--format=%an %ae %ad", "x~1"]);
    let steps = steps(&[
        (three, Reword("Outra\n\n# Não é um comentário".into())),
        (two, Join),
        (four, Drop),
        (one, Keep),
    ]);
    bench.goes_back_and_forth(|engine| {
        let entry = engine.rebase_steps("main", "main", four, &steps).unwrap();
        assert_eq!(entry.label, "Rebase interativo de x sobre main");
        assert!(entry.can_undo && !entry.is_halfway && entry.notice.is_none());
    });
    assert_eq!(titles(&bench), ["Um", "Outra", "Main", "Base"]);
    let git = |arguments: &[&str]| bench.sandbox.git(arguments).trim().to_owned();
    assert_eq!(git(&["log", "-1", "--format=%B", "x~1"]), "Outra\n\n# Não é um comentário");
    assert_eq!(git(&["log", "-1", "--format=%an %ae %ad", "x~1"]), author.trim());
    assert_eq!(git(&["show", "--format=", "--name-only", "x~1"]), "c.txt\nd.txt");
    assert_eq!(bench.sandbox.read("a.txt"), "UM\ndois\nTRÊS\n");
}

#[test]
fn everything_may_be_left_out() {
    let (bench, hashes) = four();
    let steps: Vec<_> = hashes.iter().map(|it| (it, StepAction::Drop)).collect();
    let entry = bench.engine.rebase_steps("main", "main", &hashes[3], &self::steps(&steps));
    assert!(entry.unwrap().can_undo);
    assert_eq!(titles(&bench), ["Main", "Base"]);
}

#[test]
fn commits_are_left_out_and_reworded_whatever_git_checks() {
    use StepAction::*;
    for check in ["warn", "error"] {
        let (bench, hashes) = four();
        bench.sandbox.git(&["config", "rebase.missingCommitsCheck", check]);
        let [one, two, three, four] = &hashes[..] else { panic!() };
        let steps =
            steps(&[(one, Keep), (two, Drop), (three, Reword("Outra".into())), (four, Keep)]);
        let entry = bench.engine.rebase_steps("main", "main", four, &steps).unwrap();
        assert!(entry.can_undo && !entry.is_halfway && entry.notice.is_none(), "{check}");
        assert_eq!(titles(&bench), ["Quatro", "Outra", "Um", "Main", "Base"]);
    }
}

/// `x`, with a first commit that does to `a.txt` what `main` also did, among other things.
fn done_there_too() -> (Bench, Vec<String>) {
    let bench = bench();
    let git = |arguments: &[&str]| bench.sandbox.git(arguments);
    bench.sandbox.commit("a.txt", "um\n", "Base");
    git(&["switch", "-qc", "x"]);
    bench.sandbox.commit("a.txt", "dois\n", "Igual");
    bench.sandbox.commit("b.txt", "um\n", "Um");
    bench.sandbox.commit("c.txt", "um\n", "Dois");
    git(&["switch", "-q", "main"]);
    bench.sandbox.write("a.txt", "dois\n");
    git(&["add", "a.txt"]);
    bench.sandbox.commit("z.txt", "um\n", "Main");
    git(&["switch", "-q", "x"]);
    let hashes = git(&["rev-list", "--reverse", "main..x"]);
    let hashes = hashes.lines().map(str::to_owned).collect();
    (bench, hashes)
}

#[test]
fn a_commit_that_has_nothing_left_goes_away() {
    use StepAction::Keep;
    let (bench, hashes) = done_there_too();
    let steps: Vec<_> = hashes.iter().map(|it| (it, Keep)).collect();
    bench.goes_back_and_forth(|engine| {
        let entry = engine.rebase_steps("main", "main", &hashes[2], &self::steps(&steps)).unwrap();
        assert!(entry.can_undo && !entry.is_halfway && entry.notice.is_none());
    });
    assert_eq!(titles(&bench), ["Dois", "Um", "Main", "Base"]);
}

#[test]
fn what_joins_a_commit_that_has_nothing_left_does_not_go_into_the_other_branch() {
    use StepAction::*;
    let (bench, hashes) = done_there_too();
    let [same, one, two] = &hashes[..] else { panic!() };
    let main = bench.sandbox.git(&["rev-parse", "main"]);
    let steps = steps(&[(same, Keep), (one, Join), (two, Keep)]);
    let entry = bench.engine.rebase_steps("main", "main", two, &steps).unwrap();
    assert!(entry.can_undo && !entry.is_halfway);
    assert_eq!(titles(&bench), ["Dois", "Igual", "Main", "Base"]);
    assert_eq!(bench.sandbox.git(&["rev-parse", "x~2"]), main);
    let files = bench.sandbox.git(&["show", "--format=", "--name-only", "x~1"]);
    assert_eq!(files.trim(), "b.txt");
}

#[test]
fn a_conflict_while_joining_is_solved_and_undone_whole() {
    use StepAction::*;
    let bench = apart();
    bench.sandbox.commit("b.txt", "dois\n", "Muda");
    bench.sandbox.commit("b.txt", "três\n", "Muda de novo");
    let hashes = bench.sandbox.git(&["rev-list", "--reverse", "main..x"]);
    let hashes: Vec<_> = hashes.lines().map(str::to_owned).collect();
    let before = bench.everything();
    let steps = steps(&[
        (&hashes[0], Reword("Junto".into())),
        (&hashes[3], Join),
        (&hashes[1], Keep),
        (&hashes[2], Drop),
    ]);
    let entry = bench.engine.rebase_steps("main", "main", &hashes[3], &steps).unwrap();
    assert!(entry.is_halfway);
    let operation = bench.sandbox.repository.operation().unwrap().unwrap();
    assert_eq!(operation.message.as_deref(), Some("Junto"));
    bench.sandbox.write("b.txt", "três\n");
    bench.stage(&["b.txt"]).unwrap();
    let entry = bench.engine.continue_operation(Some("Junto")).unwrap();
    assert!(entry.can_undo && !entry.is_halfway);
    assert_eq!(titles(&bench), ["Dois", "Junto", "Main", "Base"]);
    assert_eq!(bench.sandbox.git(&["log", "-1", "--format=%B", "x~1"]).trim(), "Junto");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.everything(), before);
}

#[test]
fn what_makes_no_sense_changes_nothing() {
    use StepAction::*;
    let (bench, hashes) = four();
    let [one, two, _, tip] = &hashes[..] else { panic!() };
    let before = bench.everything();
    let run = |tip: &str, list: &[(&String, StepAction)]| {
        let error = bench.engine.rebase_steps("main", "main", tip, &steps(list)).unwrap_err();
        assert_eq!(bench.everything(), before);
        error.code()
    };
    assert_eq!(run(tip, &[(one, Drop), (two, Join)]), "nothing-to-join");
    assert_eq!(run(two, &[(one, Keep)]), "branch-moved");
    assert_eq!(run(tip, &[(one, Reword("  \n".into()))]), "no-title");
}

#[test]
fn a_new_message_goes_through_the_hook_of_the_user() {
    use StepAction::*;
    let (bench, hashes) = four();
    bench.sandbox.hook(
        ".git/hooks/commit-msg",
        "grep -q Atlas- \"$1\" || { echo falta o ticket >&2; exit 1; }",
    );
    let tip = &hashes[3];
    let list = |message: &str| {
        let reworded = (tip, Reword(message.to_owned()));
        steps(&[(&hashes[0], Keep), (&hashes[1], Keep), (&hashes[2], Keep), reworded])
    };
    let before = bench.everything();
    let error = bench.engine.rebase_steps("main", "main", tip, &list("Outra")).unwrap_err();
    assert!(error.to_string().contains("falta o ticket"), "{error}");
    assert_eq!(bench.everything(), before);
    bench.engine.rebase_steps("main", "main", tip, &list("Atlas-1: outra")).unwrap();
    assert_eq!(titles(&bench)[0], "Atlas-1: outra");
}
