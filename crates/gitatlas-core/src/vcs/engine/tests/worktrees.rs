use super::*;
use crate::vcs::git::Leaving;

/// With another branch, and a place for other folders.
fn ready() -> (Bench, tempfile::TempDir, PathBuf) {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.git(&["branch", "fix/abas"]);
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().canonicalize().unwrap().join("casa/loja-abas");
    (bench, place, folder)
}

impl Bench {
    fn add(&self, folder: &Path, branch: &str, is_new: bool) -> Result<Entry, GitError> {
        let (folder, branch) = (folder.to_owned(), branch.to_owned());
        self.engine.add_worktree(&NewWorktree { folder, branch, is_new })
    }

    fn leaving(&self) -> Leaving {
        let repository = &self.sandbox.repository;
        repository.leaving(repository.worktrees().unwrap().last().unwrap()).unwrap()
    }

    fn worktrees(&self) -> usize {
        self.sandbox.repository.worktrees().unwrap().len()
    }
}

#[test]
fn opens_a_branch_in_another_folder_and_removes_it() {
    let (bench, _place, folder) = ready();
    let entry = bench.add(&folder, "fix/abas", false).unwrap();
    assert_eq!(entry.label, "Criar worktree loja-abas");
    assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "um\n");
    assert_eq!(
        bench.sandbox.repository.worktrees().unwrap()[1].branch.as_deref(),
        Some("fix/abas")
    );
    // It is not in the way of taking back what came before.
    assert_eq!(bench.engine.next_undo().unwrap(), None);
    let entry = bench.engine.remove_worktree(&folder, &Leaving::default()).unwrap();
    assert_eq!(entry.label, "Remover worktree loja-abas");
    assert!(!folder.exists());
    assert_eq!(bench.worktrees(), 1);
    assert!(bench.sandbox.git(&["branch"]).contains("fix/abas"));
}

#[test]
fn a_new_branch_starts_here_and_follows_nothing() {
    let (bench, _place, folder) = ready();
    bench.sandbox.git(&["config", "branch.autoSetupMerge", "always"]);
    bench.sandbox.commit("a.txt", "dois\n", "Dois");
    let before = bench.everything();
    bench.add(&folder, "novo", true).unwrap();
    assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "dois\n");
    let upstream = bench.sandbox.git(&["for-each-ref", "--format=%(upstream)", "refs/heads/novo"]);
    assert_eq!(upstream.trim(), "");
    // Going back takes the folder too, and then what came before can go back.
    for _ in 0..2 {
        bench.engine.undo().unwrap().unwrap();
        assert_eq!((bench.everything(), bench.worktrees()), (before.clone(), 1));
        assert!(!folder.exists());
        bench.engine.redo().unwrap().unwrap();
        assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "dois\n");
        assert_eq!(
            bench.sandbox.repository.worktrees().unwrap()[1].branch.as_deref(),
            Some("novo")
        );
    }
    // One that already left takes nothing else with it.
    bench.engine.remove_worktree(&folder, &Leaving::default()).unwrap();
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.everything(), before);
    // Someone needs the folder now.
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("meu.txt"), "meu\n").unwrap();
    assert_eq!(bench.engine.redo().unwrap_err().code(), "folder-taken");
    assert_eq!(bench.everything(), before);
}

#[test]
fn going_back_never_deletes_what_is_only_there() {
    let (bench, _place, folder) = ready();
    bench.sandbox.commit(".gitignore", "*.env\n", "Ignora");
    bench.add(&folder, "novo", true).unwrap();
    for file in ["novo.txt", "s.env"] {
        fs::write(folder.join(file), "meu\n").unwrap();
        let error = bench.engine.undo().unwrap_err();
        assert_eq!(error.code(), "folder-first");
        assert!(error.to_string().contains(folder.to_str().unwrap()), "{error}");
        fs::remove_file(folder.join(file)).unwrap();
    }
    bench.sandbox.git(&["worktree", "lock", folder.to_str().unwrap()]);
    assert_eq!(bench.engine.undo().unwrap_err().code(), "worktree-locked");
    bench.sandbox.git(&["worktree", "unlock", folder.to_str().unwrap()]);
    // With another branch there, this one is not the only thing to take back.
    bench.sandbox.git(&["-C", folder.to_str().unwrap(), "switch", "-q", "fix/abas"]);
    assert_eq!(bench.engine.undo().unwrap_err().code(), "folder-first");
    assert!(folder.exists());
}

#[test]
fn tells_why_a_folder_cannot_be_made() {
    let (bench, _place, folder) = ready();
    let code = |result: Result<Entry, GitError>| result.unwrap_err().code();
    let before = bench.everything();
    assert_eq!(code(bench.add(&folder, "main", false)), "branch-open");
    assert_eq!(code(bench.add(&folder, "fix/abas", true)), "branch-exists");
    assert_eq!(code(bench.add(&folder, "com espaço", true)), "bad-branch-name");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("meu.txt"), "meu\n").unwrap();
    assert_eq!(code(bench.add(&folder, "fix/abas", false)), "folder-taken");
    assert_eq!(code(bench.add(&folder, "novo", true)), "folder-taken");
    assert_eq!(code(bench.add(&folder.join("meu.txt"), "novo", true)), "folder-taken");
    assert_eq!(fs::read_to_string(folder.join("meu.txt")).unwrap(), "meu\n");
    assert_eq!((bench.everything(), bench.worktrees()), (before, 1));
    // An empty one will do.
    fs::remove_file(folder.join("meu.txt")).unwrap();
    bench.add(&folder, "fix/abas", false).unwrap();
}

#[test]
fn only_loses_what_the_user_saw() {
    let (bench, _place, folder) = ready();
    bench.add(&folder, "fix/abas", false).unwrap();
    fs::write(folder.join("a.txt"), "dois\n").unwrap();
    let error = bench.engine.remove_worktree(&folder, &Leaving::default()).unwrap_err();
    assert_eq!(error.code(), "worktree-changed");
    let seen = bench.leaving();
    fs::write(folder.join("novo.txt"), "novo\n").unwrap();
    let error = bench.engine.remove_worktree(&folder, &seen).unwrap_err();
    assert_eq!(error.code(), "worktree-changed");
    assert!(folder.join("novo.txt").exists());
    bench.engine.remove_worktree(&folder, &bench.leaving()).unwrap();
    assert!(!folder.exists());
}

#[test]
fn does_not_remove_what_has_to_stay() {
    let (bench, _place, folder) = ready();
    bench.add(&folder, "fix/abas", false).unwrap();
    let root = bench.sandbox.repository.root().to_owned();
    let none = Leaving::default();
    let error = bench.engine.remove_worktree(&root, &none).unwrap_err();
    assert_eq!(error.code(), "worktree-stays");
    bench.sandbox.git(&["worktree", "lock", "--reason", "disco externo", folder.to_str().unwrap()]);
    let error = bench.engine.remove_worktree(&folder, &none).unwrap_err();
    assert_eq!(error.code(), "worktree-locked");
    assert!(error.to_string().contains("disco externo"), "{error}");
    let error = bench.engine.remove_worktree(Path::new("/nada"), &none).unwrap_err();
    assert_eq!(error.code(), "worktree-gone");
    assert!(folder.exists() && root.exists());
}

#[test]
fn forgets_a_folder_that_is_gone() {
    let (bench, _place, folder) = ready();
    bench.add(&folder, "fix/abas", false).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    assert_eq!(bench.worktrees(), 2);
    bench.engine.remove_worktree(&folder, &Leaving::default()).unwrap();
    assert_eq!(bench.worktrees(), 1);
}

#[test]
fn a_branch_of_another_folder_is_left_alone() {
    let (bench, _place, folder) = ready();
    let engine = &bench.engine;
    engine.create_branch("nova", None, false, Carry::IfItFits).unwrap();
    engine.switch(&Place::Branch("fix/abas".into()), Carry::IfItFits).unwrap();
    bench.add(&folder, "main", false).unwrap();
    // Going back would put the two folders on `main`.
    assert_eq!(engine.undo().unwrap_err().code(), "branch-open");
    let place = Place::Branch("main".into());
    assert_eq!(engine.switch(&place, Carry::IfItFits).unwrap_err().code(), "branch-open");
    let error = engine.delete_branch("main").unwrap_err();
    assert_eq!(error.code(), "branch-open");
    assert!(error.to_string().contains(folder.to_str().unwrap()), "{error}");
    bench.engine.remove_worktree(&folder, &Leaving::default()).unwrap();
    engine.undo().unwrap().unwrap();
    assert_eq!(bench.sandbox.repository.status().unwrap().branch.as_deref(), Some("main"));
}
