use std::{fs, os::unix::fs::PermissionsExt as _};

use super::*;
use crate::vcs::git::{Change, ChangeKind, DiffSource, GitError, testing::Sandbox};

/// A merge that stopped in `src/a.txt`.
fn stopped() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("src/a.txt", "um\n", "Início");
    sandbox.git(&["checkout", "-qb", "outra"]);
    sandbox.commit("src/a.txt", "entrada\n", "Entrada");
    sandbox.git(&["checkout", "-q", "main"]);
    sandbox.commit("src/a.txt", "atual\n", "Atual");
    sandbox.git_stops(&["merge", "outra"]);
    sandbox
}

fn custom(command: &str) -> Tool {
    Tool::of_command(command).unwrap()
}

/// A program that writes its arguments in `out` of the folder it runs in.
fn program(sandbox: &Sandbox) -> PathBuf {
    let path = sandbox.path().join(".git/programa");
    fs::write(&path, "#!/bin/sh\nfor it in \"$@\"; do echo \"$it\"; done > out\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn read(sandbox: &Sandbox, settings: &ToolSettings) -> Toolbox {
    Toolbox::of(&sandbox.repository, settings)
}

#[test]
fn a_command_gets_the_three_versions_and_writes_the_result() {
    let sandbox = stopped();
    let tool = custom(r#"cat "$LOCAL" "$BASE" "$REMOTE" > "$MERGED""#);
    let merge = Errand::Merge("src/a.txt".into());
    assert!(tool.open(&sandbox.repository, &merge).unwrap());
    assert_eq!(sandbox.read("src/a.txt"), "atual\num\nentrada\n");
    // The rest is for GitAtlas, that tells it is solved and can go back.
    assert!(!sandbox.git(&["ls-files", "--unmerged"]).is_empty());
    let names = custom(r#"basename "$LOCAL" > "$MERGED"; basename "$REMOTE" >> "$MERGED""#);
    names.open(&sandbox.repository, &merge).unwrap();
    assert_eq!(sandbox.read("src/a.txt"), "a_LOCAL.txt\na_REMOTE.txt\n");
}

#[test]
fn what_git_has_is_run_as_git_runs_it() {
    let sandbox = stopped();
    sandbox.git(&["config", "merge.tool", "minha"]);
    sandbox.git(&["config", "mergetool.minha.cmd", r#"cp "$REMOTE" "$MERGED""#]);
    let tools = read(&sandbox, &ToolSettings::default());
    assert_eq!(tools.git_merge.setting, Some(("merge.tool", "minha".to_owned())));
    // Without one to compare, Git uses the same.
    assert_eq!(tools.git_compare.setting, Some(("merge.tool", "minha".to_owned())));
    let tool = tools.merge.unwrap();
    assert_eq!((tool.name(), &*tool.place()), ("minha", "no minha"));
    assert_eq!(tools.mergers.first(), Some(&tool));
    assert!(tool.open(&sandbox.repository, &Errand::Merge("src/a.txt".into())).unwrap());
    assert_eq!(sandbox.read("src/a.txt"), "entrada\n");

    sandbox.git(&["config", "diff.tool", "outra"]);
    sandbox.git(&["config", "difftool.outra.cmd", "true"]);
    sandbox.git(&["config", "merge.guitool", "janela"]);
    let tools = read(&sandbox, &ToolSettings::default());
    assert_eq!(tools.git_merge.setting, Some(("merge.guitool", "janela".to_owned())));
    // Git does not know how to run it.
    assert_eq!(tools.git_merge.tool, None);
    assert_eq!(tools.merge, None);
    sandbox.git(&["config", "--unset", "merge.guitool"]);
    let tools = read(&sandbox, &ToolSettings::default());
    assert_eq!(tools.git_compare.setting, Some(("diff.tool", "outra".to_owned())));
    assert_eq!(tools.compare.unwrap().name(), "outra");
}

#[test]
fn a_known_tool_is_found_where_git_was_told_and_gets_its_arguments() {
    let sandbox = stopped();
    let program = program(&sandbox);
    sandbox.git(&["config", "mergetool.meld.path", program.to_str().unwrap()]);
    sandbox.git(&["config", "mergetool.meld.hasOutput", "true"]);
    let setting = ToolSetting { choice: ToolChoice::Meld, command: String::new() };
    let tools = read(&sandbox, &ToolSettings { merge: setting.clone(), compare: setting });
    assert!(tools.installed.contains(&ToolChoice::Meld));
    let tool = tools.merge.unwrap();
    assert_eq!(tool.place(), "no Meld");
    // It closes without changing the file, which is not a failure to open... except so soon.
    tool.open(&sandbox.repository, &Errand::Merge("src/a.txt".into())).unwrap_err();
    let out = sandbox.read("out");
    let ends = ["src/a.txt", "a_LOCAL.txt", "a_BASE.txt", "a_REMOTE.txt"];
    assert_eq!(out.lines().count(), ends.len(), "{out}");
    assert!(out.lines().zip(ends).all(|(line, end)| line.ends_with(end)), "{out}");
}

#[test]
fn one_of_the_terminal_is_told_apart() {
    let sandbox = Sandbox::new();
    sandbox.git(&["config", "merge.tool", "vimdiff"]);
    let tools = read(&sandbox, &ToolSettings::default());
    assert!(tools.git_merge.needs_terminal() && tools.git_merge.tool.is_none());
}

#[test]
fn compares_the_versions_of_each_place() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.commit("a.txt", "dois\n", "Dois");
    let head = sandbox.git(&["rev-parse", "HEAD"]).trim().to_owned();
    sandbox.write("a.txt", "três\n");
    sandbox.git(&["add", "."]);
    sandbox.write("a.txt", "quatro\n");
    let out = sandbox.path().join(".git/out");
    let command = format!(r#"cat "$LOCAL" "$REMOTE" > {}"#, out.display());
    let compare = |source: DiffSource| {
        custom(&command).open(&sandbox.repository, &Errand::Compare(source)).unwrap();
        fs::read_to_string(&out).unwrap()
    };
    let change = |kind| Change { path: "a.txt".into(), original: None, kind };
    let modified = change(ChangeKind::Modified);
    assert_eq!(compare(DiffSource::Unstaged(modified.clone())), "três\nquatro\n");
    assert_eq!(compare(DiffSource::Staged(modified.clone())), "dois\ntrês\n");
    let commit = DiffSource::Commit { hash: head, change: modified };
    assert_eq!(compare(commit), "um\ndois\n");
    assert_eq!(compare(DiffSource::Unstaged(change(ChangeKind::Untracked))), "quatro\n");
    // The one in the folder can be changed there.
    let write = custom(r#"echo cinco > "$REMOTE""#);
    let source = DiffSource::Unstaged(change(ChangeKind::Modified));
    assert!(write.open(&sandbox.repository, &Errand::Compare(source)).unwrap());
    assert_eq!(sandbox.read("a.txt"), "cinco\n");
}

#[test]
fn the_versions_have_the_line_endings_of_the_folder() {
    let sandbox = Sandbox::new();
    sandbox.write(".gitattributes", "*.txt text eol=crlf\n");
    sandbox.commit("a.txt", "um\r\n", "Início");
    sandbox.write("a.txt", "dois\r\n");
    let tool = custom(r#"cat "$LOCAL" > out"#);
    let change = Change { path: "a.txt".into(), original: None, kind: ChangeKind::Modified };
    tool.open(&sandbox.repository, &Errand::Compare(DiffSource::Unstaged(change))).unwrap();
    assert_eq!(sandbox.read("out"), "um\r\n");
}

#[test]
fn the_editors_get_what_they_know_how_to_open() {
    let sandbox = stopped();
    let program = program(&sandbox);
    let root = sandbox.repository.root().display().to_string();
    let open = |way: Way, errand: Errand| {
        Tool { name: "x".into(), way }.open(&sandbox.repository, &errand).unwrap();
        sandbox.read("out")
    };
    let path = PathBuf::from("src/a.txt");
    let vs_code = || Way::VsCode(program.clone());
    let olaria = || Way::Olaria(program.clone());
    assert_eq!(open(vs_code(), Errand::Edit(path.clone())), format!("{root}/src/a.txt\n"));
    assert_eq!(open(olaria(), Errand::Edit(path.clone())), format!("{root}\n"));
    assert_eq!(open(olaria(), Errand::Merge(path.clone())), format!("{root}\n"));
    let merge = open(vs_code(), Errand::Merge(path));
    let ends = ["--wait", "--merge", "a_REMOTE.txt", "a_LOCAL.txt", "a_BASE.txt", "src/a.txt"];
    assert!(merge.lines().zip(ends).all(|(line, end)| line.ends_with(end)), "{merge}");
    assert_eq!(merge.lines().count(), ends.len());
}

#[test]
fn tells_why_it_did_not_open() {
    let sandbox = stopped();
    let open = |tool: Tool, path: &str| {
        tool.open(&sandbox.repository, &Errand::Merge(path.into())).unwrap_err()
    };
    let error = open(custom("programa-que-nao-existe \"$MERGED\""), "src/a.txt");
    assert!(
        matches!(&error, GitError::ToolFailed { place, said }
        if place == "no programa-que-nao-existe" && said.contains("not found")),
        "{error}"
    );
    let error = open(custom("true"), "outro.txt");
    assert!(matches!(error, GitError::NoConflict(_)));
    assert_eq!(Tool::of_command("  "), None);
}

#[test]
fn only_lines_can_be_joined() {
    let sandbox = stopped();
    sandbox.git(&["merge", "--abort"]);
    sandbox.git(&["checkout", "-q", "outra"]);
    sandbox.git(&["rm", "-q", "src/a.txt"]);
    sandbox.git(&["commit", "-qm", "Apaga"]);
    sandbox.git(&["checkout", "-q", "main"]);
    sandbox.git_stops(&["merge", "outra"]);
    let error = custom("true").open(&sandbox.repository, &Errand::Merge("src/a.txt".into()));
    assert!(matches!(error, Err(GitError::NotLines(_))));
}
