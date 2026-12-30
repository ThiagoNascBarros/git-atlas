//! The panel of branches and tags (Atlas-009).

use gitatlas::views::repository::history::Selection;
use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

fn sandbox() -> (Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.git(&["tag", "v0.1.0"]);
    sandbox.git(&["branch", "develop"]);
    sandbox.commit("a.txt", "dois\n", "Grafo");
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-qc", "feature/interface/Atlas-006-um-nome-comprido"]);
    sandbox.commit("a.txt", "três\n", "Cores");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "quatro\n", "Lista");
    (sandbox, server)
}

fn selected(ui: &mut Ui) -> String {
    let history = ui.history();
    ui.with(|_, cx| {
        let history = history.read(cx);
        let Some(Selection::Commit(hash)) = history.selected() else { return String::new() };
        let commit = history.commits().iter().find(|commit| commit.hash == *hash);
        commit.map_or_else(String::new, |commit| commit.subject.clone())
    })
}

#[test]
fn a_reference_goes_to_its_commit() {
    let (sandbox, _server) = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    assert!(ui.shows("main, atual, 1 para enviar") && ui.shows("origin/main"));
    ui.click("v0.1.0");
    assert_eq!(selected(&mut ui), "Início");
    ui.click("develop, só aqui");
    ui.press("down");
    assert_eq!(selected(&mut ui), "Cores");
    ui.shot("referências");
}

#[test]
fn closed_groups_are_remembered() {
    let (sandbox, _server) = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("origin, 1");
    assert!(!ui.shows("origin/main"));
    let mut ui = ui.reopen();
    assert!(ui.shows("origin, 1") && !ui.shows("origin/main") && ui.shows("develop, só aqui"));
    // With the keyboard, from the title.
    ui.click("origin, 1");
    assert!(ui.shows("origin/main"));
    ui.press("left");
    assert!(!ui.shows("origin/main"));
    ui.press("right");
    assert!(ui.shows("origin/main"));
}

#[test]
fn the_filter_finds_and_enter_goes() {
    let (sandbox, _server) = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.fill("reference-query", "atlas");
    assert!(
        ui.shows("feature/interface/Atlas-006-um-nome-comprido, só aqui")
            && !ui.shows("develop, só aqui")
    );
    assert!(!ui.shows("Tags, 1"));
    ui.press("enter");
    assert_eq!(selected(&mut ui), "Cores");
    ui.fill("reference-query", "nada disso");
    assert!(!ui.shows("Locais, 3"));
}
