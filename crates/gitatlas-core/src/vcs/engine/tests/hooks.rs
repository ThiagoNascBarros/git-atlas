use super::*;
use crate::vcs::git::testing::script;

fn ready(hooks: &[(&str, &str)]) -> Bench {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    for (name, text) in hooks {
        script(&bench.sandbox.path().join(".git/hooks").join(name), text);
    }
    bench.sandbox.write("a.txt", "dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bench
}

fn commit(no_hooks: bool) -> NewCommit {
    NewCommit { message: "Dois".to_owned(), no_hooks, ..NewCommit::default() }
}

#[test]
fn the_error_has_all_that_the_hook_said() {
    let bench = ready(&[("commit-msg", "echo um; echo; echo dois >&2; exit 4")]);
    let before = bench.everything();
    let error = bench.engine.commit_with(&commit(false)).unwrap_err();
    assert_eq!(error.code(), "hook-refused");
    let GitError::HookRefused { hook, code, output } = error else { panic!("{error}") };
    assert_eq!((hook.as_str(), code, output.as_str()), ("commit-msg", 4, "um\n\ndois\n"));
    assert_eq!(bench.everything(), before);
}

#[test]
fn skips_every_hook_only_when_asked() {
    // Git's own option leaves some of them.
    let names = ["pre-commit", "prepare-commit-msg", "commit-msg"];
    let bench = ready(&names.map(|name| (name, "exit 1")));
    assert!(bench.engine.commit_with(&commit(false)).is_err());
    bench.engine.commit_with(&commit(true)).unwrap();
    assert_eq!(bench.sandbox.git(&["log", "-1", "--format=%s"]), "Dois\n");
    // The next one has them again.
    bench.sandbox.write("a.txt", "três\n");
    bench.stage(&["a.txt"]).unwrap();
    assert!(bench.engine.commit_with(&commit(false)).is_err());
}

#[test]
fn a_hook_may_change_what_goes_in_the_commit() {
    let bench = ready(&[("pre-commit", "echo arrumado > a.txt; git add a.txt")]);
    bench.engine.commit_with(&commit(false)).unwrap();
    assert_eq!(bench.sandbox.git(&["show", "HEAD:a.txt"]), "arrumado\n");
    // Going back leaves in the folder what the hook wrote there, and what was staged is back.
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.sandbox.git(&["show", ":a.txt"]), "dois\n");
    assert_eq!(bench.sandbox.read("a.txt"), "arrumado\n");
    bench.engine.redo().unwrap().unwrap();
    assert_eq!(bench.sandbox.git(&["show", "HEAD:a.txt"]), "arrumado\n");
}
