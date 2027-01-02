use std::{fs, os::unix::fs::PermissionsExt as _, path::Path, thread};

use super::*;
use crate::vcs::git::testing::Sandbox;

mod bisect;
mod branches;
mod commits;
mod conflicts;
mod flow;
mod hooks;
mod lfs;
mod merge;
mod operation;
mod rebase;
mod remake;
mod remote;
mod remotes;
mod signing;
mod submodules;
mod tags;
mod worktrees;

struct Bench {
    sandbox: Sandbox,
    engine: Engine,
    _folder: tempfile::TempDir,
}

fn bench() -> Bench {
    bench_of(Sandbox::new())
}

fn bench_of(sandbox: Sandbox) -> Bench {
    let folder = tempfile::tempdir().unwrap();
    let engine = Engine::new(sandbox.repository.clone(), folder.path().join("motor"));
    Bench { sandbox, engine, _folder: folder }
}

impl Bench {
    fn stage(&self, names: &[&str]) -> Result<Entry, GitError> {
        self.engine.stage(&names.iter().map(PathBuf::from).collect::<Vec<_>>())
    }

    fn unstage(&self, names: &[&str]) -> Result<Entry, GitError> {
        self.engine.unstage(&names.iter().map(PathBuf::from).collect::<Vec<_>>())
    }

    /// All that Git knows about the repository.
    fn everything(&self) -> String {
        let commands: [&[&str]; 4] = [
            &["ls-files", "-s"],
            &["for-each-ref"],
            &["stash", "list", "--format=%H %gs"],
            &["status", "--porcelain=v2", "--branch"],
        ];
        commands.map(|command| self.sandbox.git(command)).join("\n--\n")
    }

    /// The operation goes back and forth, and each time everything is as it was.
    fn goes_back_and_forth(&self, act: impl FnOnce(&Engine)) {
        let before = self.everything();
        act(&self.engine);
        let after = self.everything();
        assert_ne!(before, after);
        for _ in 0..2 {
            self.engine.undo().unwrap().unwrap();
            assert_eq!(self.everything(), before);
            self.engine.redo().unwrap().unwrap();
            assert_eq!(self.everything(), after);
        }
    }
}

#[test]
fn stages_and_unstages_and_goes_back() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.commit("sai.txt", "um\n", "Dois");
    bench.sandbox.write("a.txt", "dois\n");
    bench.sandbox.write("pasta/olá mundo.txt", "novo\n");
    fs::remove_file(bench.sandbox.path().join("sai.txt")).unwrap();
    let all = ["a.txt", "pasta/olá mundo.txt", "sai.txt"];
    bench.goes_back_and_forth(|_| {
        bench.stage(&all).unwrap();
    });
    assert_eq!(bench.sandbox.repository.status().unwrap().staged.len(), 3);
    bench.goes_back_and_forth(|_| {
        bench.unstage(&all).unwrap();
    });
    assert_eq!(bench.sandbox.repository.status().unwrap().staged, []);
}

#[test]
fn works_before_the_first_commit() {
    let bench = bench();
    bench.sandbox.write("a.txt", "um\n");
    bench.goes_back_and_forth(|_| {
        bench.stage(&["a.txt"]).unwrap();
    });
    bench.unstage(&["a.txt"]).unwrap();
    bench.stage(&["a.txt"]).unwrap();
    bench.goes_back_and_forth(|engine| {
        engine.commit("Primeiro", false).unwrap();
    });
}

#[test]
fn a_conflict_can_be_marked_as_solved_and_come_back() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "base\n", "Base");
    bench.sandbox.git(&["switch", "-q", "-c", "x"]);
    bench.sandbox.commit("a.txt", "deles\n", "Deles");
    bench.sandbox.git(&["switch", "-q", "main"]);
    bench.sandbox.commit("a.txt", "nosso\n", "Nosso");
    bench.sandbox.repository.run(["merge", "x"]).unwrap_err();
    bench.sandbox.write("a.txt", "os dois\n");
    bench.goes_back_and_forth(|_| {
        bench.stage(&["a.txt"]).unwrap();
    });
    let error = {
        bench.engine.undo().unwrap();
        bench.engine.commit("Cedo", false).unwrap_err()
    };
    assert_eq!(error.code(), "conflicts-left");
    bench.engine.redo().unwrap();
    // A merge that ended cannot go back to the middle.
    bench.engine.commit("Junta", false).unwrap();
    let entry = bench.engine.entries().unwrap().pop().unwrap();
    assert!(!entry.can_undo);
    assert_eq!(bench.engine.undo().unwrap_err().code(), "cannot-undo");
}

#[test]
fn a_commit_comes_back_to_the_stage() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bench.goes_back_and_forth(|engine| {
        engine.commit("Dois\n\nCom # e descrição", false).unwrap();
    });
    assert_eq!(
        bench.sandbox.git(&["log", "-1", "--format=%B"]).trim(),
        "Dois\n\nCom # e descrição"
    );
    // The one that was replaced can still be found, even without the journal.
    let old = bench.sandbox.git(&["rev-parse", "HEAD"]);
    bench.goes_back_and_forth(|engine| {
        engine.commit("Outro", true).unwrap();
    });
    assert!(bench.sandbox.git(&["reflog", "--format=%H"]).contains(old.trim()));
}

#[test]
fn an_undone_commit_can_still_be_found() {
    let bench = bench();
    bench.sandbox.write("a.txt", "um\n");
    bench.stage(&["a.txt"]).unwrap();
    bench.engine.commit("Um", false).unwrap();
    let hash = bench.sandbox.git(&["rev-parse", "HEAD"]);
    bench.engine.undo().unwrap();
    let logs = fs::read_to_string(bench.sandbox.path().join(".git/logs/HEAD")).unwrap();
    assert!(logs.contains(hash.trim()), "{logs}");
}

#[test]
fn refuses_when_the_repository_changed_outside() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "dois\n");
    bench.stage(&["a.txt"]).unwrap();
    bench.sandbox.git(&["commit", "-qm", "Por fora"]);
    let before = bench.everything();
    assert_eq!(bench.engine.undo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.everything(), before);
}

#[test]
fn files_come_back_as_they_were() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let path = bench.sandbox.path().to_path_buf();
    bench.sandbox.write("a.txt", "meu trabalho\r\n");
    bench.sandbox.write("nova/pasta/b.sh", "um");
    let mode = fs::Permissions::from_mode(0o755);
    fs::set_permissions(path.join("nova/pasta/b.sh"), mode.clone()).unwrap();
    std::os::unix::fs::symlink("a.txt", path.join("atalho")).unwrap();
    let files = ["a.txt", "nova/pasta/b.sh", "atalho"].map(PathBuf::from);
    let discard = |engine: &Engine| {
        let act = |runner: &mut Runner<'_>| {
            runner.run(["checkout", "-q", "--", "a.txt"])?;
            fs::remove_dir_all(path.join("nova"))?;
            fs::remove_file(path.join("atalho"))?;
            Ok(())
        };
        engine.perform("Descartar", &files, act).unwrap();
    };
    bench.goes_back_and_forth(discard);
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("a.txt"), "meu trabalho\r\n");
    let script = path.join("nova/pasta/b.sh");
    assert_eq!(fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(fs::read_link(path.join("atalho")).unwrap(), Path::new("a.txt"));

    // What someone wrote in the meantime is not lost.
    bench.engine.redo().unwrap();
    assert!(!path.join("nova").exists());
    bench.sandbox.write("a.txt", "outra coisa\n");
    assert_eq!(bench.engine.undo().unwrap_err().code(), "changed-outside");
    assert_eq!(bench.sandbox.read("a.txt"), "outra coisa\n");
}

#[test]
fn what_fails_halfway_leaves_nothing_behind() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "dois\n");
    let before = bench.everything();
    let act = |runner: &mut Runner<'_>| {
        runner.run(["add", "a.txt"])?;
        runner.run(["checkout", "HEAD", "--", "a.txt"])?;
        runner.run(["branch", "nova"])?;
        runner.run(["switch", "nenhuma"]).map(|_| ())
    };
    let error = bench.engine.perform("Falhar", &["a.txt".into()], act).unwrap_err();
    assert_eq!(error.code(), "git-failed");
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("a.txt"), "dois\n");
    let entry = bench.engine.entries().unwrap().pop().unwrap();
    assert_eq!(entry.error.unwrap().code, "git-failed");
    assert_eq!(bench.engine.undo().unwrap(), None);
}

#[test]
fn the_journal_tells_the_exact_commands_and_outlives_the_app() {
    let Bench { sandbox, engine, _folder } = bench();
    sandbox.write("olá mundo.txt", "um\n");
    engine.stage(&["olá mundo.txt".into()]).unwrap();
    engine.commit("Um", false).unwrap();
    let entries = Engine::new(sandbox.repository.clone(), engine.folder.clone()).entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].label, "Preparar olá mundo.txt");
    let command = &entries[1].commands[0];
    assert_eq!(command.line, "git -c core.fsmonitor=false commit -q -F -");
    assert_eq!(command.input.as_deref(), Some("Um"));

    // After opening again, it still goes back.
    let again = Engine::new(sandbox.repository.clone(), engine.folder.clone());
    assert_eq!(again.undo().unwrap().unwrap().kind, EntryKind::Undo(entries[1].id));
    assert_eq!(again.next_undo().unwrap().unwrap().label, "Preparar olá mundo.txt");
    assert_eq!(again.next_redo().unwrap().unwrap().label, entries[1].label);
    // Something new ends what could be redone.
    again.unstage(&["olá mundo.txt".into()]).unwrap();
    assert_eq!(again.next_redo().unwrap(), None);
}

#[test]
fn one_write_at_a_time() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    let names: Vec<_> = (0..12).map(|number| format!("{number}.txt")).collect();
    names.iter().for_each(|name| bench.sandbox.write(name, "um\n"));
    // Two engines, as in two windows of the app.
    let other = Engine::new(bench.sandbox.repository.clone(), bench.engine.folder.clone());
    thread::scope(|scope| {
        for (index, name) in names.iter().enumerate() {
            let engine = if index % 2 == 0 { &bench.engine } else { &other };
            scope.spawn(move || engine.stage(&[name.into()]).unwrap());
        }
    });
    assert_eq!(bench.sandbox.repository.status().unwrap().staged.len(), 12);
    assert_eq!(bench.engine.entries().unwrap().len(), 12);
    for _ in 0..12 {
        other.undo().unwrap().unwrap();
    }
    assert_eq!(bench.sandbox.repository.status().unwrap().staged, []);
}

#[test]
fn problems_have_a_code() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    assert_eq!(bench.engine.commit("Nada", false).unwrap_err().code(), "nothing-to-commit");
    bench.sandbox.write("a.txt", "dois\n");
    let lock = bench.sandbox.path().join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    assert_eq!(bench.stage(&["a.txt"]).unwrap_err().code(), "repository-busy");
    fs::remove_file(lock).unwrap();
    bench.stage(&["a.txt"]).unwrap();
    bench.sandbox.git(&["config", "user.name", ""]);
    assert_eq!(bench.engine.commit("Quem", false).unwrap_err().code(), "identity-missing");
}

#[test]
fn what_is_discarded_comes_back() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    for name in ["a.txt", "sai.txt", "script.sh"] {
        sandbox.commit(name, "um\n", name);
    }
    sandbox.write("a.txt", "preparado\n");
    sandbox.git(&["add", "a.txt"]);
    sandbox.write("a.txt", "depois\n");
    fs::remove_file(sandbox.path().join("sai.txt")).unwrap();
    let script = sandbox.path().join("script.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    sandbox.write("nova/pasta/olá *.txt", "novo\n");
    sandbox.write("nova/fica.txt", "fica\n");
    sandbox.write("nova/pasta/olá mundo.txt", "outro\n");
    let fica = |change: &Change| {
        !change.path.ends_with("fica.txt") && !change.path.ends_with("olá mundo.txt")
    };
    let changes = sandbox.repository.status().unwrap().changes;
    let changes: Vec<_> = changes.into_iter().filter(fica).collect();
    assert_eq!(changes.len(), 4);
    let before = bench.everything();
    bench.goes_back_and_forth(|engine| {
        assert_eq!(engine.discard(&changes).unwrap().label, "Descartar 4 arquivos");
        assert_eq!(sandbox.read("a.txt"), "preparado\n");
        assert_eq!(sandbox.read("sai.txt"), "um\n");
        assert!(!sandbox.path().join("nova/pasta/olá *.txt").exists());
        assert_eq!(sandbox.read("nova/pasta/olá mundo.txt"), "outro\n");
    });
    bench.engine.undo().unwrap();
    assert_eq!(bench.everything(), before);
    assert_eq!(sandbox.read("a.txt"), "depois\n");
    assert_eq!(sandbox.read("nova/pasta/olá *.txt"), "novo\n");
    assert_eq!(fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o755);
}

#[test]
fn discarding_leaves_no_empty_folders_and_follows_no_links() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Um");
    sandbox.write("uma/duas/nova.txt", "novo\n");
    std::os::unix::fs::symlink("a.txt", sandbox.path().join("elo")).unwrap();
    let changes = sandbox.repository.status().unwrap().changes;
    bench.engine.discard(&changes).unwrap();
    assert!(!sandbox.path().join("uma").exists());
    assert!(!sandbox.path().join("elo").is_symlink());
    assert_eq!(sandbox.read("a.txt"), "um\n");
    bench.engine.undo().unwrap();
    assert_eq!(sandbox.read("uma/duas/nova.txt"), "novo\n");
    assert!(sandbox.path().join("elo").is_symlink());
}

/// Undoing leaves it staged as empty, as there is no command to say again that it will come. What
/// was in it is there.
#[test]
fn discards_a_file_that_git_only_expects() {
    let bench = bench();
    bench.sandbox.write("dito.txt", "dito\n");
    bench.sandbox.git(&["add", "-N", "dito.txt"]);
    let changes = bench.sandbox.repository.status().unwrap().changes;
    assert_eq!(changes[0].kind, ChangeKind::Added);
    bench.engine.discard(&changes).unwrap();
    assert!(!bench.sandbox.path().join("dito.txt").exists());
    assert_eq!(bench.sandbox.repository.status().unwrap().changed_files(), 0);
    bench.engine.undo().unwrap();
    assert_eq!(bench.sandbox.read("dito.txt"), "dito\n");
}

#[test]
fn a_repository_inside_this_one_is_not_discarded() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Um");
    sandbox.write("a.txt", "dois\n");
    sandbox.git(&["init", "-q", "dentro"]);
    sandbox.write("dentro/b.txt", "um\n");
    let changes = sandbox.repository.status().unwrap().changes;
    assert_eq!(changes.len(), 2);
    assert!(matches!(bench.engine.discard(&changes), Err(GitError::NotAFile(_))));
    assert_eq!(sandbox.read("dentro/b.txt"), "um\n");
    assert_eq!(sandbox.read("a.txt"), "dois\n");
}

/// `a.txt` staged, `b.txt` not, `novo.txt` new and `sai.txt` staged to leave.
fn with_changes() -> Bench {
    let bench = bench();
    for name in ["a.txt", "b.txt", "sai.txt"] {
        bench.sandbox.commit(name, "um\n", name);
    }
    bench.sandbox.write("a.txt", "dois\n");
    bench.sandbox.git(&["add", "a.txt"]);
    bench.sandbox.git(&["rm", "-q", "sai.txt"]);
    bench.sandbox.write("b.txt", "dois\n");
    bench.sandbox.write("pasta/novo.txt", "novo\n");
    bench
}

fn stashes(bench: &Bench) -> Vec<crate::vcs::git::Stash> {
    bench.sandbox.repository.stashes().unwrap()
}

#[test]
fn puts_everything_away_and_brings_it_back() {
    let bench = with_changes();
    let before = bench.everything();
    bench.goes_back_and_forth(|engine| {
        assert_eq!(engine.stash("Tema", true, None).unwrap().label, "Guardar: Tema");
        assert_eq!(bench.sandbox.repository.status().unwrap().changed_files(), 0);
    });
    assert!(!bench.sandbox.path().join("pasta").exists());
    let hash = stashes(&bench)[0].hash.clone();
    bench.goes_back_and_forth(|engine| {
        engine.apply_stash(&hash, false).unwrap();
    });
    // The one that stays in the list is the only difference.
    assert_eq!(stashes(&bench).len(), 1);
    bench.engine.undo().unwrap();
    bench.goes_back_and_forth(|engine| {
        engine.apply_stash(&hash, true).unwrap();
    });
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("pasta/novo.txt"), "novo\n");
}

#[test]
fn new_files_only_go_when_asked() {
    let bench = with_changes();
    bench.engine.stash("", false, None).unwrap();
    assert_eq!(bench.sandbox.read("pasta/novo.txt"), "novo\n");
    assert_eq!(stashes(&bench)[0].message, "sai.txt");
    assert!(matches!(bench.engine.stash("", false, None), Err(GitError::NothingToStash)));
    bench.engine.stash("", true, None).unwrap();
}

#[test]
fn only_the_chosen_files_go() {
    let bench = with_changes();
    let status = || bench.sandbox.git(&["status", "--porcelain"]);
    let files = |bench: &Bench| bench.sandbox.repository.stash_files(&stashes(bench)[0]).unwrap();
    let chosen = ["b.txt", "pasta/novo.txt"].map(PathBuf::from);
    bench.goes_back_and_forth(|engine| {
        engine.stash("", true, Some(&chosen)).unwrap();
    });
    assert_eq!(files(&bench), chosen);
    assert_eq!(status(), "M  a.txt\nD  sai.txt\n");
    let chosen = [PathBuf::from("sai.txt")];
    bench.goes_back_and_forth(|engine| {
        engine.stash("", true, Some(&chosen)).unwrap();
    });
    assert_eq!(files(&bench), chosen);
    assert_eq!(status(), "M  a.txt\n");
    assert_eq!(bench.sandbox.read("sai.txt"), "um\n");
}

#[test]
fn a_dropped_stash_comes_back_to_its_place() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    for text in ["1", "2", "3"] {
        bench.sandbox.write("a.txt", text);
        bench.engine.stash(text, false, None).unwrap();
    }
    let messages = || stashes(&bench).into_iter().map(|it| it.message).collect::<Vec<_>>();
    let middle = stashes(&bench)[1].hash.clone();
    bench.goes_back_and_forth(|engine| {
        engine.drop_stash(&middle).unwrap();
        assert_eq!(messages(), ["3", "1"]);
    });
    assert!(matches!(bench.engine.drop_stash(&middle), Err(GitError::StashGone)));
    bench.engine.undo().unwrap();
    assert_eq!(messages(), ["3", "2", "1"]);
}

#[test]
fn a_stash_with_conflicts_stays_in_the_list() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "guardado\n");
    bench.engine.stash("", false, None).unwrap();
    bench.sandbox.commit("a.txt", "outro\n", "Outro");
    let hash = stashes(&bench)[0].hash.clone();
    bench.goes_back_and_forth(|engine| {
        engine.apply_stash(&hash, true).unwrap();
    });
    assert_eq!(bench.sandbox.repository.status().unwrap().conflicts.len(), 1);
    assert_eq!(stashes(&bench).len(), 1);
}

#[test]
fn a_stash_never_writes_over_other_changes() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "guardado\n");
    bench.sandbox.write("novo.txt", "guardado\n");
    bench.engine.stash("", true, None).unwrap();
    let hash = stashes(&bench)[0].hash.clone();
    bench.sandbox.write("a.txt", "mexido\n");
    let error = bench.engine.apply_stash(&hash, true);
    assert!(matches!(error, Err(GitError::WouldOverwrite(path)) if path == Path::new("a.txt")));
    assert_eq!(bench.sandbox.read("a.txt"), "mexido\n");
    bench.sandbox.write("a.txt", "um\n");
    bench.sandbox.write("novo.txt", "mexido\n");
    let error = bench.engine.apply_stash(&hash, true);
    assert!(matches!(error, Err(GitError::WouldOverwrite(path)) if path == Path::new("novo.txt")));
    assert_eq!(bench.sandbox.read("novo.txt"), "mexido\n");
    assert_eq!(stashes(&bench).len(), 1);
}

#[test]
fn ignores_exactly_what_was_asked() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Um");
    let names = ["#nota!", "fim ", "um*.log", "um1.log", "[a]\\b", "quebra\nde linha", "!não"];
    for name in names {
        sandbox.write(name, "novo\n");
    }
    sandbox.write("dentro/um*.log", "novo\n");
    let left = || {
        let changes = sandbox.repository.status().unwrap().changes;
        changes.into_iter().map(|it| it.path.display().to_string()).collect::<Vec<_>>()
    };
    let files = names.map(|name| Ignore::File(name.into()));
    let but_one: Vec<_> =
        files.into_iter().filter(|it| *it != Ignore::File("um1.log".into())).collect();
    bench.goes_back_and_forth(|engine| {
        engine.ignore(&but_one).unwrap();
    });
    assert_eq!(left(), [".gitignore", "dentro/um*.log", "um1.log"]);
    bench.engine.ignore(&[Ignore::Extension("log".into())]).unwrap();
    assert_eq!(left(), [".gitignore"]);
    sandbox.write("dentro/b.txt", "novo\n");
    sandbox.write("outra/dentro/b.txt", "novo\n");
    bench.engine.ignore(&[Ignore::Folder("dentro".into())]).unwrap();
    assert_eq!(left(), [".gitignore", "outra/dentro/b.txt"]);
}

#[test]
fn the_ignore_file_keeps_its_way() {
    let bench = bench();
    let file = |name: &str| Ignore::File(name.into());
    bench.sandbox.write(".gitignore", "*.o\r\nalvo");
    bench.engine.ignore(&[file("a"), file("a"), file("b")]).unwrap();
    assert_eq!(bench.sandbox.read(".gitignore"), "*.o\r\nalvo\r\n/a\r\n/b\r\n");
    bench.engine.ignore(&[file("a")]).unwrap();
    assert_eq!(bench.sandbox.read(".gitignore"), "*.o\r\nalvo\r\n/a\r\n/b\r\n");
    // This one brings it back, so it needs to be said again.
    bench.sandbox.write(".gitignore", "/a\n!a\n");
    bench.engine.ignore(&[file("a")]).unwrap();
    assert_eq!(bench.sandbox.read(".gitignore"), "/a\n!a\n/a\n");
}

#[test]
fn stops_tracking_and_keeps_the_file() {
    let bench = bench();
    bench.sandbox.commit("senha.txt", "um\n", "Um");
    bench.sandbox.write("senha.txt", "dois\n");
    bench.sandbox.git(&["add", "senha.txt"]);
    bench.sandbox.write("senha.txt", "três\n");
    bench.goes_back_and_forth(|engine| {
        engine.untrack(&["senha.txt".into()]).unwrap();
    });
    assert_eq!(bench.sandbox.read("senha.txt"), "três\n");
    assert_eq!(bench.sandbox.git(&["status", "--porcelain"]), "D  senha.txt\n?? .gitignore\n");
}

#[test]
fn an_edit_never_loses_what_someone_else_wrote() {
    let bench = bench();
    assert_eq!(bench.sandbox.repository.ignore_file().unwrap(), "");
    bench.engine.save_ignore_file("", "*.o\n").unwrap();
    assert_eq!(bench.sandbox.read(".gitignore"), "*.o\n");
    let error = bench.engine.save_ignore_file("", "*.a\n");
    assert!(matches!(error, Err(GitError::EditedElsewhere(_))));
    assert_eq!(bench.sandbox.read(".gitignore"), "*.o\n");
    fs::write(bench.sandbox.path().join(".gitignore"), b"\xff").unwrap();
    assert!(matches!(bench.sandbox.repository.ignore_file(), Err(GitError::NotText(_))));
}

/// What was done and cannot even be looked at does not stay.
#[test]
fn goes_back_when_there_is_no_way_to_see_what_was_done() {
    let bench = bench();
    bench.sandbox.commit("a.txt", "um\n", "Um");
    bench.sandbox.write("a.txt", "trabalho\n");
    let before = bench.everything();
    let path = bench.sandbox.path().join("a.txt");
    let files = ["a.txt", "novo.txt"].map(PathBuf::from);
    let result = bench.engine.perform("Estranho", &files, |runner| {
        runner.run(["rm", "-q", "--cached", "a.txt"])?;
        fs::remove_file(&path)?;
        // Not a file that can be copied.
        assert!(std::process::Command::new("mkfifo").arg(&path).status()?.success());
        bench.sandbox.write("novo.txt", "novo\n");
        Ok(())
    });
    assert_eq!(result.unwrap_err().code(), "not-a-file");
    assert_eq!(bench.everything(), before);
    assert_eq!(bench.sandbox.read("a.txt"), "trabalho\n");
    assert!(!bench.sandbox.path().join("novo.txt").exists());
    let entry = bench.engine.entries().unwrap().pop().unwrap();
    assert!(!entry.can_undo && entry.error.is_some());
}
