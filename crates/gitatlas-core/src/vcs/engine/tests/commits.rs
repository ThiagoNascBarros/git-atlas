use super::*;

/// `main` has three commits, one for each file, and `outra` has two that change `a.txt`.
fn three() -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "a\n", "A");
    sandbox.git(&["switch", "-qc", "outra"]);
    sandbox.commit("a.txt", "outra\n", "Outra um");
    sandbox.commit("d.txt", "d\n", "Outra dois");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("b.txt", "b\n", "B");
    sandbox.commit("c.txt", "c\n", "C");
    bench
}

fn hash(bench: &Bench, revision: &str) -> String {
    bench.sandbox.git(&["rev-parse", revision]).trim().to_owned()
}

fn hashes(bench: &Bench, revisions: &[&str]) -> Vec<String> {
    revisions.iter().map(|it| hash(bench, it)).collect()
}

fn titles(bench: &Bench) -> String {
    bench.sandbox.git(&["log", "--format=%s"]).trim().replace('\n', ", ")
}

fn status(bench: &Bench) -> String {
    bench.sandbox.git(&["status", "--porcelain"])
}

#[test]
fn makes_commits_again_that_go_back_and_forth() {
    let bench = three();
    bench.sandbox.write("b.txt", "alterado\n");
    let commits = hashes(&bench, &["outra~1", "outra"]);
    bench.goes_back_and_forth(|engine| {
        let entry = engine.cherry_pick(&commits).unwrap();
        assert_eq!((entry.label.as_str(), entry.can_undo), ("Aplicar 2 commits em main", true));
        assert_eq!(entry.notice, None);
    });
    assert_eq!(titles(&bench), "Outra dois, Outra um, C, B, A");
    assert_eq!(bench.sandbox.read("a.txt"), "outra\n");
    assert_eq!(bench.sandbox.read("b.txt"), "alterado\n");
}

#[test]
fn undoes_commits_with_others() {
    let bench = three();
    let commits = hashes(&bench, &["main", "main~1"]);
    bench.goes_back_and_forth(|engine| {
        let entry = engine.revert(&commits).unwrap();
        assert_eq!(entry.label, "Reverter 2 commits");
    });
    assert_eq!(titles(&bench), "Revert \"B\", Revert \"C\", C, B, A");
    assert!(!bench.sandbox.path().join("b.txt").exists());
}

#[test]
fn the_first_commit_of_all_can_be_undone() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "a\n", "A");
    bench.engine.revert(&hashes(&bench, &["main"])).unwrap();
    assert!(!bench.sandbox.path().join("a.txt").exists());
}

#[test]
fn leaves_out_what_changes_nothing() {
    let bench = three();
    let before = bench.everything();
    for revisions in [&["main"][..], &["main~1", "main"]] {
        let error = bench.engine.cherry_pick(&hashes(&bench, revisions)).unwrap_err();
        assert_eq!(error.code(), "nothing-to-copy");
        assert_eq!(bench.everything(), before);
    }
    let commits = hashes(&bench, &["main~1", "outra", "main"]);
    let entry = bench.engine.cherry_pick(&commits).unwrap();
    assert_eq!(titles(&bench), "Outra dois, C, B, A");
    let notice = "2 commits não mudavam nada e ficaram de fora.";
    assert_eq!((entry.notice.as_deref(), entry.can_undo), (Some(notice), true));

    // The same with what was already undone.
    bench.engine.revert(&hashes(&bench, &["main~1"])).unwrap();
    let c = hashes(&bench, &["main~2"]);
    let before = bench.everything();
    assert_eq!(bench.engine.revert(&c).unwrap_err().code(), "nothing-to-copy");
    assert_eq!(bench.everything(), before);
    let entry = bench.engine.revert(&[c, hashes(&bench, &["main~1"])].concat()).unwrap();
    assert_eq!(entry.notice.as_deref(), Some("1 commit não mudava nada e ficou de fora."));
    assert!(!bench.sandbox.path().join("d.txt").exists());
}

#[test]
fn stops_with_conflicts_and_undoes_it_all_once_it_ends() {
    let bench = three();
    bench.sandbox.commit("a.txt", "nosso\n", "Nosso");
    let before = bench.everything();
    let commits = hashes(&bench, &["outra~1", "outra"]);
    let entry = bench.engine.cherry_pick(&commits).unwrap();
    assert!(!entry.can_undo);
    let operation = bench.sandbox.repository.status().unwrap().operation.unwrap();
    assert_eq!(operation.about.as_deref(), Some("Outra um"));
    bench.engine.cancel_operation().unwrap();
    assert_eq!(bench.everything(), before);

    bench.engine.cherry_pick(&commits).unwrap();
    bench.sandbox.write("a.txt", "os dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bench.engine.continue_operation(None).unwrap();
    assert_eq!(titles(&bench), "Outra dois, Outra um, Nosso, C, B, A");
    let entry = bench.engine.undo().unwrap().unwrap();
    assert_eq!(entry.label, "Aplicar 2 commits em main");
    assert_eq!(bench.everything(), before);
}

#[test]
fn a_merge_is_what_it_brought() {
    let bench = three();
    bench.sandbox.git(&["merge", "-q", "--no-edit", "outra"]);
    bench.engine.revert(&hashes(&bench, &["main"])).unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "a\n");
    bench.engine.cherry_pick(&hashes(&bench, &["main~1"])).unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "outra\n");
    assert_eq!(bench.sandbox.read("d.txt"), "d\n");
}

#[test]
fn nothing_of_the_user_is_lost_on_the_way() {
    let bench = three();
    let commits = hashes(&bench, &["outra~1", "outra"]);
    bench.sandbox.write("a.txt", "minha\n");
    bench.sandbox.write("d.txt", "minha\n");
    let error = bench.engine.cherry_pick(&commits).unwrap_err();
    let files = ["a.txt", "d.txt"].map(PathBuf::from).to_vec();
    assert!(matches!(error, GitError::ChangesInTheWay(it) if it == files));
    bench.sandbox.git(&["checkout", "-q", "a.txt"]);
    fs::remove_file(bench.sandbox.path().join("d.txt")).unwrap();
    bench.sandbox.write("b.txt", "preparado\n");
    bench.stage(&["b.txt"]).unwrap();
    assert_eq!(bench.engine.cherry_pick(&commits).unwrap_err().code(), "staged-left");
    assert_eq!(titles(&bench), "C, B, A");
}

#[test]
fn takes_the_branch_back_and_keeps_the_changes() {
    for (how, expected) in
        [(Reset::Soft, "A  b.txt\nA  c.txt\n"), (Reset::Mixed, "?? b.txt\n?? c.txt\n")]
    {
        let bench = three();
        let target = hash(&bench, "main~2");
        bench.goes_back_and_forth(|engine| {
            engine.reset(&target, how).unwrap();
        });
        assert_eq!((titles(&bench).as_str(), status(&bench).as_str()), ("A", expected));
    }
}

#[test]
fn takes_everything_back_and_can_bring_it_all_again() {
    let bench = three();
    let target = hash(&bench, "main~2");
    bench.sandbox.git(&["rm", "-q", "c.txt"]);
    bench.sandbox.write("b.txt", "alterado\n");
    bench.sandbox.write("novo.txt", "fica\n");
    let preview = bench.engine.reset_preview(&target).unwrap();
    assert_eq!((preview.total, preview.coming, preview.files), (2, 0, 2));
    let titles_of: Vec<_> = preview.leaving.iter().map(|(_, title)| title.as_str()).collect();
    assert_eq!(titles_of, ["C", "B"]);
    bench.goes_back_and_forth(|engine| {
        let entry = engine.reset(&target, Reset::Hard).unwrap();
        assert_eq!(entry.label, format!("Voltar main até {}", &target[..7]));
    });
    assert_eq!((titles(&bench).as_str(), status(&bench).as_str()), ("A", "?? novo.txt\n"));
}

#[test]
fn keeps_a_copy_of_new_files_that_the_other_place_has() {
    let bench = three();
    bench.sandbox.write("d.txt", "minha\n");
    let target = hash(&bench, "outra");
    let preview = bench.engine.reset_preview(&target).unwrap();
    assert_eq!((preview.total, preview.coming, preview.files), (2, 2, 1));
    bench.goes_back_and_forth(|engine| {
        engine.reset(&target, Reset::Hard).unwrap();
    });
    assert_eq!(bench.sandbox.read("d.txt"), "d\n");
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("d.txt"), "minha\n");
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
fn a_changed_file_where_a_folder_comes_is_not_lost() {
    let bench = file_and_folder();
    bench.sandbox.write("p", "trabalho de horas\n");
    let target = hash(&bench, "pasta");
    assert_eq!(bench.engine.reset_preview(&target).unwrap().files, 1);
    bench.goes_back_and_forth(|engine| {
        engine.reset(&target, Reset::Hard).unwrap();
    });
    assert_eq!(bench.sandbox.read("p/q"), "um\n");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.sandbox.read("p"), "trabalho de horas\n");
}

#[test]
fn a_new_file_where_a_folder_comes_is_not_lost() {
    let bench = file_and_folder();
    bench.sandbox.git(&["rm", "-q", "p"]);
    bench.sandbox.git(&["commit", "-qm", "Sem p"]);
    bench.sandbox.write("p", "novo\n");
    let target = hash(&bench, "pasta");
    assert_eq!(bench.engine.reset_preview(&target).unwrap().files, 1);
    bench.goes_back_and_forth(|engine| {
        engine.reset(&target, Reset::Hard).unwrap();
    });
    assert_eq!(bench.sandbox.read("p/q"), "um\n");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.sandbox.read("p"), "novo\n");
}

#[test]
fn what_is_in_a_folder_where_a_file_comes_is_not_lost() {
    let bench = file_and_folder();
    bench.sandbox.git(&["switch", "-q", "pasta"]);
    bench.sandbox.write(".git/info/exclude", "*.log\n");
    bench.sandbox.write("p/q", "alterado\n");
    bench.sandbox.write("p/novo", "novo\n");
    bench.sandbox.write("p/x/um.log", "ignorado\n");
    let target = hash(&bench, "main");
    assert_eq!(bench.engine.reset_preview(&target).unwrap().files, 3);
    bench.goes_back_and_forth(|engine| {
        engine.reset(&target, Reset::Hard).unwrap();
    });
    assert_eq!(bench.sandbox.read("p"), "um\n");
    bench.engine.undo().unwrap().unwrap();
    let read = ["p/q", "p/novo", "p/x/um.log"].map(|file| bench.sandbox.read(file));
    assert_eq!(read, ["alterado\n", "novo\n", "ignorado\n"]);
}
