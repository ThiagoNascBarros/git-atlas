use std::process::Command;

use super::{MergeSide::*, *};

const BASE: &str = "a\nb\nc\nd\ne\nf\ng\nh\n";
const CURRENT: &str = "a\nB1\nc\nd\nE1\ne2\nf\ng\nh\n";
const INCOMING: &str = "a\nB2\nc\nd\nE3\nf\ng\nH\ni\n";

fn merge() -> Merge {
    Merge::new(BASE, CURRENT, INCOMING, false)
}

fn conflicts(merge: &Merge) -> Vec<usize> {
    merge.conflicts().map(|(index, _)| index).collect()
}

fn git(base: &str, current: &str, incoming: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [("base", base), ("current", current), ("incoming", incoming)] {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let output = Command::new("git")
        .current_dir(dir.path())
        .args(["merge-file", "-p", "--diff3", "current", "base", "incoming"])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn gives_the_same_as_git() {
    let texts = [
        BASE,
        CURRENT,
        INCOMING,
        "a\nc\nd\ne\nf\ng\nh\n",
        "x\ny\na\nb\nc\nd\ne\nf\ng\nh\n",
        "a\nb\nc\nd\ne\nf\ng\nh\nz\n",
        "a\nb\nC\nd\ne\nf\ng\nh\n",
        "a\nb\nc\nD\ne\nf\ng\nh\n",
        "a\nh\n",
        "",
        "a\nb\nc\nnovo\nd\ne\nf\ng\nh\n",
        "a\nB1\nX\nd\nE1\ne2\nf\nh\n",
    ];
    for current in texts {
        for incoming in texts {
            for base in [BASE, ""] {
                let merge = Merge::new(base, current, incoming, false);
                let ours = merge.marked_text("current", "base", "incoming");
                assert_eq!(ours, git(base, current, incoming), "{base:?} {current:?} {incoming:?}");
            }
        }
    }
}

#[test]
fn takes_what_only_one_side_changed_and_waits_for_the_rest() {
    let mut merge = merge();
    assert_eq!(merge.pending(), 2);
    assert_eq!(merge.text(), "a\nb\nc\nd\ne\nf\ng\nH\ni\n");
    let [first, second] = conflicts(&merge)[..] else { panic!() };
    merge.toggle(second, Incoming);
    merge.toggle(second, Current);
    assert_eq!(merge.text(), "a\nb\nc\nd\nE3\nE1\ne2\nf\ng\nH\ni\n");
    merge.toggle(first, Current);
    assert_eq!(merge.pending(), 0);
    assert_eq!(merge.text(), "a\nB1\nc\nd\nE3\nE1\ne2\nf\ng\nH\ni\n");
    merge.toggle(second, Incoming);
    assert_eq!(merge.text(), "a\nB1\nc\nd\nE1\ne2\nf\ng\nH\ni\n");
    merge.pick_all(Incoming);
    assert_eq!(merge.text(), INCOMING);
    merge.toggle(first, Incoming);
    assert_eq!(merge.pending(), 1);
    merge.toggle_by_hand(first);
    assert_eq!((merge.pending(), merge.regions()[first].by_hand), (0, true));
}

#[test]
fn editing_solves_the_conflict_of_those_lines() {
    let mut merge = merge();
    let [first, second] = conflicts(&merge)[..] else { panic!() };
    // Outside the conflicts, the lines only move.
    merge.set_text("novo\na\nb\nc\nd\ne\nf\ng\nH\ni\n");
    assert_eq!((merge.pending(), merge.regions()[first].result.clone()), (2, 2..3));
    merge.set_text("novo\na\nb\nc\nd\nE1 e E3\nmais\nf\ng\nH\ni\n");
    assert_eq!((merge.pending(), merge.regions()[second].by_hand), (1, true));
    assert_eq!(merge.regions()[second].result, 5..7);
    merge.toggle(first, Current);
    assert_eq!(merge.text(), "novo\na\nB1\nc\nd\nE1 e E3\nmais\nf\ng\nH\ni\n");
    // As when undoing: back to waiting, or to what a pick gives.
    merge.set_text("novo\na\nb\nc\nd\nE3\nf\ng\nH\ni\n");
    assert!(merge.regions()[first].is_pending());
    assert_eq!(merge.regions()[second].picked(Incoming), Picked::All);
    assert_eq!(merge.regions()[second].picked(Current), Picked::Nothing);
}

#[test]
fn lines_written_where_both_only_added_solve_it() {
    let mut merge = Merge::new("a\nb\n", "a\nx\nb\n", "a\ny\nb\n", false);
    assert_eq!((merge.pending(), merge.text().as_str()), (1, "a\nb\n"));
    merge.set_text("a\nxy\nb\n");
    assert_eq!(merge.pending(), 0);
    merge.set_text("a\nxy\nmais\nb\n");
    let index = conflicts(&merge)[0];
    assert_eq!(merge.regions()[index].result, 1..3);
    merge.set_text("");
    assert_eq!(merge.text(), "");
}

#[test]
fn spaces_can_be_ignored() {
    let (base, current) = ("a\nb\nc\n", "a\n  b\nc\n");
    assert_eq!(Merge::new(base, current, "a\nB\nc\n", false).pending(), 1);
    let merge = Merge::new(base, current, "a\nB\nc\n", true);
    assert_eq!((merge.pending(), merge.text().as_str()), (0, "a\nB\nc\n"));
    assert_eq!(Merge::new(base, current, base, true).text(), current);
}

#[test]
fn goes_on_from_a_file_solved_in_part() {
    let mut solved = merge();
    let [first, second] = conflicts(&solved)[..] else { panic!() };
    solved.toggle(first, Current);
    let text = solved.marked_text("main", "base", "outra");
    let mut resumed = merge();
    resumed.resume(&text);
    assert_eq!(resumed.regions()[first].picked(Current), Picked::All);
    assert!(resumed.regions()[second].is_pending());
    // Markers that are not of these conflicts, or without an end.
    for text in ["<<<<<<< x\nq\n=======\nw\n>>>>>>> y\n", "<<<<<<< x\n"] {
        let mut resumed = merge();
        resumed.resume(text);
        assert_eq!(resumed, merge());
    }
    let mut resumed = merge();
    resumed.resume(INCOMING);
    assert_eq!(resumed.pending(), 0);
}

#[test]
fn lines_are_picked_one_by_one() {
    let mut merge = merge();
    let [_, second] = conflicts(&merge)[..] else { panic!() };
    // `e2` is the sixth line of the current version, and `E3` the fifth of the incoming one.
    merge.toggle_line(second, Current, 5);
    assert_eq!(merge.text(), "a\nb\nc\nd\ne2\nf\ng\nH\ni\n");
    assert_eq!(merge.regions()[second].picked(Current), Picked::Some);
    assert!(merge.regions()[second].has_line(Current, 5));
    assert!(!merge.regions()[second].has_line(Current, 4));
    merge.toggle_line(second, Incoming, 4);
    assert_eq!(merge.text(), "a\nb\nc\nd\ne2\nE3\nf\ng\nH\ni\n");
    // In a side, the lines keep their order, whatever the order of the clicks.
    merge.toggle_line(second, Current, 4);
    assert_eq!(merge.text(), "a\nb\nc\nd\nE1\ne2\nE3\nf\ng\nH\ni\n");
    assert_eq!(merge.regions()[second].picked(Current), Picked::All);
    // Outside the conflict, nothing happens.
    merge.toggle_line(second, Current, 0);
    for line in [4, 5] {
        merge.toggle_line(second, Current, line);
    }
    merge.toggle_line(second, Incoming, 4);
    assert!(merge.regions()[second].is_pending());
    // The mark of the whole side fills what was missing.
    merge.toggle_line(second, Current, 4);
    merge.toggle(second, Current);
    assert_eq!(merge.regions()[second].picked(Current), Picked::All);
}

#[test]
fn a_conflict_accepted_as_it_was_stays_accepted() {
    let mut solved = merge();
    let [first, second] = conflicts(&solved)[..] else { panic!() };
    solved.toggle_by_hand(first);
    let mut resumed = merge();
    resumed.resume(&solved.marked_text("main", "base", "outra"));
    assert!(resumed.regions()[first].by_hand);
    assert!(resumed.regions()[second].is_pending());
}

#[test]
fn picked_lines_are_known_again() {
    let mut solved = merge();
    let [first, second] = conflicts(&solved)[..] else { panic!() };
    solved.toggle_line(second, Incoming, 4);
    solved.toggle_line(second, Current, 5);
    let mut resumed = merge();
    resumed.resume(&solved.marked_text("main", "base", "outra"));
    assert_eq!(resumed.regions()[second], solved.regions()[second]);
    assert!(resumed.regions()[first].is_pending());
}

#[test]
fn a_side_that_deleted_the_lines_can_be_picked() {
    let mut merge = Merge::new("a\nb\nc\n", "a\nc\n", "a\nB\nc\n", false);
    let index = conflicts(&merge)[0];
    merge.toggle(index, Current);
    assert_eq!((merge.pending(), merge.text().as_str()), (0, "a\nc\n"));
    assert_eq!(merge.regions()[index].picked(Current), Picked::All);
    merge.toggle(index, Current);
    assert_eq!(merge.pending(), 1);
}
