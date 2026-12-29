//! What is different between two points (Atlas-027).

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::Modifiers;

use crate::common::Ui;

/// On `main`, two commits ahead of where `tema` left it with one of its own.
fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.git(&["switch", "-qc", "tema"]);
    sandbox.commit("cores/tema.txt", "escuro\n", "Tema");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "dois\n", "Dois");
    sandbox.commit("a.txt", "três\n", "Três");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox)
}

#[test]
fn shows_what_each_branch_has_that_the_other_does_not() {
    let (mut ui, sandbox) = open();
    ui.right_click("tema");
    ui.click("Comparar com main");
    ui.wait_until("a comparação", |ui| ui.shows("2 commits só em main, 1 só em tema"));
    assert!(ui.shows("Só em main, 2") && ui.shows("Só em tema, 1"));
    ui.click("Modificado a.txt");
    ui.wait_until("as diferenças", |ui| ui.shows("Fechar diferenças"));
    ui.shot("comparar");

    ui.click("Trocar os lados");
    ui.wait_until("os lados trocados", |ui| ui.shows("1 commit só em tema, 2 só em main"));

    // One of its commits, and back.
    ui.click("Ver o commit Tema");
    ui.wait_until("o commit", |ui| ui.shows("Painel: Commit"));
    ui.click("Voltar à comparação");
    assert!(ui.shows("1 commit só em tema, 2 só em main"));

    // It follows the branches.
    sandbox.commit("b.txt", "novo\n", "Quatro");
    ui.wait_until("o commit novo", |ui| ui.shows("1 commit só em tema, 3 só em main"));

    ui.click("Fechar comparação");
    ui.wait_until("sair", |ui| ui.shows("Painel: Commit"));
    assert!(!ui.shows("Voltar à comparação"));
}

/// The first seven letters of the hash, as the panel shows them.
fn short(sandbox: &Sandbox, revision: &str) -> String {
    sandbox.git(&["rev-parse", revision])[..7].to_owned()
}

#[test]
fn compares_two_commits_of_the_history() {
    let (mut ui, sandbox) = open();
    let (first, last) = (short(&sandbox, "main~2"), short(&sandbox, "main"));
    let ahead = format!("{last} tem 2 commits a mais");
    let ask = "Escolha no histórico o outro commit. Pelo teclado, vá até ele com as setas e use \
               Enter.";
    ui.right_click("Commit: Início");
    ui.click("Comparar com outro commit");
    ui.wait_until("a pergunta", |ui| ui.shows(ask));
    ui.shot("comparar-com-outro");
    ui.click("Commit: Três");
    ui.wait_until("a comparação", |ui| ui.shows(&ahead));
    let chosen = |ui: &mut Ui| {
        let history = ui.history();
        ui.with(|_, cx| history.read(cx).chosen().len())
    };
    assert_eq!(chosen(&mut ui), 2);

    // Another one ends it, when the comparison does not list it.
    ui.click("Commit: Tema");
    ui.wait_until("o commit", |ui| ui.shows("Painel: Commit"));
    assert!(!ui.shows("Voltar à comparação"));

    // Going through the list does not choose.
    ui.right_click("Commit: Início");
    ui.click("Comparar com outro commit");
    ui.wait_until("a pergunta", |ui| ui.shows(ask));
    ui.press("home");
    assert!(ui.shows(ask));
    ui.press("enter");
    ui.wait_until("a comparação", |ui| ui.shows(&ahead));

    // The two at once, from the oldest to the newest.
    ui.click("Commit: Três");
    ui.click_with("Commit: Início", Modifiers::control());
    ui.right_click("Commit: Três");
    ui.click("Comparar os 2 commits");
    ui.wait_until("a comparação", |ui| ui.shows(&ahead));
    assert!(ui.shows(&format!("Só em {last}, 2")) && !ui.shows(&format!("Só em {first}, 0")));
}

#[test]
fn compares_with_the_files_as_they_are_now() {
    let (mut ui, sandbox) = open();
    sandbox.write("novo.txt", "novo\n");
    ui.wait_until("as alterações", |ui| ui.shows("Alterações locais"));
    ui.right_click("Commit: Início");
    ui.click("Comparar com os meus arquivos");
    let about = "O que mudou desde este ponto, com o que ainda não tem commit.";
    ui.wait_until("a comparação", |ui| ui.shows(about));
    ui.click("Novo novo.txt");
    ui.shot("comparar-com-arquivos");
    sandbox.write("outro.txt", "outro\n");
    ui.wait_until("o outro arquivo", |ui| ui.shows("Novo outro.txt"));
    std::fs::remove_file(sandbox.path().join("novo.txt")).unwrap();
    ui.wait_until("sair da lista", |ui| !ui.shows("Novo novo.txt"));
}
