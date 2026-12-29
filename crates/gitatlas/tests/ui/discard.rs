//! Throwing changes away and getting them back (Atlas-017).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\ndois\ntrês\nquatro\ncinco\n", "Início");
    sandbox.write("a.txt", "UM\ndois\ntrês\nquatro\nCINCO\n");
    sandbox.write("pasta/b.txt", "novo\n");
    sandbox.write("pasta/c.txt", "novo\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

#[test]
fn a_file_goes_and_comes_back() {
    let (mut ui, sandbox) = open();
    ui.click("Novo b.txt");
    ui.shot("descartar");
    ui.click("Descartar b.txt");
    ui.wait_until("o arquivo sair", |ui| ui.shows("b.txt foi descartado."));
    assert!(!sandbox.path().join("pasta/b.txt").exists());
    ui.shot("descartado");
    ui.click("Desfazer isto");
    ui.wait_until("o arquivo voltar", |ui| ui.shows("Novo b.txt"));
    assert_eq!(sandbox.read("pasta/b.txt"), "novo\n");
}

#[test]
fn everything_goes_at_once() {
    let (mut ui, sandbox) = open();
    ui.click("Ferramentas das alterações");
    ui.shot("ferramentas-das-alteracoes");
    ui.click("Descartar tudo que não foi preparado");
    ui.wait_until("tudo sair", |ui| ui.shows("3 arquivos foram descartados."));
    assert_eq!(sandbox.repository.status().unwrap().changed_files(), 0);
    ui.click("Desfazer isto");
    ui.wait_until("tudo voltar", |ui| ui.shows("Alterações locais"));
    assert_eq!(sandbox.repository.status().unwrap().changed_files(), 3);
}

#[test]
fn the_keyboard_discards_what_is_selected() {
    let (mut ui, sandbox) = open();
    ui.click("Novo b.txt");
    ui.press("shift-down");
    ui.press("delete");
    ui.wait_until("os dois saírem", |ui| ui.shows("2 arquivos foram descartados."));
    assert!(!sandbox.path().join("pasta").exists());
    assert_eq!(sandbox.repository.status().unwrap().changed_files(), 1);
}

#[test]
fn only_a_block_goes() {
    let (mut ui, sandbox) = open();
    ui.click("Modificado a.txt");
    ui.wait_until("as diferenças abrirem", |ui| ui.shows("Descartar trecho 1"));
    ui.shot("descartar-trecho");
    ui.click("Descartar trecho 1");
    ui.wait_until("o trecho sair", |ui| ui.shows("Parte de a.txt foi descartada."));
    assert_eq!(sandbox.read("a.txt"), "um\ndois\ntrês\nquatro\nCINCO\n");
    ui.click("Desfazer isto");
    ui.wait_until("o trecho voltar", |_| {
        sandbox.read("a.txt") == "UM\ndois\ntrês\nquatro\nCINCO\n"
    });
}

#[test]
fn an_old_notice_does_not_undo_what_came_after() {
    let (mut ui, sandbox) = open();
    ui.click("Descartar b.txt");
    ui.wait_until("o arquivo sair", |ui| ui.shows("b.txt foi descartado."));
    ui.click("Preparar a.txt");
    ui.wait_until("o arquivo ser preparado", |ui| ui.shows("Retirar a.txt"));
    ui.click("Desfazer isto");
    ui.wait_until("o aviso aparecer", |ui| {
        ui.shows("Já houve outra operação depois desta. Desfaça a mais nova antes.")
    });
    assert!(ui.shows("Retirar a.txt"));
    assert!(!sandbox.path().join("pasta/b.txt").exists());
}

#[test]
fn what_is_staged_and_what_was_committed_have_nothing_to_discard() {
    let (mut ui, sandbox) = open();
    ui.click("Preparar tudo");
    ui.wait_until("tudo ser preparado", |ui| ui.shows("Retirar tudo"));
    assert!(!ui.shows("Descartar a.txt"));
    ui.click("Ferramentas das alterações");
    ui.click("Descartar tudo que não foi preparado");
    assert_eq!(sandbox.repository.status().unwrap().changed_files(), 3);
}
