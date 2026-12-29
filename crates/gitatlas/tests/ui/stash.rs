//! Putting changes away and bringing them back (Atlas-019).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.commit("b.txt", "um\n", "Segundo");
    sandbox.write("a.txt", "dois\n");
    sandbox.write("b.txt", "dois\n");
    sandbox.write("novo.txt", "novo\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

fn changed(sandbox: &Sandbox) -> usize {
    sandbox.repository.status().unwrap().changed_files()
}

fn messages(sandbox: &Sandbox) -> Vec<String> {
    sandbox.repository.stashes().unwrap().into_iter().map(|it| it.message).collect()
}

/// Everything goes, with this message.
fn stash(ui: &mut Ui, message: &str) {
    ui.click("Guardar");
    ui.type_text(message);
    ui.press("enter");
    ui.wait_until("as alterações saírem", |ui| ui.shows(&format!("{message}, stash")));
}

#[test]
fn everything_goes_with_a_message_and_comes_back() {
    let (mut ui, sandbox) = open();
    ui.click("Guardar");
    ui.type_text("Tema: escuro");
    ui.shot("guardar");
    ui.press("enter");
    ui.wait_until("as alterações saírem", |ui| ui.shows("As alterações foram guardadas."));
    assert_eq!((changed(&sandbox), messages(&sandbox)), (0, vec!["Tema: escuro".into()]));
    // In the panel and in the graph.
    assert!(ui.shows("Stashes, 1") && ui.shows("Commit: Tema: escuro"));
    ui.click("Tema: escuro, stash");
    ui.wait_until("o stash abrir", |ui| ui.shows("Novo novo.txt"));
    ui.click("Novo novo.txt");
    ui.wait_until("as diferenças abrirem", |ui| ui.shows("Fechar diferenças"));
    ui.shot("stash");
    ui.click("Aplicar");
    ui.wait_until("as alterações voltarem", |ui| ui.shows("Alterações locais"));
    assert_eq!((changed(&sandbox), messages(&sandbox).len()), (3, 1));
}

#[test]
fn new_files_can_stay() {
    let (mut ui, sandbox) = open();
    ui.click("Guardar");
    ui.click("Incluir arquivos novos");
    ui.click("Guardar alterações");
    ui.wait_until("as alterações saírem", |ui| ui.shows("Stashes, 1"));
    assert_eq!(changed(&sandbox), 1);
}

#[test]
fn only_the_selected_files_go() {
    let (mut ui, sandbox) = open();
    ui.click("Modificado a.txt");
    ui.press("shift-down");
    ui.click("Guardar");
    ui.click("Só os 2 selecionados");
    ui.shot("guardar-escolhidos");
    ui.click("Guardar alterações");
    ui.wait_until("as alterações saírem", |ui| ui.shows("Stashes, 1"));
    assert_eq!(sandbox.git(&["status", "--porcelain"]), "?? novo.txt\n");
}

#[test]
fn a_stash_is_taken_out_or_dropped() {
    let (mut ui, sandbox) = open();
    stash(&mut ui, "Um");
    ui.click("Um, stash");
    ui.wait_until("o stash abrir", |ui| ui.shows("Aplicar e tirar da lista"));
    ui.click("Aplicar e tirar da lista");
    ui.wait_until("o stash sair", |ui| ui.shows("Stashes, 0"));
    assert_eq!(changed(&sandbox), 3);
    stash(&mut ui, "Dois");
    ui.right_click("Dois, stash");
    ui.shot("stash-menu");
    // The last one.
    ui.press("up enter");
    ui.wait_until("o stash sair", |ui| ui.shows("Stashes, 0"));
    assert_eq!((changed(&sandbox), messages(&sandbox).len()), (0, 0));
    ui.click("Desfazer: Descartar stash: Dois");
    ui.wait_until("o stash voltar", |ui| ui.shows("Dois, stash"));
}

#[test]
fn tells_about_conflicts_and_keeps_the_stash() {
    let (mut ui, sandbox) = open();
    stash(&mut ui, "Um");
    sandbox.commit("a.txt", "outro\n", "Outro");
    ui.click("Um, stash");
    ui.wait_until("o stash abrir", |ui| ui.shows("Aplicar e tirar da lista"));
    ui.click("Aplicar e tirar da lista");
    ui.wait_until("o aviso aparecer", |ui| {
        ui.shows("Há conflitos com o que está nos arquivos. O stash continua na lista.")
    });
    assert_eq!(messages(&sandbox).len(), 1);
}

#[test]
fn there_is_nothing_to_put_away_without_changes() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Guardar");
    assert!(!ui.shows("Guardar alterações"));
}
