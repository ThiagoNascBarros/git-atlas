//! Taking a branch over another, and the same without the mouse (Atlas-024).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// On `main`. `tema` has a commit that is not in `main`, and `velha` is behind.
fn open() -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    let server = sandbox.with_server();
    sandbox.git(&["branch", "velha"]);
    sandbox.git(&["switch", "-qc", "tema"]);
    sandbox.commit("tema.txt", "tema\n", "Tema");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("b.txt", "main\n", "Principal");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn drag(ui: &mut Ui, from: &str, to: &str) {
    let (from, to) = (ui.bounds(from).center(), ui.bounds(to).center());
    ui.drag(from, to);
}

fn title(sandbox: &Sandbox, branch: &str) -> String {
    sandbox.git(&["log", "-1", "--format=%s", branch]).trim().to_owned()
}

#[test]
fn a_branch_let_go_over_another_asks_what_to_do() {
    let (mut ui, sandbox, _server) = open();
    let (from, to) = (ui.bounds("tema, só aqui").center(), ui.bounds("velha, só aqui").center());
    ui.take(from, to);
    ui.shot("arrastando-branch");
    ui.let_go(to);
    ui.wait_until("o menu abrir", |ui| ui.shows("Mesclar tema em velha"));
    assert!(ui.shows("tema sobre velha"));
    ui.shot("arrastar-branch");
    ui.click("Não fazer nada");
    assert!(!ui.shows("Mesclar tema em velha"));

    drag(&mut ui, "tema, só aqui", "velha, só aqui");
    ui.wait_until("o menu abrir", |ui| ui.shows("Avançar velha até tema"));
    ui.click("Avançar velha até tema");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("velha avançou até tema."));
    assert_eq!(
        (title(&sandbox, "velha"), title(&sandbox, "HEAD")),
        ("Tema".into(), "Principal".into())
    );
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| title(&sandbox, "velha") == "Início");
}

#[test]
fn a_label_of_the_graph_goes_over_a_branch_of_the_list() {
    let (mut ui, sandbox, _server) = open();
    drag(&mut ui, "tema, neste computador", "main, atual, 1 para enviar");
    ui.wait_until("o menu abrir", |ui| ui.shows("Mesclar tema em main"));
    // Both have commits of their own.
    ui.click("Avançar main até tema");
    assert_eq!(title(&sandbox, "main"), "Principal");
    ui.click("Mesclar tema em main");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Criar um commit de merge"));
    ui.press("enter");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("tema foi mesclada em main."));
}

#[test]
fn the_current_branch_is_rebased_over_the_other() {
    let (mut ui, sandbox, _server) = open();
    drag(&mut ui, "main, atual, 1 para enviar", "tema, só aqui");
    ui.wait_until("o menu abrir", |ui| ui.shows("Rebasear main sobre tema"));
    ui.shot("arrastar-rebasear");
    // Without the mouse, from the first one: joining, which cannot only move, is next.
    ui.press("down");
    ui.press("down");
    ui.press("enter");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Rebase interativo"));
    ui.press("enter");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("1 commit refeito sobre tema."));
    assert_eq!(title(&sandbox, "main"), "Principal");
    assert_eq!(title(&sandbox, "main~1"), "Tema");
}

#[test]
fn escape_closes_the_menu_and_a_branch_does_not_go_over_itself() {
    let (mut ui, sandbox, _server) = open();
    drag(&mut ui, "tema, só aqui", "velha, só aqui");
    ui.wait_until("o menu abrir", |ui| ui.shows("tema sobre velha"));
    ui.press("escape");
    assert!(!ui.shows("tema sobre velha"));
    drag(&mut ui, "tema, neste computador", "tema, só aqui");
    assert!(!ui.shows("tema sobre tema"));
    assert_eq!(title(&sandbox, "velha"), "Início");
}

#[test]
fn the_keyboard_joins_any_two_branches() {
    let (mut ui, sandbox, _server) = open();
    ui.click("tema, só aqui");
    ui.press("shift-f10");
    assert!(ui.shows("Mesclar em outra branch"));
    ui.shot("menu-pelo-teclado");
    ui.click("Mesclar em outra branch");
    ui.click("velha");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Criar um commit de merge"));
    ui.press("enter");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("tema foi mesclada em velha."));
    assert_eq!(title(&sandbox, "velha"), "Merge branch 'tema' into velha");
}

#[test]
fn the_history_opens_its_menu_from_the_keyboard() {
    let (mut ui, _sandbox, _server) = open();
    ui.click("main, branch atual, neste computador");
    ui.press("shift-f10");
    assert!(ui.shows("Criar branch aqui"));
    ui.press("escape");
    assert!(!ui.shows("Criar branch aqui"));
}

#[test]
fn the_toolbar_shows_what_can_be_joined() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Escolher o que mesclar");
    assert!(ui.shows("Mesclar em main"));
    ui.shot("mesclar-pela-barra");
    ui.click("tema");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Criar um commit de merge"));
    ui.click("Mesclar");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("tema foi mesclada em main."));
    assert_eq!(title(&sandbox, "main"), "Merge branch 'tema'");
}
