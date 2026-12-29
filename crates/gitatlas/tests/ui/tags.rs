//! Tags: making, sending and deleting them (Atlas-026).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

fn open() -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Um");
    let server = sandbox.with_server();
    sandbox.commit("a.txt", "dois\n", "Dois");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn there(sandbox: &Sandbox) -> usize {
    sandbox.git(&["ls-remote", "--tags", "--refs", "origin"]).lines().count()
}

#[test]
fn marks_a_commit_and_takes_it_back() {
    let (mut ui, sandbox, _server) = open();
    ui.right_click("Commit: Um");
    ui.click("Criar tag aqui");
    ui.type_text("v1");
    ui.press("enter");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("A tag v1 foi criada."));
    assert_eq!(sandbox.git(&["log", "-1", "--format=%s", "v1"]), "Um\n");
    assert_eq!(sandbox.git(&["cat-file", "-t", "v1"]), "commit\n");
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| sandbox.git(&["tag"]).is_empty());
}

#[test]
fn makes_one_with_a_message_and_sends_it() {
    let (mut ui, sandbox, _server) = open();
    ui.press("ctrl-shift-t");
    ui.type_text("v 1");
    ui.press("enter");
    let problem = "\"v 1\" não serve como nome de tag. Use letras, números, - _ . e / sem espaços.";
    ui.wait_until("o problema aparecer", |ui| ui.shows(problem));
    ui.fill("tag-name", "v1.0.0");
    ui.click("Mensagem da tag");
    ui.type_text("Primeira versão");
    ui.press("enter");
    ui.type_text("Com tudo.");
    ui.click("Enviar para origin");
    ui.shot("criar-tag");
    ui.click("Criar tag");
    let told = "A tag v1.0.0 foi criada e enviada para origin.";
    ui.wait_until("a mensagem aparecer", |ui| ui.shows(told));
    let message = sandbox.git(&["tag", "-l", "--format=%(contents)", "v1.0.0"]);
    assert_eq!(message.trim(), "Primeira versão\nCom tudo.");
    assert_eq!(there(&sandbox), 1);
}

#[test]
fn sends_and_deletes_from_the_menu() {
    let (mut ui, sandbox, _server) = open();
    sandbox.git(&["tag", "v1"]);
    ui.wait_until("a tag aparecer", |ui| ui.shows("v1"));
    ui.right_click("v1");
    ui.shot("menu-tag");
    ui.click("Enviar tag");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("A tag v1 foi enviada para origin."));
    assert_eq!(there(&sandbox), 1);

    ui.click("v1");
    ui.press("delete");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Excluir tag"));
    ui.click("Excluir também do origin, para todos. Isto não dá para desfazer.");
    ui.shot("excluir-tag");
    ui.click("Excluir tag");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("A tag v1 foi excluída daqui e do origin."));
    assert_eq!((there(&sandbox), sandbox.git(&["tag"])), (0, String::new()));
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| sandbox.git(&["tag"]) == "v1\n");
}

#[test]
fn the_toolbar_marks_what_is_checked_out() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Tag");
    ui.type_text("v2");
    ui.click("Criar tag");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("A tag v2 foi criada."));
    assert_eq!(sandbox.git(&["log", "-1", "--format=%s", "v2"]), "Dois\n");
}
