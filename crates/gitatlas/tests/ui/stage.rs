//! Choosing what goes in the next commit (Atlas-014).

use std::path::PathBuf;

use gitatlas::views::repository::files::SectionKind;
use gitatlas_core::vcs::git::{Status, testing::Sandbox};
use gpui_kit::Modifiers;

use crate::common::Ui;

fn status(ui: &mut Ui) -> Status {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| repository.read(cx).status().clone())
}

/// The names of the files that are staged and of the ones that are not.
fn names(ui: &mut Ui) -> (Vec<String>, Vec<String>) {
    let status = status(ui);
    let names = |files: &[gitatlas_core::vcs::git::Change]| {
        files.iter().map(|change| change.path.display().to_string()).collect()
    };
    (names(&status.staged), names(&status.changes))
}

fn wait_for_staged(ui: &mut Ui, staged: &[&str]) {
    ui.wait_until(&format!("{staged:?} preparados"), |ui| names(ui).0 == staged);
}

/// Four files in two folders: changed, new, deleted and renamed.
fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.write("src/graph/theme.rs", "um\n");
    sandbox.write("assets/cores.json", "{}\n");
    sandbox.write("velho.txt", &"linha\n".repeat(20));
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Início"]);
    sandbox.write("src/graph/theme.rs", "dois\n");
    sandbox.write("src/graph/lanes.rs", "novo\n");
    std::fs::remove_file(sandbox.path().join("assets/cores.json")).unwrap();
    sandbox.git(&["mv", "velho.txt", "novo.txt"]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

#[test]
fn a_file_goes_and_comes_back() {
    let (mut ui, _sandbox) = open();
    ui.click("Preparar theme.rs");
    wait_for_staged(&mut ui, &["novo.txt", "src/graph/theme.rs"]);
    ui.shot("preparar");
    ui.click("Retirar theme.rs");
    wait_for_staged(&mut ui, &["novo.txt"]);
    // A renamed file goes with its two names.
    ui.click("Retirar novo.txt");
    wait_for_staged(&mut ui, &[]);
    assert_eq!(names(&mut ui).1.len(), 5);
}

#[test]
fn everything_at_once() {
    let (mut ui, _sandbox) = open();
    ui.click("Preparar tudo");
    let all = ["assets/cores.json", "novo.txt", "src/graph/lanes.rs", "src/graph/theme.rs"];
    wait_for_staged(&mut ui, &all);
    assert!(!ui.shows("Preparar tudo"));
    ui.click("Retirar tudo");
    wait_for_staged(&mut ui, &[]);
}

#[test]
fn a_folder_goes_with_what_is_in_it() {
    let (mut ui, _sandbox) = open();
    ui.click("Ver os arquivos por pasta");
    ui.click("Preparar a pasta src/graph");
    wait_for_staged(&mut ui, &["novo.txt", "src/graph/lanes.rs", "src/graph/theme.rs"]);
    ui.shot("preparar-árvore");
}

#[test]
fn several_with_the_mouse_and_with_the_keyboard() {
    let (mut ui, _sandbox) = open();
    ui.click("Apagado cores.json");
    ui.click_with("Modificado theme.rs", Modifiers::control());
    ui.shot("preparar-vários");
    // The button of one of them works for all of them.
    ui.click("Preparar theme.rs e mais 1");
    wait_for_staged(&mut ui, &["assets/cores.json", "novo.txt", "src/graph/theme.rs"]);
    ui.click("Apagado cores.json");
    ui.click_with("Modificado theme.rs", Modifiers::shift());
    ui.press("space");
    wait_for_staged(&mut ui, &[]);

    ui.click("Apagado cores.json");
    ui.press("shift-down shift-down");
    ui.press("space");
    ui.wait_until("três preparados", |ui| names(ui).0.len() == 3);
}

#[test]
fn a_conflict_is_marked_as_solved() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "base\n", "Base");
    sandbox.git(&["switch", "-q", "-c", "x"]);
    sandbox.commit("a.txt", "deles\n", "Deles");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "nosso\n", "Nosso");
    let merge = std::process::Command::new("git")
        .args(["merge", "-q", "x"])
        .current_dir(sandbox.path())
        .output();
    assert!(!merge.unwrap().status.success());
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    assert!(ui.shows("Conflito a.txt"));
    // Not with everything: someone has to look at it.
    assert!(!ui.shows("Preparar tudo"));
    sandbox.write("a.txt", "os dois\n");
    ui.click("Marcar a.txt como resolvido");
    wait_for_staged(&mut ui, &["a.txt"]);
}

#[test]
fn an_old_git_only_reads() {
    let (mut ui, _sandbox) = open();
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| {
        let old = gitatlas_core::vcs::git::GitVersion::parse("git version 2.17.0");
        repository.update(cx, |it, cx| it.set_read_only(old, cx));
    });
    ui.settle();
    assert!(!ui.shows("Preparar tudo") && !ui.shows("Preparar theme.rs"));
}

#[test]
fn the_selection_leaves_with_the_file() {
    let (mut ui, _sandbox) = open();
    ui.click("Modificado theme.rs");
    let repository = ui.repository().unwrap();
    let selected =
        |ui: &mut Ui| ui.with(|_, cx| repository.read(cx).files().read(cx).selected().cloned());
    let file = PathBuf::from("src/graph/theme.rs");
    assert_eq!(selected(&mut ui), Some((SectionKind::Unstaged, file)));
    ui.click("Preparar theme.rs");
    ui.wait_until("a seleção sair", |ui| selected(ui).is_none());
    assert!(!ui.shows("Fechar diferenças"));
}
