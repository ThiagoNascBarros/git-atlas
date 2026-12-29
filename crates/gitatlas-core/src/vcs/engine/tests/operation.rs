//! Operations that stop halfway.

use super::*;
use crate::vcs::git::{Operation, OperationKind};

/// `x` and `main` changed the same line. `x` did it in two commits, with a third that only adds
/// `novo.txt`. The user has `meu.txt` staged and `outro.txt` changed.
fn apart() -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "base\n", "Base");
    sandbox.commit("outro.txt", "um\n", "Outro");
    sandbox.git(&["switch", "-q", "-c", "x"]);
    sandbox.commit("a.txt", "deles\n", "Deles: um");
    sandbox.commit("a.txt", "deles 2\n", "Deles: dois");
    sandbox.commit("novo.txt", "novo\n", "Novo");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "nosso\n", "Nosso");
    sandbox.write("outro.txt", "dois\n");
    bench
}

impl Bench {
    fn operation(&self) -> Option<Operation> {
        self.sandbox.repository.status().unwrap().operation
    }

    /// Starts something that stops, as the rest of the engine does.
    fn stops(&self, label: &str, arguments: &[&str]) -> Entry {
        let files = [PathBuf::from("outro.txt")];
        let act =
            |runner: &mut Runner<'_>| runner.may_stop(|runner| runner.run(arguments).map(|_| ()));
        let entry = self.engine.perform_moving(label, &files, act).unwrap();
        assert!(self.operation().is_some());
        entry
    }

    fn solve(&self, text: &str) {
        self.sandbox.write("a.txt", text);
        self.stage(&["a.txt"]).unwrap();
    }

    fn titles(&self, revision: &str) -> Vec<String> {
        let output = self.sandbox.git(&["log", "--format=%s", revision]);
        output.lines().map(str::to_owned).collect()
    }

    /// The last thing done goes back to `before` and comes again.
    fn last_goes_back_to(&self, before: &str) {
        let after = self.everything();
        for _ in 0..2 {
            self.engine.undo().unwrap().unwrap();
            assert_eq!(self.everything(), before);
            assert_eq!(self.sandbox.read("outro.txt"), "dois\n");
            self.engine.redo().unwrap().unwrap();
            assert_eq!(self.everything(), after);
        }
    }
}

#[test]
fn a_merge_that_stopped_is_undone_in_a_single_go() {
    let bench = apart();
    let before = bench.everything();
    let entry = bench.stops("Mesclar x", &["merge", "x"]);
    assert_eq!(entry.notice, None);
    // While it is halfway, it is cancelled, and not undone.
    assert_eq!(bench.engine.undo().unwrap_err().code(), "operation-left");
    assert_eq!(bench.engine.continue_operation(None).unwrap_err().code(), "conflicts-left");
    bench.solve("os dois\n");
    let entry = bench.engine.continue_operation(Some("Junta\n\n# e conta")).unwrap();
    assert_eq!((entry.label.as_str(), entry.can_undo), ("Mesclar x", true));
    assert_eq!(bench.operation(), None);
    assert_eq!(bench.sandbox.git(&["log", "-1", "--format=%B"]).trim(), "Junta\n\n# e conta");
    assert_eq!(bench.sandbox.read("outro.txt"), "dois\n");
    bench.last_goes_back_to(&before);
}

#[test]
fn the_commit_of_the_user_also_ends_a_merge() {
    let bench = apart();
    let before = bench.everything();
    bench.stops("Mesclar x", &["merge", "x"]);
    bench.solve("os dois\n");
    bench.engine.commit("Junta", false).unwrap();
    bench.last_goes_back_to(&before);
}

#[test]
fn what_others_did_meanwhile_is_not_undone() {
    let bench = apart();
    bench.stops("Mesclar x", &["merge", "x"]);
    bench.sandbox.git(&["branch", "de-fora"]);
    bench.solve("os dois\n");
    bench.engine.continue_operation(None).unwrap();
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.titles("de-fora")[0], "Nosso");
    assert_eq!(bench.titles("main")[0], "Nosso");
    bench.engine.redo().unwrap().unwrap();
    assert_eq!(bench.titles("main")[0], "Merge branch 'x'");
}

#[test]
fn a_cancelled_merge_leaves_what_was_done_before_to_undo() {
    let bench = apart();
    let start = bench.everything();
    bench.sandbox.write("b.txt", "b\n");
    bench.stage(&["b.txt"]).unwrap();
    bench.engine.commit("Antes", false).unwrap();
    let before = bench.everything();
    bench.stops("Mesclar x", &["merge", "x"]);
    bench.solve("os dois\n");
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.engine.next_undo().unwrap().unwrap().label, "Commit: Antes");
    bench.engine.undo().unwrap().unwrap();
    bench.engine.undo().unwrap().unwrap();
    fs::remove_file(bench.sandbox.path().join("b.txt")).unwrap();
    assert_eq!(bench.everything(), start);
}

#[test]
fn a_rebase_goes_on_step_by_step() {
    let bench = apart();
    // What was ready for the commit has to come back with the undo.
    bench.stage(&["outro.txt"]).unwrap();
    bench.sandbox.git(&["stash", "-q"]);
    bench.sandbox.git(&["switch", "-q", "x"]);
    bench.sandbox.git(&["stash", "pop", "-q", "--index"]);
    let before = bench.everything();
    bench.stops("Rebasear x sobre main", &["rebase", "-q", "--autostash", "main"]);
    assert_eq!(bench.operation().unwrap().kind, OperationKind::Rebase { step: 1, total: 3 });
    bench.solve("um\n");
    // It stops again, and that is not a failure.
    let entry = bench.engine.continue_operation(Some("Outro título\n\n#1")).unwrap();
    assert!(!entry.can_undo);
    let operation = bench.operation().unwrap();
    assert_eq!(operation.kind, OperationKind::Rebase { step: 2, total: 3 });
    assert_eq!(operation.message.as_deref(), Some("Deles: dois"));
    bench.solve("dois\n");
    let entry = bench.engine.continue_operation(operation.message.as_deref()).unwrap();
    assert_eq!((entry.label.as_str(), entry.can_undo), ("Rebasear x sobre main", true));
    assert_eq!(
        bench.titles("x"),
        ["Novo", "Deles: dois", "Outro título", "Nosso", "Outro", "Base"]
    );
    assert_eq!(bench.sandbox.git(&["log", "-1", "--format=%b", "x~2"]).trim(), "#1");
    assert_eq!(bench.sandbox.read("outro.txt"), "dois\n");
    bench.last_goes_back_to(&before);
}

#[test]
fn a_cancelled_rebase_is_as_it_was_even_with_staged_files() {
    let bench = apart();
    bench.sandbox.git(&["restore", "outro.txt"]);
    bench.sandbox.git(&["switch", "-q", "x"]);
    bench.sandbox.write("outro.txt", "dois\n");
    bench.stage(&["outro.txt"]).unwrap();
    bench.sandbox.write("outro.txt", "três\n");
    let before = bench.everything();
    bench.stops("Rebasear", &["rebase", "-q", "--autostash", "main"]);
    bench.solve("um\n");
    bench.engine.continue_operation(None).unwrap();
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("outro.txt"), "três\n");
    // The stage before it is still there to undo.
    assert_eq!(bench.engine.undo().unwrap().unwrap().label, "Preparar outro.txt");
}

#[test]
fn a_step_can_be_left_out() {
    let bench = apart();
    bench.sandbox.git(&["restore", "outro.txt"]);
    bench.sandbox.git(&["switch", "-q", "x"]);
    bench.stops("Rebasear", &["rebase", "-q", "main"]);
    bench.engine.skip_step().unwrap();
    assert_eq!(bench.operation().unwrap().about.as_deref(), Some("Deles: dois"));
    bench.engine.skip_step().unwrap();
    assert_eq!(bench.operation(), None);
    assert_eq!(bench.titles("x"), ["Novo", "Nosso", "Outro", "Base"]);
}

#[test]
fn several_commits_are_picked_one_after_the_other() {
    let bench = apart();
    let before = bench.everything();
    bench.stops("Trazer 3 commits", &["cherry-pick", "x~3..x"]);
    bench.solve("um\n");
    bench.engine.continue_operation(Some("Traz um")).unwrap();
    assert_eq!(bench.operation().unwrap().about.as_deref(), Some("Deles: dois"));
    // The commit that was made cannot be undone alone: Git would get lost.
    assert_eq!(bench.engine.undo().unwrap_err().code(), "operation-left");
    bench.engine.skip_step().unwrap();
    assert_eq!(bench.operation(), None);
    assert_eq!(bench.titles("main"), ["Novo", "Traz um", "Nosso", "Outro", "Base"]);
    bench.last_goes_back_to(&before);
    // And cancelling after some of them goes back to the first.
    bench.engine.undo().unwrap().unwrap();
    bench.stops("Trazer 3 commits", &["cherry-pick", "x~3..x"]);
    bench.solve("um\n");
    bench.engine.continue_operation(None).unwrap();
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.everything(), before);
}

#[test]
fn a_commit_with_nothing_left_has_to_be_skipped() {
    let bench = apart();
    bench.stops("Reverter", &["revert", "--no-edit", "main~2"]);
    bench.sandbox.git(&["checkout", "HEAD", "--", "a.txt"]);
    assert_eq!(bench.engine.continue_operation(None).unwrap_err().code(), "empty-step");
    bench.engine.skip_step().unwrap();
    assert_eq!(bench.operation(), None);
    assert_eq!(bench.titles("main")[0], "Nosso");
}

#[test]
fn what_started_in_the_terminal_also_goes_on() {
    let bench = apart();
    bench.sandbox.git_stops(&["merge", "x"]);
    bench.solve("os dois\n");
    let entry = bench.engine.continue_operation(None).unwrap();
    assert_eq!((entry.label.as_str(), entry.can_undo), ("Concluir merge", false));
    assert_eq!(bench.titles("main")[0], "Merge branch 'x'");
    assert_eq!(bench.engine.undo().unwrap_err().code(), "cannot-undo");
    bench.sandbox.git(&["reset", "-q", "--merge", "HEAD~1"]);
    bench.sandbox.git_stops(&["merge", "x"]);
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.operation(), None);
    assert_eq!(bench.engine.cancel_operation().unwrap_err().code(), "no-operation");
}

#[test]
fn one_operation_is_not_taken_for_another() {
    let bench = apart();
    bench.stops("Mesclar x", &["merge", "x"]);
    bench.sandbox.git(&["merge", "--abort"]);
    bench.sandbox.git_stops(&["merge", "x~1"]);
    bench.solve("os dois\n");
    let entry = bench.engine.continue_operation(None).unwrap();
    assert_eq!((entry.label.as_str(), entry.can_undo), ("Concluir merge", false));
}

#[test]
fn a_refused_step_changes_nothing() {
    let bench = apart();
    bench.stops("Mesclar x", &["merge", "x"]);
    bench.solve("os dois\n");
    let hook = bench.sandbox.path().join(".git/hooks/commit-msg");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho Não pode >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let before = bench.everything();
    let error = bench.engine.continue_operation(None).unwrap_err();
    assert!(error.to_string().contains("Não pode"), "{error}");
    assert_eq!(bench.everything(), before);
    fs::remove_file(hook).unwrap();
    bench.engine.continue_operation(None).unwrap();
}

#[test]
fn a_stop_without_conflicts_says_why() {
    let bench = apart();
    bench.sandbox.git(&["restore", "outro.txt"]);
    bench.sandbox.git(&["switch", "-q", "x"]);
    bench.stops("Rebasear", &["rebase", "-q", "main"]);
    bench.engine.skip_step().unwrap();
    // The next commit has a file with this name.
    bench.sandbox.write("novo.txt", "do usuário\n");
    bench.solve("dois\n");
    let entry = bench.engine.continue_operation(None).unwrap();
    assert!(entry.notice.unwrap().contains("novo.txt"));
    assert_eq!(bench.sandbox.read("novo.txt"), "do usuário\n");
    fs::remove_file(bench.sandbox.path().join("novo.txt")).unwrap();
    bench.engine.continue_operation(None).unwrap();
    assert_eq!(bench.titles("x"), ["Novo", "Deles: dois", "Nosso", "Outro", "Base"]);
}
