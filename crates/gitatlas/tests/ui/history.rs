//! The graph of commits (Atlas-006).

use gitatlas::views::repository::history::Selection;
use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// The subject of the selected commit.
fn selected(ui: &mut Ui) -> String {
    let history = ui.history();
    ui.with(|_, cx| {
        let history = history.read(cx);
        match history.selected() {
            None => "nada".into(),
            Some(Selection::Local) => "alterações locais".into(),
            Some(Selection::Commit(hash)) => {
                let found = history.commits().iter().find(|commit| commit.hash == *hash);
                found.unwrap().subject.clone()
            }
        }
    })
}

/// Branches that come and go, a tag and a server.
fn sandbox() -> (Sandbox, tempfile::TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Escreve a constituição do projeto");
    sandbox.git(&["tag", "v0.1.0"]);
    sandbox.git(&["switch", "-q", "-c", "feature/Atlas-002"]);
    sandbox.commit("b.txt", "um\n", "Painéis lembram o tamanho");
    sandbox.commit("b.txt", "dois\n", "Adiciona o tema claro");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "dois\n", "Lê a versão do Git instalado");
    sandbox.git(&[
        "merge",
        "-q",
        "--no-ff",
        "-m",
        "Merge da feature/Atlas-002",
        "feature/Atlas-002",
    ]);
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-q", "-c", "fix/abas"]);
    sandbox.commit("c.txt", "um\n", "Mantém a aba quando a pasta some");
    sandbox.git(&["switch", "-q", "-c", "feature/Atlas-006", "main"]);
    sandbox.commit("d.txt", "um\n", "Calcula as colunas do grafo por página");
    (sandbox, server)
}

#[test]
fn shows_every_branch_and_walks_with_the_keyboard() {
    let (sandbox, _server) = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    assert!(ui.shows("Commit: Mantém a aba quando a pasta some"));
    assert!(!ui.shows("Alterações locais"));
    ui.click("Commit: Merge da feature/Atlas-002");
    assert_eq!(selected(&mut ui), "Merge da feature/Atlas-002");
    ui.press("down");
    assert_eq!(selected(&mut ui), "Lê a versão do Git instalado");
    ui.press("end");
    assert_eq!(selected(&mut ui), "Escreve a constituição do projeto");
    ui.press("down home up");
    assert_eq!(selected(&mut ui), "Calcula as colunas do grafo por página");
}

#[test]
fn local_changes_are_the_first_row() {
    let (sandbox, _server) = sandbox();
    sandbox.write("a.txt", "três\n");
    sandbox.write("novo.txt", "um\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    assert_eq!(selected(&mut ui), "alterações locais");
    ui.shot("histórico");
    ui.press("down");
    assert_eq!(selected(&mut ui), "Calcula as colunas do grafo por página");
}

#[test]
fn a_repository_without_commits_says_so() {
    let sandbox = Sandbox::new();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    let history = ui.history();
    assert!(ui.with(|_, cx| history.read(cx).commits().is_empty()));
}
