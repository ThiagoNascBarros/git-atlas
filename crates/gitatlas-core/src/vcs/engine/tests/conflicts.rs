use super::*;
use crate::vcs::git::{ConflictFile, ConflictKind, Merge, MergeSide, OperationKind};

/// `outra` and `main` changed the same line of `a.txt`, and the merge stopped.
fn stopped(base: &str, theirs: &str, ours: &str) -> Bench {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", base, "Cria");
    sandbox.git(&["switch", "-q", "-c", "outra"]);
    sandbox.commit("a.txt", theirs, "Deles");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", ours, "Meu");
    assert!(sandbox.repository.run(["merge", "-q", "outra"]).is_err());
    bench
}

impl Bench {
    fn conflict(&self) -> ConflictFile {
        self.sandbox.repository.conflict(Path::new("a.txt")).unwrap()
    }

    fn conflicts(&self) -> usize {
        self.sandbox.repository.status().unwrap().conflicts.len()
    }
}

fn merge(conflict: &ConflictFile) -> Merge {
    let ConflictKind::Text(versions) = &conflict.kind else { panic!("{conflict:?}") };
    let mut merge = Merge::new(&versions.base, &versions.current, &versions.incoming, false);
    merge.resume(&versions.text);
    merge
}

#[test]
fn solves_a_file_and_goes_back() {
    let bench = stopped("um\r\ndois\r\ntrês\r\n", "um\r\nDOIS\r\ntrês\r\n", "um\r\n2\r\ntrês\r\n");
    let conflict = bench.conflict();
    assert_eq!(
        (conflict.names.current.as_str(), conflict.names.incoming.as_str()),
        ("main", "outra")
    );
    let mut merge = merge(&conflict);
    assert_eq!(merge.pending(), 1);
    merge.pick_all(MergeSide::Incoming);
    let marked = bench.sandbox.read("a.txt");
    bench.goes_back_and_forth(|engine| {
        engine.solve(&conflict, &merge.text()).unwrap();
    });
    assert_eq!(bench.conflicts(), 0);
    assert_eq!(bench.sandbox.read("a.txt"), "um\r\nDOIS\r\ntrês\r\n");
    bench.engine.undo().unwrap().unwrap();
    assert_eq!((bench.sandbox.read("a.txt"), bench.conflicts()), (marked, 1));
}

#[test]
fn does_not_write_over_what_changed_meanwhile() {
    let bench = stopped("um\n", "dois\n", "três\n");
    let conflict = bench.conflict();
    bench.sandbox.write("a.txt", "de outro programa\n");
    let error = bench.engine.solve(&conflict, "meu\n").unwrap_err();
    assert_eq!(error.code(), "edited-elsewhere");
    assert_eq!(
        (bench.sandbox.read("a.txt").as_str(), bench.conflicts()),
        ("de outro programa\n", 1)
    );
    bench.sandbox.git(&["add", "a.txt"]);
    let error = bench.engine.solve(&conflict, "meu\n").unwrap_err();
    assert_eq!(error.code(), "no-conflict");
}

#[test]
fn what_was_solved_until_now_is_there_when_the_file_opens_again() {
    let bench = stopped("a\nb\nc\nd\ne\n", "A1\nb\nc\nd\nE1\n", "A2\nb\nc\nd\nE2\n");
    let before = bench.everything();
    let conflict = bench.conflict();
    assert_eq!(bench.engine.merge_draft(&conflict), None);
    let mut work = merge(&conflict);
    assert_eq!(work.pending(), 2);
    let first = work.conflicts().next().unwrap().0;
    work.toggle(first, MergeSide::Incoming);
    let text = work.marked_text("main", "base", "outra");
    bench.engine.save_merge_draft(&conflict, &text).unwrap();
    // The repository does not know about it.
    assert_eq!(bench.everything(), before);

    let again = bench.conflict();
    let mut resumed = merge(&again);
    resumed.resume(&bench.engine.merge_draft(&again).unwrap());
    assert_eq!(resumed, work);
    // Somebody went on in another program, and that is what counts from then on.
    bench.sandbox.write("a.txt", "A2\nb\nc\nd\nE2\n");
    assert_eq!(bench.engine.merge_draft(&bench.conflict()), None);
}

#[test]
fn a_file_that_one_side_deleted_stays_or_goes_away() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Cria");
    sandbox.git(&["switch", "-q", "-c", "outra"]);
    sandbox.git(&["rm", "-q", "a.txt"]);
    sandbox.git(&["commit", "-q", "-m", "Exclui"]);
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "dois\n", "Muda");
    assert!(sandbox.repository.run(["merge", "-q", "outra"]).is_err());
    assert_eq!(bench.conflict().kind, ConflictKind::Missing(MergeSide::Incoming));
    let files = ["a.txt".into()];
    bench.goes_back_and_forth(|engine| {
        engine.take_side(&files, MergeSide::Incoming).unwrap();
    });
    assert!(!sandbox.path().join("a.txt").exists());
    bench.engine.undo().unwrap().unwrap();
    bench.goes_back_and_forth(|engine| {
        engine.take_side(&files, MergeSide::Current).unwrap();
    });
    assert_eq!((sandbox.read("a.txt").as_str(), bench.conflicts()), ("dois\n", 0));
    bench.engine.undo().unwrap().unwrap();
    bench.engine.delete_conflicted(&files).unwrap();
    assert!(!sandbox.path().join("a.txt").exists());
}

#[test]
fn a_file_that_is_not_text_is_taken_whole() {
    let bench = stopped("\0um", "\0deles", "\0meu");
    let conflict = bench.conflict();
    assert_eq!(conflict.kind, ConflictKind::NotText);
    let size = |side| bench.sandbox.repository.side_size(&conflict.path, side).unwrap();
    assert_eq!(size(MergeSide::Incoming), Some(6));
    assert_eq!(bench.engine.solve(&conflict, "x").unwrap_err().code(), "not-text");
    bench.goes_back_and_forth(|engine| {
        engine.take_side(&["a.txt".into()], MergeSide::Incoming).unwrap();
    });
    assert_eq!((bench.sandbox.read("a.txt").as_str(), bench.conflicts()), ("\0deles", 0));
}

#[test]
fn tells_who_comes_in_during_a_rebase() {
    let bench = stopped("um\n", "dois\n", "três\n");
    bench.sandbox.git(&["merge", "--abort"]);
    bench.sandbox.git(&["switch", "-q", "outra"]);
    assert!(bench.sandbox.repository.run(["rebase", "-q", "main"]).is_err());
    let names = bench.conflict().names;
    assert_eq!((names.current.as_str(), names.incoming.as_str()), ("main", "Deles"));
    let operation = bench.sandbox.repository.status().unwrap().operation.unwrap();
    assert_eq!(operation.kind, OperationKind::Rebase { step: 1, total: 1 });
}
