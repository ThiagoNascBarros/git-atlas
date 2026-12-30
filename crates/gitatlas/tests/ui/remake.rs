//! Writing the message of a commit again, joining several and dividing one (Atlas-039).

use gitatlas::views::repository::history::Selection;
use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::Modifiers;

use crate::common::Ui;

/// On `main`, with four commits. The last one changes two places of `src/lista.rs`, and makes a
/// file. The first two were sent.
fn open() -> (Ui, Sandbox, tempfile::TempDir) {
    let sandbox = Sandbox::new();
    let text: String = (1..=30).map(|at| format!("let linha_{at} = {at};\n")).collect();
    sandbox.commit("src/lista.rs", &text, "Lista as branches");
    sandbox.commit("a.txt", "a\n", "Mostra a branch atual");
    let server = sandbox.with_server();
    sandbox.commit("b.txt", "b\n", "Abre a pasta");
    let text = text.replace("let linha_3 = 3;\n", "let linha_3 = 33;\nlet outra = 1;\n");
    sandbox.write("src/lista.rs", &text.replace("let linha_25 = 25;\n", ""));
    sandbox.write("src/novo.rs", "fn novo() {}\n");
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Separa locais e remotas\n\nCom a contagem."]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn titles(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "--format=%s"]).trim().replace('\n', ", ")
}

const START: &str =
    "Separa locais e remotas, Abre a pasta, Mostra a branch atual, Lista as branches";

#[test]
fn an_old_message_is_written_again_and_comes_back() {
    let (mut ui, sandbox, _server) = open();
    sandbox.write("a.txt", "meu\n");
    ui.click("Commit: Mostra a branch atual");
    ui.press("f2");
    ui.wait_until("abrir", |ui| ui.shows("Título"));
    let hash = sandbox.git(&["rev-parse", "--short=7", "HEAD~2"]);
    assert!(ui.shows(&format!(
        "O commit {} e o que veio depois dele são refeitos, com hashes novos.",
        hash.trim()
    )));
    assert!(ui.shows(
        "Há commits aqui que já foram enviados. Enviar de novo vai pedir para substituir a branch \
         no remoto."
    ));
    ui.press("ctrl-a");
    ui.type_text("Mostra onde o jr trabalha");
    ui.press("enter");
    ui.type_text("Na barra de baixo.");
    ui.shot("editar-mensagem");
    ui.press("ctrl-enter");
    ui.wait_until("salvar", |ui| ui.shows("Mensagem salva."));
    let changed = START.replace("Mostra a branch atual", "Mostra onde o jr trabalha");
    assert_eq!(titles(&sandbox), changed);
    let body = sandbox.git(&["log", "-1", "--format=%b", "HEAD~2"]);
    assert_eq!(body.trim(), "Na barra de baixo.");
    assert_eq!(sandbox.read("a.txt"), "meu\n");
    // The same commit goes on open, with its new hash.
    let new = Selection::Commit(sandbox.git(&["rev-parse", "HEAD~2"]).trim().to_owned());
    ui.wait_until("ler o histórico", |ui| ui.shows("Commit: Mostra onde o jr trabalha"));
    ui.settle();
    let history = ui.history();
    assert_eq!(ui.with(|_, cx| history.read(cx).selected().cloned()), Some(new));
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| titles(&sandbox) == START);
}

#[test]
fn neighbours_are_joined_and_others_are_not() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Commit: Separa locais e remotas");
    ui.click_with("Commit: Mostra a branch atual", Modifiers::control());
    ui.press("ctrl-j");
    let refused = "Só dá para juntar commits seguidos, um logo depois do outro.";
    ui.wait_until("recusar", |ui| ui.shows(refused));
    ui.click("Commit: Separa locais e remotas");
    ui.press("shift-down");
    ui.right_click("Commit: Abre a pasta");
    ui.shot("menu-juntar");
    ui.click("Juntar 2 commits");
    ui.wait_until("abrir", |ui| ui.shows("Título do commit novo"));
    assert!(ui.shows("O commit novo fica com a data e o autor do mais antigo."));
    ui.shot("juntar-commits");
    ui.click("Juntar");
    ui.wait_until("juntar", |ui| ui.shows("2 commits juntados em um."));
    assert_eq!(titles(&sandbox), "Abre a pasta, Mostra a branch atual, Lista as branches");
    let body = sandbox.git(&["log", "-1", "--format=%b"]);
    assert_eq!(body.trim(), "Separa locais e remotas\n\nCom a contagem.");
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| titles(&sandbox) == START);
}

#[test]
fn a_commit_is_divided_by_file_and_by_part() {
    let (mut ui, sandbox, _server) = open();
    let tree = sandbox.git(&["rev-parse", "HEAD^{tree}"]);
    ui.right_click("Commit: Separa locais e remotas");
    ui.shot("menu-refazer");
    ui.click("Dividir commit");
    ui.wait_until("abrir", |ui| ui.shows("Trecho 1 vai no commit 2"));
    // With nothing chosen, the button does nothing.
    ui.click("Dividir em 2");
    assert!(ui.shows("Marque pelo menos um arquivo ou trecho para este commit."));
    ui.fill("split-title-1", "Separa as locais");
    ui.fill("split-title-2", "Separa as remotas");
    ui.click("Trecho 1 no commit 1");
    assert!(ui.shows("Trecho 1 vai no commit 1") && ui.shows("Trecho 2 vai no commit 2"));
    ui.click("novo.rs vai no commit 1");
    assert!(!ui.shows("Novo novo.rs no commit 2") && ui.shows("Modificado lista.rs no commit 2"));
    ui.shot("dividir-commit");
    ui.click("Dividir em 2");
    ui.wait_until("dividir", |ui| ui.shows("Commit dividido em 2."));
    assert!(titles(&sandbox).starts_with("Separa as remotas, Separa as locais, Abre a pasta"));
    assert_eq!(sandbox.git(&["rev-parse", "HEAD^{tree}"]), tree);
    let second = sandbox.git(&["show", "--format=%b", "--unified=0", "HEAD"]);
    assert!(second.contains("Com a contagem.") && second.contains("-let linha_25 = 25;"));
    assert!(!second.contains("outra") && !second.contains("novo"));
    ui.wait_until("sair", |ui| !ui.shows("Dividir em 2"));
    // The shortcuts go on without a click.
    ui.press("ctrl-z");
    ui.wait_until("voltar", |_| titles(&sandbox) == START);
}

#[test]
fn the_keyboard_chooses_files_and_leaves() {
    let (mut ui, sandbox, _server) = open();
    ui.right_click("Commit: Separa locais e remotas");
    ui.click("Dividir commit");
    ui.wait_until("abrir", |ui| ui.shows("Novo novo.rs no commit 2"));
    ui.press("down");
    ui.press("space");
    assert!(!ui.shows("Novo novo.rs no commit 2"));
    ui.press("space");
    assert!(ui.shows("Novo novo.rs no commit 2"));
    ui.press("escape");
    ui.wait_until("sair", |ui| !ui.shows("Dividir em 2"));
    assert_eq!(titles(&sandbox), START);
    // The list of commits has the keyboard again.
    ui.press("down");
    let next = Selection::Commit(sandbox.git(&["rev-parse", "HEAD~1"]).trim().to_owned());
    let history = ui.history();
    assert_eq!(ui.with(|_, cx| history.read(cx).selected().cloned()), Some(next));
    ui.right_click("Commit: Separa locais e remotas");
    ui.click("Dividir commit");
    ui.wait_until("abrir", |ui| ui.shows("Novo novo.rs no commit 2"));
    ui.fill("split-title-1", "Separa as locais");
    ui.click("Cancelar");
    ui.wait_until("sair", |ui| !ui.shows("Dividir em 2"));
    ui.press("ctrl-b");
    ui.wait_until("o atalho", |ui| ui.shows("Nome da branch"));
}
