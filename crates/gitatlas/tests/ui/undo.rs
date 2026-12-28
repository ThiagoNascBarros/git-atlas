//! Undoing, redoing and the journal of what was done (Atlas-018).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.write("a.txt", "dois\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

fn staged(sandbox: &Sandbox) -> usize {
    sandbox.repository.status().unwrap().staged.len()
}

#[test]
fn the_buttons_say_what_they_do() {
    let (mut ui, sandbox) = open();
    assert!(ui.shows("Nada para desfazer") && ui.shows("Nada para refazer"));
    ui.click("Preparar a.txt");
    ui.wait_until("o botão acender", |ui| ui.shows("Desfazer: Preparar a.txt"));
    ui.shot("desfazer");
    ui.click("Desfazer: Preparar a.txt");
    ui.wait_until("voltar", |ui| ui.shows("Refazer: Preparar a.txt"));
    assert!(ui.shows("Nada para desfazer"));
    assert_eq!(staged(&sandbox), 0);
    ui.click("Refazer: Preparar a.txt");
    ui.wait_until("ir", |ui| ui.shows("Desfazer: Preparar a.txt"));
    assert_eq!(staged(&sandbox), 1);
}

#[test]
fn the_keyboard_undoes_a_commit() {
    let (mut ui, sandbox) = open();
    ui.click("Preparar a.txt");
    ui.wait_until("o arquivo ser preparado", |ui| ui.shows("Retirar a.txt"));
    ui.fill("commit-title", "Dois");
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o commit sair", |ui| ui.shows("Desfazer: Commit: Dois"));
    ui.click("Commit: Dois");
    let count = || sandbox.git(&["rev-list", "--count", "HEAD"]).trim().to_owned();
    ui.press("ctrl-z");
    ui.wait_until("o commit voltar", |ui| ui.shows("Refazer: Commit: Dois"));
    assert_eq!((count().as_str(), staged(&sandbox)), ("1", 1));
    ui.press("ctrl-shift-z");
    ui.wait_until("o commit ir", |ui| ui.shows("Desfazer: Commit: Dois"));
    assert_eq!((count().as_str(), staged(&sandbox)), ("2", 0));
}

#[test]
fn in_a_field_the_keyboard_undoes_the_text() {
    let (mut ui, sandbox) = open();
    ui.click("Preparar a.txt");
    ui.wait_until("o arquivo ser preparado", |ui| ui.shows("Retirar a.txt"));
    ui.fill("commit-title", "Título");
    assert!(ui.shows("6 de 72 letras no título"));
    ui.press("ctrl-z");
    assert!(!ui.shows("6 de 72 letras no título"));
    ui.press("ctrl-shift-z");
    assert!(ui.shows("6 de 72 letras no título"));
    // With nothing left to undo in the text, it still does not reach the repository.
    ui.press("ctrl-z ctrl-z ctrl-z");
    assert!(ui.shows("Desfazer: Preparar a.txt"));
    assert_eq!(staged(&sandbox), 1);
}

#[test]
fn refuses_when_the_repository_changed_outside() {
    let (mut ui, sandbox) = open();
    ui.click("Preparar a.txt");
    ui.wait_until("o botão acender", |ui| ui.shows("Desfazer: Preparar a.txt"));
    sandbox.git(&["commit", "-q", "-m", "Pelo terminal"]);
    ui.click("Desfazer: Preparar a.txt");
    ui.wait_until("o aviso aparecer", |ui| {
        ui.shows("O repositório mudou fora do GitAtlas depois de \"Preparar a.txt\". Para não perder nada, nada foi alterado.")
    });
    assert_eq!(sandbox.git(&["log", "-1", "--format=%s"]).trim(), "Pelo terminal");
}

#[test]
fn the_journal_shows_the_exact_commands() {
    let (mut ui, sandbox) = open();
    ui.click("Preparar a.txt");
    ui.wait_until("o botão acender", |ui| ui.shows("Desfazer: Preparar a.txt"));
    ui.press("ctrl-z");
    ui.wait_until("voltar", |ui| ui.shows("Refazer: Preparar a.txt"));
    // One that does not work.
    sandbox.write(".git/index.lock", "");
    ui.click("Preparar a.txt");
    ui.wait_until("o erro aparecer", |ui| {
        ui.click("Diário de operações");
        let is_there = ui.shows("Preparar a.txt, não deu certo");
        if !is_there {
            ui.press("escape");
        }
        is_there
    });
    assert!(ui.shows("Desfazer: Preparar a.txt, feito"));
    let command = "git -c core.fsmonitor=false update-index --add --remove --replace -z --stdin";
    assert!(!ui.shows(command));
    ui.click("Preparar a.txt, feito");
    assert!(ui.shows(command));
    ui.click("Preparar a.txt, não deu certo");
    ui.shot("diario");
    ui.press("escape");
    assert!(!ui.shows("Preparar a.txt, feito"));
}
