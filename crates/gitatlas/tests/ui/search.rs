//! Finding commits (Atlas-010).

use gitatlas::views::repository::history::Selection;
use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

fn sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("src/frete.rs", "um\n", "Calcula o frete");
    sandbox.commit("LEIAME.md", "um\n", "Escreve o leia-me");
    sandbox.commit("src/frete.rs", "dois\n", "Correção do frete");
    sandbox.commit("a.txt", "um\n", "Outra coisa");
    sandbox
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
fn finds_marks_and_goes_around_with_the_keyboard() {
    let sandbox = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.press("ctrl-k");
    ui.type_text("frete");
    ui.wait_until("a busca", |ui| ui.shows("2 commits"));
    assert!(ui.shows("Commit: Correção do frete, encontrado") && ui.shows("Commit: Outra coisa"));
    // Searching does not change what is selected. Going to a result does.
    assert_eq!(selected(&mut ui), "Outra coisa");
    ui.press("enter");
    assert_eq!(selected(&mut ui), "Correção do frete");
    assert!(ui.shows("1 de 2"));
    ui.shot("busca");
    ui.press("enter");
    assert_eq!(selected(&mut ui), "Calcula o frete");
    ui.press("enter");
    assert_eq!(selected(&mut ui), "Correção do frete");
    ui.press("shift-enter");
    assert_eq!(selected(&mut ui), "Calcula o frete");
    ui.press("escape");
    assert!(ui.shows("Commit: Correção do frete") && !ui.shows("2 de 2"));
    // The keyboard is back in the list.
    ui.press("up");
    assert_eq!(selected(&mut ui), "Escreve o leia-me");
}

#[test]
fn filters_are_written_by_the_menu_and_go_together() {
    let sandbox = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.press("ctrl-f");
    ui.type_text("correcao");
    ui.click("Filtros da busca");
    ui.shot("busca-filtros");
    ui.click("Arquivo ou pasta");
    ui.type_text("src/");
    ui.wait_until("a busca", |ui| ui.shows("1 commit"));
    assert!(ui.shows("Commit: Correção do frete, encontrado"));
    ui.type_text(" autor:bruno");
    ui.wait_until("a busca", |ui| ui.shows("Nenhum"));
}

#[test]
fn a_date_that_is_not_one_is_explained() {
    let sandbox = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.press("ctrl-k");
    ui.type_text("desde:ontem");
    assert!(ui.shows("“ontem” não é uma data. Escreva como 31/12/2026."));
    ui.click("Limpar busca");
    assert!(!ui.shows("“ontem” não é uma data. Escreva como 31/12/2026."));
}
