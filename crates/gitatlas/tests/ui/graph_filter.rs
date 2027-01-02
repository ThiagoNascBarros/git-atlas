//! Choosing what the graph has: only some branches, all but some, and what comes first (Atlas-041).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// On `main`, with `develop` one commit ahead, `fix/abas` with one of its own, `nova` only on the
/// server, a tag on the first commit and a changed file.
fn open() -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.git(&["tag", "v1"]);
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-qc", "nova"]);
    sandbox.commit("nova.txt", "um\n", "Nova");
    sandbox.git(&["push", "-q", "origin", "nova"]);
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.git(&["branch", "-qD", "nova"]);
    sandbox.git(&["switch", "-qc", "develop"]);
    sandbox.commit("b.txt", "dois\n", "Segundo");
    sandbox.git(&["push", "-q", "--set-upstream", "origin", "develop"]);
    sandbox.git(&["switch", "-qc", "fix/abas"]);
    sandbox.commit("abas.txt", "um\n", "Abas");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.write("a.txt", "mudou\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

/// The commits of the graph, from the top.
fn commits(ui: &mut Ui) -> Vec<String> {
    let history = ui.history();
    ui.with(|_, cx| history.read(cx).commits().iter().map(|it| it.subject.clone()).collect())
}

const ALONE: &str = "escolhida para o grafo";

#[test]
fn one_branch_alone_and_another_with_it() {
    let (mut ui, _sandbox, _server) = open();
    assert_eq!(commits(&mut ui).len(), 4);
    ui.right_click("develop, igual ao remoto");
    ui.shot("isolar-menu");
    ui.click("Ver só esta no grafo");
    assert_eq!(commits(&mut ui), ["Segundo", "Início"]);
    assert!(ui.shows("Só develop. As outras branches estão fora do grafo."));
    // It goes with its side on the server, and what is checked out is not there.
    assert!(ui.shows(&format!("develop, igual ao remoto, {ALONE}")));
    assert!(ui.shows(&format!("origin/develop, {ALONE}")));
    assert!(!ui.shows("Alterações locais"));
    ui.right_click("fix/abas, só aqui");
    ui.click("Ver esta junto");
    assert_eq!(commits(&mut ui), ["Abas", "Segundo", "Início"]);
    assert!(ui.shows("Só develop e fix/abas. As outras branches estão fora do grafo."));
    assert!(ui.shows("fix/abas, neste computador"));
    ui.shot("isolar");
    // With what is checked out, its changes come back.
    ui.right_click("main, atual, igual ao remoto");
    ui.click("Ver esta junto");
    assert!(ui.shows("Alterações locais"));
    ui.right_click(&format!("fix/abas, só aqui, {ALONE}"));
    ui.click("Tirar esta do grafo");
    assert_eq!(commits(&mut ui), ["Segundo", "Início"]);
    ui.click("Mostrar tudo");
    assert_eq!(commits(&mut ui).len(), 4);
    assert!(!ui.shows("Mostrar tudo"));
}

#[test]
fn servers_and_tags_leave_the_graph() {
    let (mut ui, _sandbox, _server) = open();
    assert!(ui.shows("Tag v1") && ui.shows("origin/nova, no remoto"));
    ui.right_click("origin, 3");
    ui.click("Ocultar do grafo");
    assert_eq!(commits(&mut ui), ["Abas", "Segundo", "Início"]);
    assert!(ui.shows("origin, 3, fora do grafo"));
    assert!(ui.shows("origin/nova, só no remoto, fora do grafo"));
    ui.right_click("Tags, 1");
    ui.click("Ocultar do grafo");
    assert!(!ui.shows("Tag v1") && ui.shows("Fora do grafo: origin e tags"));
    ui.shot("ocultar");
    // It still can be looked at, without a message in the way.
    ui.click("origin/nova, só no remoto, fora do grafo");
    let repository = ui.repository().unwrap();
    let subject = ui.with(|_, cx| {
        let details = repository.read(cx).details().read(cx);
        details.details().map(|it| it.commit.subject.clone())
    });
    assert_eq!(subject.as_deref(), Some("Nova"));
    assert!(!ui.shows("O histórico não tem este commit."));
    ui.right_click("origin, 3, fora do grafo");
    ui.click("Mostrar no grafo");
    assert_eq!(commits(&mut ui).len(), 4);
    assert!(ui.shows("Fora do grafo: tags"));
}

#[test]
fn the_choice_is_there_the_next_time() {
    let (mut ui, sandbox, _server) = open();
    ui.right_click("fix/abas, só aqui");
    ui.click("Fixar no topo");
    let (first, second) = ("fix/abas, só aqui, no topo", "develop, igual ao remoto");
    assert!(ui.bounds(first).top() < ui.bounds(second).top());
    ui.right_click(second);
    ui.click("Ocultar do grafo");
    ui.shot("fixar");
    let mut ui = ui.reopen();
    ui.wait_until("o repositório abrir", |ui| ui.shows(first));
    assert!(ui.bounds(first).top() < ui.bounds(&format!("{second}, fora do grafo")).top());
    // The commits of a hidden branch stay while another one has them.
    assert_eq!(commits(&mut ui).len(), 4);
    assert!(!ui.shows("develop, neste computador e em origin"));
    // And another repository has its own.
    let other = Sandbox::new();
    other.commit("a.txt", "um\n", "Outro");
    ui.open_folder(other.path());
    assert!(!ui.shows("Mostrar tudo"));
    // Its branch may be gone when it is open again.
    sandbox.git(&["branch", "-qD", "fix/abas"]);
    ui.open_folder(sandbox.path());
    ui.wait_until("a branch sair", |ui| !ui.shows(first));
}

#[test]
fn the_keyboard_does_the_same() {
    let (mut ui, _sandbox, _server) = open();
    ui.click("develop, igual ao remoto");
    ui.press("s");
    assert_eq!(commits(&mut ui), ["Segundo", "Início"]);
    ui.press("down j");
    assert_eq!(commits(&mut ui), ["Abas", "Segundo", "Início"]);
    ui.press("j s f");
    assert_eq!(commits(&mut ui), ["Abas", "Segundo", "Início"]);
    assert!(ui.shows(&format!("fix/abas, só aqui, no topo, {ALONE}")));
    ui.press("s");
    assert_eq!(commits(&mut ui).len(), 4);
    ui.click("origin, 3");
    ui.press("o");
    assert!(ui.shows("Fora do grafo: origin"));
    ui.press("o");
    assert!(!ui.shows("Mostrar tudo"));
}

#[test]
fn a_search_only_finds_what_the_graph_has() {
    let (mut ui, _sandbox, _server) = open();
    ui.press("ctrl-k");
    ui.type_text("ana");
    ui.wait_until("a busca acabar", |ui| ui.shows("4 commits"));
    ui.right_click("develop, igual ao remoto");
    ui.click("Ver só esta no grafo");
    ui.wait_until("a busca recomeçar", |ui| ui.shows("1 de 2") || ui.shows("2 commits"));
}
