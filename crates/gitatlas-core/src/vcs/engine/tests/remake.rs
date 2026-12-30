//! Commits made again where they are.

use super::{
    super::{
        super::git::{Block, Message, Pieces},
        Part,
    },
    *,
};

/// With a merge at the top: `Um`, `Dois`, `Três` on `main`, and `Lado` that came from `Dois`.
fn history() -> (Bench, Vec<String>) {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.commit("a.txt", "um\n", "Um\n\nCorpo");
    sandbox.commit("a.txt", "dois\n", "Dois");
    sandbox.git(&["checkout", "-qb", "lado"]);
    sandbox.commit("lado.txt", "lado\n", "Lado");
    sandbox.git(&["checkout", "-q", "main"]);
    sandbox.commit("a.txt", "três\n", "Três");
    sandbox.git(&["merge", "-q", "--no-ff", "-m", "Junta", "lado"]);
    let hashes = ["HEAD", "HEAD~1", "HEAD~2", "HEAD~3"];
    let hashes = hashes.map(|it| sandbox.git(&["rev-parse", it]).trim().to_owned());
    (bench, hashes.to_vec())
}

/// Each commit with its author, its files, and what is above it.
fn graph(bench: &Bench) -> String {
    bench.sandbox.git(&["log", "--topo-order", "--graph", "--format=%s"])
}

fn tree(bench: &Bench, revision: &str) -> String {
    bench.sandbox.git(&["rev-parse", &format!("{revision}^{{tree}}")])
}

#[test]
fn the_message_of_an_old_commit_changes_and_nothing_else() {
    let (bench, hashes) = history();
    let sandbox = &bench.sandbox;
    // Local changes, staged or not, are not in the way.
    sandbox.write("a.txt", "preparado\n");
    bench.stage(&["a.txt"]).unwrap();
    sandbox.write("a.txt", "solto\n");
    let (before, content) = (graph(&bench), tree(&bench, "HEAD"));
    let status = sandbox.git(&["status", "--porcelain"]);
    bench.goes_back_and_forth(|engine| {
        let entry = engine.reword(&hashes[0], &hashes[2], "Segundo\n\nCom corpo").unwrap().entry;
        assert_eq!((entry.label.as_str(), entry.can_undo), ("Editar mensagem: Segundo", true));
    });
    assert_eq!(graph(&bench), before.replace("Dois", "Segundo"));
    assert_eq!(tree(&bench, "HEAD"), content);
    assert_eq!(sandbox.git(&["status", "--porcelain"]), status);
    assert_eq!(sandbox.git(&["log", "-1", "--format=%b", "HEAD~2"]).trim(), "Com corpo");
    assert_eq!(sandbox.git(&["rev-parse", "HEAD~3"]).trim(), hashes[3]);
    assert_eq!(sandbox.git(&["symbolic-ref", "HEAD"]).trim(), "refs/heads/main");
}

#[test]
fn even_the_first_commit_and_a_merge_get_another_message() {
    let (bench, hashes) = history();
    bench.engine.reword(&hashes[0], &hashes[3], "Primeiro").unwrap();
    let tip = bench.sandbox.git(&["rev-parse", "HEAD"]).trim().to_owned();
    bench.engine.reword(&tip, &tip, "Traz lado").unwrap();
    let graph = graph(&bench);
    assert!(graph.contains("Primeiro") && graph.contains("Traz lado"));
    assert!(!graph.contains("Um") && !graph.contains("Junta"));
}

#[test]
fn nothing_is_done_when_it_would_not_be_what_the_user_saw() {
    let (bench, hashes) = history();
    let before = bench.everything();
    let moved = bench.engine.reword(&hashes[1], &hashes[2], "Outra");
    assert!(matches!(moved, Err(GitError::BranchMoved)));
    let empty = bench.engine.reword(&hashes[0], &hashes[2], " \n");
    assert!(matches!(empty, Err(GitError::NoTitle)));
    bench.sandbox.git(&["checkout", "-q", "--detach", &hashes[3]]);
    let away = bench.engine.reword(&hashes[3], &hashes[1], "Outra");
    assert!(matches!(away, Err(GitError::NotInBranch(_))));
    bench.sandbox.git(&["checkout", "-q", "main"]);
    assert_eq!(bench.everything(), before);
}

#[test]
fn neighbours_become_one_with_the_oldest_author() {
    let (bench, hashes) = history();
    let sandbox = &bench.sandbox;
    let date = sandbox.git(&["log", "-1", "--format=%ad", &hashes[3]]);
    let content = tree(&bench, "HEAD");
    bench.goes_back_and_forth(|engine| {
        let remade = engine.join(&hashes[0], &hashes[2..], "Um e dois").unwrap();
        assert_eq!(remade.entry.label, "Juntar 2 commits");
        let new = |revision: &str| sandbox.git(&["rev-parse", revision]).trim().to_owned();
        assert_eq!(remade.commits[&hashes[0]], new("HEAD"));
        assert_eq!(remade.commits[&hashes[1]], new("HEAD~1"));
        assert_eq!(remade.commits[&hashes[2]], new("HEAD~2"));
        assert_eq!(remade.commits[&hashes[3]], new("HEAD~2"));
    });
    assert_eq!(tree(&bench, "HEAD"), content);
    assert_eq!(sandbox.git(&["log", "--format=%s", "HEAD~2"]).trim(), "Um e dois");
    assert_eq!(sandbox.git(&["log", "-1", "--format=%ad", "HEAD~2"]), date);
    assert_eq!(tree(&bench, "HEAD~2"), tree(&bench, &hashes[2]));
    assert_eq!(sandbox.git(&["rev-list", "--count", "HEAD"]).trim(), "4");
}

fn message(title: &str) -> Message {
    Message { title: title.into(), body: String::new() }
}

/// Everything in this block of a file.
fn lines(Block { old, new }: &Block) -> Lines {
    Lines { old: old.clone().collect(), new: new.clone().collect() }
}

#[test]
fn a_commit_is_divided_by_files_and_by_lines() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    let line = |at: usize| format!("linha {at}\n");
    let text: String = (1..=20).map(line).collect();
    sandbox.commit("a.txt", &text, "Base");
    sandbox.commit("some.txt", "some\n", "Outro");
    let changed = text.replace("linha 2\n", "dois\n").replace("linha 18\n", "dezoito\n");
    sandbox.write("a.txt", &changed);
    sandbox.write("novo.txt", "novo\n");
    sandbox.git(&["rm", "-q", "some.txt"]);
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Tudo"]);
    let commit = sandbox.git(&["rev-parse", "HEAD"]).trim().to_owned();
    sandbox.commit("b.txt", "b\n", "Depois");
    let draft = sandbox.repository.split_draft(&commit).unwrap();
    assert_eq!((draft.files.len(), draft.plan.after), (3, 1));
    let whole = |name: &str| {
        let change = draft.files.iter().find(|it| it.path.ends_with(name)).unwrap().clone();
        Part { change, lines: None }
    };
    let change = whole("a.txt").change;
    let Pieces { patch, pieces } = sandbox.repository.pieces(&commit, &change).unwrap();
    assert_eq!(pieces.len(), 2);
    let part = Part { change, lines: Some((patch, lines(&pieces[1].block))) };
    let parts = [part, whole("some.txt"), whole("novo.txt")];
    let content = tree(&bench, "HEAD");
    bench.goes_back_and_forth(|engine| {
        let messages = [&message("Um"), &message("Dois")];
        engine.split(&draft.plan.tip, &commit, &parts, messages).unwrap();
    });
    assert_eq!(tree(&bench, "HEAD"), content);
    let titles = sandbox.git(&["log", "--format=%s"]);
    assert_eq!(titles, "Depois\nDois\nUm\nOutro\nBase\n");
    let first = sandbox.git(&["show", "HEAD~2:a.txt"]);
    assert_eq!(first, text.replace("linha 18\n", "dezoito\n"));
    assert_eq!(sandbox.git(&["ls-tree", "--name-only", "HEAD~2"]), "a.txt\nnovo.txt\n");
    assert_eq!(sandbox.git(&["diff", "--name-only", "HEAD~2", "HEAD~1"]), "a.txt\n");
}

#[test]
fn a_renamed_file_goes_with_its_first_lines() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    let text: String = (1..=20).map(|at| format!("linha {at}\n")).collect();
    sandbox.commit("velho ç.txt", &text, "Base");
    sandbox.git(&["mv", "velho ç.txt", "novo ç.txt"]);
    let changed = text.replace("linha 2\n", "dois\n").replace("linha 18\n", "dezoito\n");
    sandbox.commit("novo ç.txt", &changed, "Muda");
    let draft = sandbox.repository.split_draft("HEAD").unwrap();
    let commit = draft.plan.tip.clone();
    let change = draft.files[0].clone();
    assert_eq!(change.kind, ChangeKind::Renamed);
    let Pieces { patch, pieces } = sandbox.repository.pieces(&commit, &change).unwrap();
    let part = Part { change, lines: Some((patch, lines(&pieces[0].block))) };
    let messages = [&message("Um"), &message("Dois")];
    bench.engine.split(&commit, &commit, &[part], messages).unwrap();
    assert_eq!(sandbox.git(&["ls-tree", "-z", "--name-only", "HEAD~1"]), "novo ç.txt\0");
    let first = sandbox.git(&["show", "HEAD~1:novo ç.txt"]);
    assert_eq!(first, text.replace("linha 2\n", "dois\n"));
}

#[test]
fn neither_part_may_be_empty_and_the_first_commit_can_be_divided() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    sandbox.write("a.txt", "a\n");
    sandbox.write("b.txt", "b\n");
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Base"]);
    let draft = sandbox.repository.split_draft("HEAD").unwrap();
    let commit = &draft.plan.tip;
    let part = |at: usize| Part { change: draft.files[at].clone(), lines: None };
    let messages = [&message("Um"), &message("Dois")];
    for parts in [vec![], vec![part(0), part(1)]] {
        let empty = bench.engine.split(commit, commit, &parts, messages);
        assert!(matches!(empty, Err(GitError::EmptyPart)));
    }
    bench.engine.split(commit, commit, &[part(1)], messages).unwrap();
    assert_eq!(sandbox.git(&["ls-tree", "--name-only", "HEAD~1"]), "b.txt\n");
    assert_eq!(sandbox.git(&["log", "--format=%s"]), "Dois\nUm\n");
}

#[test]
fn the_ones_after_it_stay_as_they_were() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    let base = sandbox.commit_hash("a.txt", "um\n", "Um");
    // Its text is in another encoding.
    fs::write(sandbox.path().join("mensagem"), b"A\xe7\xe3o\n").unwrap();
    let old = "i18n.commitEncoding=ISO-8859-1";
    sandbox.git(&["-c", old, "commit", "-q", "--allow-empty", "-F", "mensagem"]);
    sandbox.write("mensagem", "\n\n  Título com espaços  \n\n# Não é um comentário\n\n\n");
    let author = ["--author=Zé d'Água <ze@exemplo.com>", "--date=1000000000 -0330"];
    let [name, date] = author;
    let as_it_is = "--cleanup=verbatim";
    sandbox.git(&["commit", "-q", "--allow-empty", as_it_is, name, date, "-F", "mensagem"]);
    fs::remove_file(sandbox.path().join("mensagem")).unwrap();
    let look = || sandbox.git(&["log", "-2", "--format=%an|%ae|%ad|%T|%B|"]);
    let (before, tip) = (look(), sandbox.git(&["rev-parse", "HEAD"]).trim().to_owned());
    assert!(before.contains("Ação") && before.contains("# Não é"));
    bench.engine.reword(&tip, &base, "Outro").unwrap();
    assert_eq!(look(), before);
    assert_eq!(sandbox.git(&["log", "-1", "--format=%s", "HEAD~2"]).trim(), "Outro");
    sandbox.git(&["fsck", "--strict"]);
}

#[test]
fn an_old_commit_that_git_would_not_write_today_is_not_in_the_way() {
    for who in ["A <a@a> 1300000000 +51800", "A <a@a <b>> 1300000000 +0000", "<a@a> -1 +0000"] {
        let bench = bench();
        let sandbox = &bench.sandbox;
        let base = sandbox.commit_hash("a.txt", "um\n", "Um");
        let tree = tree(&bench, "HEAD");
        let old = format!("tree {tree}parent {base}\nauthor {who}\ncommitter {who}\n\nVelho\n");
        sandbox.write("velho", &old);
        let old = sandbox.git(&["hash-object", "-t", "commit", "-w", "--literally", "velho"]);
        fs::remove_file(sandbox.path().join("velho")).unwrap();
        sandbox.git(&["reset", "-q", "--hard", old.trim()]);
        let tip = sandbox.commit_hash("a.txt", "dois\n", "Dois");
        bench.engine.reword(&tip, &base, "Outro").unwrap();
        assert_eq!(sandbox.git(&["log", "--format=%s"]).trim(), "Dois\nVelho\nOutro");
        let old = sandbox.git(&["cat-file", "commit", "HEAD~1"]);
        assert!(old.contains(&format!("author {who}\n")), "{old}");
    }
}

#[test]
fn a_commit_with_many_after_it_takes_a_moment() {
    let bench = bench();
    let sandbox = &bench.sandbox;
    let base = sandbox.commit_hash("a.txt", "um\n", "Um");
    let mut history = String::new();
    for at in 1..=500 {
        let parent = if at == 1 { format!("from {base}\n") } else { String::new() };
        let who = "Ana <ana@exemplo.com> 1700000000 +0000";
        let title = format!("Commit {at}");
        history += &format!(
            "commit refs/heads/longa\ncommitter {who}\ndata {}\n{title}\n{parent}M 100644 inline b.txt\ndata {}\n{at}\n",
            title.len(),
            at.to_string().len()
        );
    }
    let mut command = sandbox.repository.command();
    command.args(["fast-import", "--quiet"]);
    sandbox.repository.finish(command, history.as_bytes()).unwrap();
    sandbox.git(&["switch", "-q", "longa"]);
    let tip = sandbox.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let entry = bench.engine.reword(&tip, &base, "Outro").unwrap().entry;
    assert_eq!(sandbox.git(&["rev-list", "--count", "HEAD"]).trim(), "501");
    assert_eq!(sandbox.git(&["log", "-1", "--format=%s", "HEAD~500"]).trim(), "Outro");
    // One for each would take several seconds.
    assert!(entry.commands.len() < 10, "{}", entry.commands.len());
}

#[test]
fn a_new_message_goes_through_the_hook_of_the_user() {
    let (bench, hashes) = history();
    let sandbox = &bench.sandbox;
    sandbox.write("b.txt", "um\n");
    sandbox.git(&["add", "b.txt"]);
    let tip = &sandbox.commit_hash("a.txt", "quatro\n", "Quatro");
    sandbox.hook(
        ".git/hooks/commit-msg",
        "grep -q Atlas- \"$1\" || { echo falta o ticket >&2; exit 1; }\necho Visto >> \"$1\"",
    );
    let before = bench.everything();
    let part = Part {
        change: Change { path: "a.txt".into(), original: None, kind: ChangeKind::Modified },
        lines: None,
    };
    let (good, bad) = (message("Atlas-1: um"), message("Um"));
    let refused = [
        bench.engine.reword(tip, &hashes[2], "Um"),
        bench.engine.join(tip, &hashes[2..], "Um"),
        bench.engine.split(tip, tip, &[part], [&good, &bad]),
    ];
    for refused in refused {
        let error = refused.unwrap_err();
        assert!(error.to_string().contains("falta o ticket"), "{error}");
    }
    assert_eq!(bench.everything(), before);
    bench.engine.reword(tip, &hashes[2], "Atlas-1: um").unwrap();
    let body = sandbox.git(&["log", "-1", "--format=%B", "HEAD~3"]);
    assert_eq!(body.trim(), "Atlas-1: um\nVisto");
    // The ones after it were not written now.
    assert_eq!(sandbox.git(&["log", "-1", "--format=%B"]).trim(), "Quatro");
}
