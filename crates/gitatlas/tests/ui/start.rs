//! Opening a repository from the start screen and the command line (Atlas-003).

use std::{fs, os::unix::fs::PermissionsExt as _, path::Path};

use crate::common::Ui;
use gitatlas_core::vcs::git::{Git, testing::Sandbox};

fn recents(ui: &mut Ui) -> Vec<String> {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| {
        let start = workspace.read(cx).start().read(cx);
        let names = start.entries().iter().map(|it| it.path.file_name().unwrap());
        names.map(|name| name.to_string_lossy().into_owned()).collect()
    })
}

/// A repository with this name inside the home of the window.
fn repository(ui: &Ui, name: &str) -> std::path::PathBuf {
    let folder = ui.dirs.home.join("Projetos").join(name);
    fs::create_dir_all(&folder).unwrap();
    let made = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .arg(&folder)
        .status()
        .unwrap();
    assert!(made.success());
    folder
}

#[test]
fn opens_a_folder_and_remembers_it() {
    let mut ui = Ui::new();
    let folder = repository(&ui, "loja");
    fs::create_dir(folder.join("src")).unwrap();
    // A folder inside it opens the whole repository.
    ui.open_folder(&folder.join("src"));
    assert!(ui.shows("Branch atual: main"));
    let mut ui = ui.reopen();
    assert_eq!(recents(&mut ui), ["loja"]);
    assert!(ui.shows("Abrir loja"));
    ui.click("Abrir loja");
    assert!(ui.shows("Branch atual: main"));
}

#[test]
fn recents_can_be_filtered_pinned_and_removed() {
    let mut ui = Ui::new();
    for name in ["loja", "site", "notas"] {
        let folder = repository(&ui, name);
        fs::write(folder.join("novo.txt"), "um\n").unwrap();
        ui.open_folder(&folder);
    }
    let mut ui = ui.reopen();
    assert_eq!(recents(&mut ui), ["notas", "site", "loja"]);
    ui.shot("inicio");
    ui.click("Fixar loja");
    assert_eq!(recents(&mut ui), ["loja", "notas", "site"]);
    assert!(ui.repository().is_none(), "fixar não abre");
    ui.click("Tirar site da lista");
    assert_eq!(recents(&mut ui), ["loja", "notas"]);

    ui.fill("recent-query", "NOT");
    assert!(ui.shows("Abrir notas") && !ui.shows("Abrir loja"));
    ui.press("enter");
    assert!(ui.shows("Branch atual: main"));
}

#[test]
fn says_when_the_folder_is_not_a_repository() {
    let mut ui = Ui::new();
    let folder = ui.folder().join("fotos");
    fs::create_dir(&folder).unwrap();
    ui.open_folder(&folder);
    assert!(ui.repository().is_none());
    assert!(ui.shows(&format!("{} não é um repositório Git.", folder.display())));
    ui.open_folder(Path::new("/nowhere"));
    assert!(ui.shows("/nowhere não existe."));
    assert!(recents(&mut ui).is_empty());
    ui.shot("não-é-repositório");
}

#[test]
fn the_command_line_opens_a_repository() {
    let sandbox = Sandbox::new();
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Ui::open_with(dir, Git::default(), 1440., Some(sandbox.path().into()));
    assert!(ui.shows("Branch atual: main"));
}

/// A `git` that says it is another version.
fn git_with_version(folder: &Path, version: &str) -> Git {
    let program = folder.join("git-antigo");
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = version ] && echo git version {version} && exit\nexec git \"$@\"\n"
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    Git::new(program)
}

#[test]
fn an_old_git_only_reads() {
    let sandbox = Sandbox::new();
    let dir = tempfile::tempdir().unwrap();
    let git = git_with_version(dir.path(), "2.19.4");
    let mut ui = Ui::open(dir, git, 1440.);
    ui.open_folder(sandbox.path());
    assert!(ui.shows("Só leitura: o Git 2.19.4 é antigo demais"));
}

#[test]
fn says_when_git_is_missing() {
    let mut ui = Ui::open(tempfile::tempdir().unwrap(), Git::new("/nowhere/git"), 1440.);
    assert!(ui.shows("Git não encontrado: instale o Git para usar o GitAtlas"));
    ui.shot("sem-git");
}
