use super::*;
use crate::vcs::git::{Leaving, Submodule};

/// A project without any, and another repository with two commits.
fn ready() -> (Bench, Sandbox) {
    let library = Sandbox::new();
    library.commit("f.txt", "1", "Commit 1");
    library.git(&["switch", "-qc", "antiga"]);
    library.git(&["switch", "-q", "main"]);
    library.commit("f.txt", "2", "Commit 2");
    let mut bench = bench();
    bench.sandbox = bench.sandbox.with_local_submodules();
    let folder = bench._folder.path().join("motor");
    bench.engine = Engine::new(bench.sandbox.repository.clone(), folder);
    bench.sandbox.commit("a.txt", "um\n", "Um");
    (bench, library)
}

impl Bench {
    fn add_from(&self, library: &Path, path: &str, branch: Option<&str>) -> Result<(), GitError> {
        let new = NewSubmodule {
            url: library.to_str().unwrap().into(),
            path: path.into(),
            branch: branch.map(str::to_owned),
        };
        self.engine.add_submodule(&Network::silent(), &new).map(|_| ())
    }

    fn update(&self, paths: &[&str]) -> Result<(), GitError> {
        let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
        self.engine.update_submodules(&Network::silent(), &paths)
    }

    fn submodule(&self, path: &str) -> Submodule {
        let all = self.sandbox.repository.submodules().unwrap();
        all.into_iter().find(|it| it.path == Path::new(path)).unwrap()
    }

    fn inside(&self, arguments: &[&str]) {
        let me = ["-C", "vendor/lib", "-c", "user.name=A", "-c", "user.email=a@b"];
        self.sandbox.git(&[&me[..], arguments].concat());
    }
}

#[test]
fn adds_one_ready_for_the_next_commit() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    assert_eq!(bench.sandbox.read("vendor/lib/f.txt"), "2");
    let staged = bench.sandbox.repository.status().unwrap().staged;
    let staged: Vec<_> = staged.iter().map(|it| it.path.to_str().unwrap()).collect();
    assert_eq!(staged, [".gitmodules", "vendor/lib"]);
    assert!(bench.submodule("vendor/lib").is_same());
    bench.add_from(library.path(), "./outra/", Some("antiga")).unwrap();
    assert_eq!(bench.sandbox.read("outra/f.txt"), "1");
    let entries = bench.engine.entries().unwrap();
    assert_eq!(entries[0].label, "Adicionar submódulo vendor/lib");
    assert_eq!(entries[1].label, "Adicionar submódulo outra");
}

#[test]
fn tells_why_one_cannot_be_added() {
    let (bench, library) = ready();
    let before = bench.everything();
    let code = |path: &str| bench.add_from(library.path(), path, None).unwrap_err().code();
    assert_eq!(code("a.txt"), "folder-taken");
    for outside in ["../fora", "/tmp/fora", "", ".", "a/../../b", ".git/x"] {
        assert_eq!(code(outside), "outside-the-project", "{outside}");
    }
    let missing = bench.add_from(Path::new("/nada"), "vendor/lib", None).unwrap_err();
    assert_eq!(missing.code(), "repository-missing");
    let branch = bench.add_from(library.path(), "vendor/lib", Some("nenhuma")).unwrap_err();
    assert_eq!(branch.code(), "submodule-branch-missing");
    assert!(branch.to_string().contains("nenhuma"), "{branch}");
    let empty = bench.add_from(Sandbox::new().path(), "vendor/lib", None).unwrap_err();
    assert_eq!(empty.code(), "repository-empty");
    bench.sandbox.write(".git/info/exclude", "fora/\n");
    assert_eq!(code("fora/lib"), "path-ignored");
    // Nothing was left behind, so it can be tried again.
    assert_eq!(bench.everything(), before);
    assert!(!bench.sandbox.path().join("vendor/lib").exists());
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
}

#[test]
fn starts_and_goes_to_the_commit_of_the_project() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.add_from(library.path(), "outra", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Duas"]);
    bench.sandbox.git(&["submodule", "--quiet", "deinit", "-f", "--all"]);
    bench.update(&["vendor/lib"]).unwrap();
    assert!(bench.submodule("vendor/lib").is_same());
    assert_eq!(bench.submodule("outra").folder, None);
    bench.inside(&["checkout", "-q", "HEAD~1"]);
    bench.update(&[]).unwrap();
    assert!(bench.submodule("vendor/lib").is_same() && bench.submodule("outra").is_same());
    let labels: Vec<_> = bench.engine.entries().unwrap().into_iter().map(|it| it.label).collect();
    assert_eq!(labels[2..], ["Atualizar submódulo vendor/lib", "Atualizar submódulos"]);
}

#[test]
fn updating_never_loses_what_was_done_there() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.inside(&["checkout", "-q", "HEAD~1"]);
    bench.sandbox.write("vendor/lib/f.txt", "meu\n");
    let error = bench.update(&["vendor/lib"]).unwrap_err();
    assert_eq!(error.code(), "submodule-changed");
    assert_eq!(bench.sandbox.read("vendor/lib/f.txt"), "meu\n");
    // Out of a branch, nothing would point to this commit any more.
    bench.inside(&["commit", "-qam", "Solto"]);
    for paths in [&["vendor/lib"][..], &[]] {
        let error = bench.update(paths).unwrap_err();
        assert_eq!(error.code(), "submodule-lonely");
        assert!(error.to_string().contains("vendor/lib"), "{error}");
    }
    bench.inside(&["branch", "minha"]);
    bench.update(&["vendor/lib"]).unwrap();
    assert!(bench.submodule("vendor/lib").is_same());
}

#[test]
fn the_project_can_use_the_commit_of_the_folder() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Biblioteca"]);
    bench.inside(&["checkout", "-q", "HEAD~1"]);
    bench.goes_back_and_forth(|_| {
        bench.stage(&["vendor/lib"]).unwrap();
    });
    assert!(bench.submodule("vendor/lib").is_same());
}

#[test]
fn removes_one_and_brings_it_back() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Biblioteca"]);
    let none = Leaving::default();
    let entry = bench.engine.remove_submodule(Path::new("vendor/lib"), &none).unwrap();
    assert_eq!(entry.label, "Remover submódulo vendor/lib");
    let path = |name: &str| bench.sandbox.path().join(name);
    assert!(!path("vendor").exists() && !path(".gitmodules").exists());
    assert_eq!(bench.sandbox.repository.submodules().unwrap(), []);
    assert_eq!(bench.sandbox.repository.status().unwrap().staged.len(), 2);
    // Without who it came from: all of it is still here.
    drop(library);
    for _ in 0..2 {
        bench.engine.undo().unwrap().unwrap();
        assert_eq!(bench.sandbox.repository.status().unwrap().changed_files(), 0);
        assert!(bench.submodule("vendor/lib").is_same());
        assert_eq!(bench.sandbox.read("vendor/lib/f.txt"), "2");
        bench.engine.redo().unwrap().unwrap();
        assert!(!path("vendor").exists() && !path(".gitmodules").exists());
    }
}

#[test]
fn one_that_comes_back_is_where_it_was() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Biblioteca"]);
    bench.inside(&["switch", "-qc", "minha", "HEAD~1"]);
    bench.sandbox.write("vendor/lib/f.txt", "meu\n");
    bench.inside(&["commit", "-qam", "Meu"]);
    let path = Path::new("vendor/lib");
    let remove = || {
        let submodule = bench.submodule("vendor/lib");
        let known = bench.sandbox.repository.leaving_submodule(&submodule).unwrap();
        bench.engine.remove_submodule(path, &known).unwrap();
        bench.engine.undo().unwrap().unwrap();
        let there = bench.sandbox.repository.at(&bench.sandbox.path().join(path));
        (there.status().unwrap().branch, bench.sandbox.read("vendor/lib/f.txt"))
    };
    assert_eq!(remove(), (Some("minha".into()), "meu\n".into()));
    bench.inside(&["checkout", "-q", "--detach", "HEAD~1"]);
    assert_eq!(remove(), (None, "1".into()));
    // One that was not started stays like that.
    bench.sandbox.git(&["submodule", "--quiet", "deinit", "-f", "--all"]);
    bench.engine.remove_submodule(path, &Leaving::default()).unwrap();
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.submodule("vendor/lib").folder, None);
}

#[test]
fn adding_one_goes_back_and_so_does_what_came_before() {
    let (bench, library) = ready();
    bench.sandbox.write("a.txt", "dois\n");
    let before = bench.everything();
    bench.stage(&["a.txt"]).unwrap();
    bench.goes_back_and_forth(|_| {
        bench.add_from(library.path(), "vendor/lib", None).unwrap();
    });
    assert!(bench.submodule("vendor/lib").is_same());
    // Not over what is only there.
    for file in ["vendor/lib/novo.txt", "vendor/lib/s.env"] {
        bench.sandbox.write(".git/modules/vendor/lib/info/exclude", "*.env\n");
        bench.sandbox.write(file, "meu\n");
        assert_eq!(bench.engine.undo().unwrap_err().code(), "folder-first");
        fs::remove_file(bench.sandbox.path().join(file)).unwrap();
    }
    bench.engine.undo().unwrap().unwrap();
    assert!(!bench.sandbox.path().join("vendor").exists());
    assert!(!bench.sandbox.path().join(".gitmodules").exists());
    bench.engine.undo().unwrap().unwrap();
    assert_eq!(bench.everything(), before);
}

#[test]
fn what_git_ignores_there_is_also_lost() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Biblioteca"]);
    bench.sandbox.write(".git/modules/vendor/lib/info/exclude", "*.env\nsaida/\n");
    bench.sandbox.write("vendor/lib/s.env", "meu\n");
    bench.sandbox.write("vendor/lib/saida/x", "meu\n");
    let path = Path::new("vendor/lib");
    let error = bench.engine.remove_submodule(path, &Leaving::default()).unwrap_err();
    assert_eq!(error.code(), "worktree-changed");
    let known = bench.sandbox.repository.leaving_submodule(&bench.submodule("vendor/lib")).unwrap();
    assert_eq!(known.ignored, [Path::new("s.env"), Path::new("saida/")]);
    bench.engine.remove_submodule(path, &known).unwrap();
}

#[test]
fn one_that_left_can_be_added_again() {
    let (bench, library) = ready();
    let none = Leaving::default();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Biblioteca"]);
    bench.engine.remove_submodule(Path::new("vendor/lib"), &none).unwrap();
    library.commit("f.txt", "3", "Commit 3");
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    assert_eq!(bench.sandbox.read("vendor/lib/f.txt"), "3");
    bench.engine.remove_submodule(Path::new("vendor/lib"), &none).unwrap();
    // Another one in the same place.
    let other = Sandbox::new();
    other.commit("g.txt", "outra", "Outra");
    bench.add_from(other.path(), "vendor/lib", None).unwrap();
    assert_eq!(bench.sandbox.read("vendor/lib/g.txt"), "outra");
}

#[test]
fn only_loses_there_what_the_user_saw() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.add_from(library.path(), "outra", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Duas"]);
    bench.sandbox.write("vendor/lib/f.txt", "meu\n");
    let path = Path::new("vendor/lib");
    let error = bench.engine.remove_submodule(path, &Leaving::default()).unwrap_err();
    assert_eq!(error.code(), "worktree-changed");
    assert_eq!(bench.sandbox.read("vendor/lib/f.txt"), "meu\n");
    let repository = &bench.sandbox.repository;
    let known = repository.leaving_submodule(&bench.submodule("vendor/lib")).unwrap();
    bench.engine.remove_submodule(path, &known).unwrap();
    // The other one is still in `.gitmodules`.
    assert!(bench.submodule("outra").is_same());
    let error = bench.engine.remove_submodule(path, &known).unwrap_err();
    assert_eq!(error.code(), "submodule-gone");
}

#[test]
fn discarding_leaves_the_submodules_as_they_are() {
    let (bench, library) = ready();
    bench.add_from(library.path(), "vendor/lib", None).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Biblioteca"]);
    bench.inside(&["checkout", "-q", "HEAD~1"]);
    bench.sandbox.write("a.txt", "dois\n");
    let changes = bench.sandbox.repository.status().unwrap().changes;
    assert_eq!(changes.len(), 2);
    assert_eq!(bench.engine.discard(&changes).unwrap_err().code(), "submodule-stays");
    assert_eq!(bench.sandbox.read("a.txt"), "dois\n");
    bench.engine.discard(&changes[..1]).unwrap();
    assert_eq!(bench.submodule("vendor/lib").apart, Some((0, 1)));
}
