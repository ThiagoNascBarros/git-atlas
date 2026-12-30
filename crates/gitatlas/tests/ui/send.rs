//! Making a commit and sending it in one go (Atlas-079).

use std::os::unix::fs::PermissionsExt as _;

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

const SEND: &str = "Confirmar 1 arquivo e enviar";

/// With `a.txt` staged, `c.txt` not, and `main` as it is on the server.
fn open(before: impl FnOnce(&Sandbox, &TempDir)) -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    let server = sandbox.with_server();
    sandbox.write("a.txt", "dois\n");
    sandbox.git(&["add", "a.txt"]);
    sandbox.write("c.txt", "um\n");
    before(&sandbox, &server);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    ui.wait_until("o servidor chegar", |ui| ui.shows(SEND));
    (ui, sandbox, server)
}

fn tip(sandbox: &Sandbox, name: &str) -> String {
    sandbox.git(&["rev-parse", name]).trim().to_owned()
}

fn title(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%s"]).trim().to_owned()
}

#[test]
fn the_commit_goes_to_the_server() {
    let (mut ui, sandbox, _server) = open(|_, _| {});
    // Without a title there is no commit.
    ui.click(SEND);
    assert_eq!(title(&sandbox), "Início");
    ui.fill("commit-title", "feat: cores do tema");
    ui.shot("confirmar-e-enviar");
    ui.click(SEND);
    ui.wait_until("ir", |ui| ui.shows("main foi enviada para origin."));
    assert_eq!(title(&sandbox), "feat: cores do tema");
    assert_eq!(tip(&sandbox, "main"), tip(&sandbox, "origin/main"));
    ui.shot("confirmado-e-enviado");
}

#[test]
fn a_new_branch_goes_with_the_keyboard() {
    let (mut ui, sandbox, _server) = open(|sandbox, _| {
        sandbox.git(&["switch", "-q", "-c", "feature/nova"]);
    });
    ui.fill("commit-title", "Novo");
    ui.press("ctrl-shift-enter");
    ui.wait_until("ir", |ui| ui.shows("feature/nova agora está em origin."));
    assert_eq!(tip(&sandbox, "feature/nova"), tip(&sandbox, "origin/feature/nova"));
}

#[test]
fn without_sending_it_stays_here() {
    let (mut ui, sandbox, _server) = open(|_, _| {});
    let before = tip(&sandbox, "origin/main");
    ui.fill("commit-title", "Só aqui");
    ui.press("ctrl-enter");
    ui.wait_until("o commit sair", |ui| ui.shows("Enviar main, 1 commit"));
    assert_eq!(tip(&sandbox, "origin/main"), before);
}

#[test]
fn nothing_goes_when_there_is_no_commit() {
    let (mut ui, sandbox, _server) = open(|sandbox, _| {
        sandbox.commit("b.txt", "um\n", "Falta enviar");
        sandbox.write(".git/hooks/pre-commit", "#!/bin/sh\necho faltou o teste >&2\nexit 1\n");
        let hook = sandbox.path().join(".git/hooks/pre-commit");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        sandbox.write("a.txt", "três\n");
        sandbox.git(&["add", "a.txt"]);
    });
    let before = tip(&sandbox, "origin/main");
    ui.fill("commit-title", "Com um teste a menos");
    ui.click(SEND);
    ui.wait_until("o aviso aparecer", |ui| ui.shows("faltou o teste"));
    assert!(ui.shows("Enviar main, 1 commit"));
    assert_eq!(tip(&sandbox, "origin/main"), before);
    // Trying again, once it is solved, still sends.
    std::fs::remove_file(sandbox.path().join(".git/hooks/pre-commit")).unwrap();
    ui.click("Tentar de novo");
    ui.wait_until("ir", |ui| ui.shows("main foi enviada para origin."));
    ui.wait_until("o aviso sair", |ui| !ui.shows("faltou o teste"));
}

#[test]
fn the_commit_stays_when_the_server_refuses() {
    let (mut ui, sandbox, _server) = open(|_, server| {
        let bruno = Sandbox::colleague(server.path());
        bruno.commit("b.txt", "do bruno\n", "Do Bruno");
        bruno.git(&["push", "-q", "origin", "HEAD"]);
    });
    ui.fill("commit-title", "Meu");
    ui.click(SEND);
    let told = "O origin tem 1 commit que você ainda não tem.";
    ui.wait_until("a recusa", |ui| ui.shows(told));
    assert_eq!(title(&sandbox), "Meu");
    ui.click("Puxar e enviar");
    let told = "main recebeu 1 commit e foi enviada para origin.";
    ui.wait_until("ir", |ui| ui.shows(told));
    assert_eq!(tip(&sandbox, "main"), tip(&sandbox, "origin/main"));
}

#[test]
fn it_waits_for_a_fetch_that_is_running() {
    let (mut ui, sandbox, _server) = open(|sandbox, server| {
        let server = server.path().to_str().unwrap();
        sandbox.git(&["config", "protocol.ext.allow", "always"]);
        sandbox.git(&["remote", "set-url", "--push", "origin", server]);
        sandbox.git(&["config", "remote.origin.url", "ext::sleep 100"]);
    });
    ui.click("Buscar");
    ui.wait_until("começar", |ui| ui.shows("Buscando"));
    ui.fill("commit-title", "Meu");
    ui.click(SEND);
    ui.wait_until("o commit sair", |_| title(&sandbox) == "Meu");
    ui.wait_until("os campos esvaziarem", |ui| ui.shows("0 de 72 letras no título"));
    assert!(ui.shows("Buscando"));
    ui.click("Cancelar a operação");
    ui.wait_until("ir", |ui| ui.shows("main foi enviada para origin."));
}

#[test]
fn only_offers_what_the_server_would_take() {
    let (mut ui, _sandbox, _server) = open(|_, _| {});
    ui.click("Ferramentas do commit");
    ui.click("Corrigir o último commit");
    // It is on the server already.
    ui.wait_until("a mensagem chegar", |ui| ui.shows("6 de 72 letras no título"));
    assert!(ui.shows("Corrigir com 1 arquivo") && !ui.shows("Corrigir com 1 arquivo e enviar"));
    ui.click("Voltar a um novo commit");
    ui.fill("commit-title", "Meu");
    ui.press("ctrl-enter");
    ui.wait_until("o commit sair", |ui| ui.shows("Enviar main, 1 commit"));
    ui.click("Ferramentas do commit");
    ui.click("Corrigir o último commit");
    ui.wait_until("a mensagem chegar", |ui| ui.shows("Corrigir só a mensagem e enviar"));
    ui.shot("corrigir-e-enviar");
}
