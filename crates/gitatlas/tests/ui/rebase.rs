//! Taking a branch to the top of another (Atlas-036).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// On `fix/abas`, with a commit that was sent and one that was not. `main` has another one.
fn open(mine: &str) -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\ndois\ntrês\n", "Início");
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-qc", "fix/abas"]);
    sandbox.commit("b.txt", "um\n", "Avisa quando a pasta sumiu");
    sandbox.git(&["push", "-q", "--set-upstream", "origin", "fix/abas"]);
    sandbox.commit("a.txt", mine, "Mantém a aba aberta");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "UM\ndois\ntrês\n", "Guarda as recentes");
    sandbox.git(&["switch", "-q", "fix/abas"]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn titles(sandbox: &Sandbox) -> Vec<String> {
    sandbox.git(&["log", "--format=%s"]).lines().map(str::to_owned).collect()
}

#[test]
fn a_branch_goes_to_the_top_of_another_and_back() {
    let (mut ui, sandbox, _server) = open("um\ndois\nTRÊS\n");
    sandbox.write("b.txt", "dois\n");
    ui.wait_until("ver a mudança", |ui| ui.shows("Alterações locais"));
    let before = titles(&sandbox);
    ui.right_click("main, 1 para enviar");
    ui.shot("rebasear-menu");
    ui.click("Rebasear fix/abas aqui");
    ui.wait_until("abrir", |ui| ui.shows("Mantém a aba aberta"));
    assert!(ui.shows("Avisa quando a pasta sumiu, já enviado"));
    assert!(ui.shows(
        "1 commit já foi enviado. Depois do rebase, enviar vai pedir para substituir a branch no \
         remoto, e quem baixou a antiga terá de se ajustar."
    ));
    assert!(ui.shows("A alteração local é guardada antes e devolvida no fim."));
    ui.shot("rebasear");
    ui.click("Rebasear");
    ui.wait_until("rebasear", |ui| ui.shows("2 commits refeitos sobre main."));
    let expected =
        ["Mantém a aba aberta", "Avisa quando a pasta sumiu", "Guarda as recentes", "Início"];
    assert_eq!(titles(&sandbox), expected);
    assert_eq!(sandbox.read("b.txt"), "dois\n");
    ui.shot("rebasear-feito");
    ui.click("Desfazer isto");
    ui.wait_until("desfazer", |_| titles(&sandbox) == before);
    assert_eq!(sandbox.read("b.txt"), "dois\n");
}

#[test]
fn a_conflict_stops_at_the_strip() {
    let (mut ui, sandbox, _server) = open("meu\ndois\ntrês\n");
    ui.right_click("main, 1 para enviar");
    ui.click("Rebasear fix/abas aqui");
    ui.wait_until("abrir", |ui| ui.shows("Rebasear"));
    ui.press("enter");
    let stopped = "Rebase parado no passo 2 de 2: Mantém a aba aberta · 1 arquivo em conflito";
    ui.wait_until("parar", |ui| ui.shows(stopped));
    assert!(!ui.shows("Cancelar"));
    ui.click("Ver alterações");
    ui.right_click("Conflito a.txt");
    ui.click("Ficar com Entrada");
    ui.wait_until("resolver", |ui| ui.shows("Continuar de Mantém a aba aberta"));
    ui.click("Continuar de Mantém a aba aberta");
    ui.wait_until("concluir", |ui| ui.shows("O rebase foi concluído."));
    assert_eq!(titles(&sandbox).len(), 4);
    ui.click("Desfazer: Rebasear fix/abas sobre main");
    ui.wait_until("desfazer", |_| titles(&sandbox).len() == 3);
}

#[test]
fn a_branch_that_is_there_has_nothing_to_do() {
    let (mut ui, sandbox, _server) = open("meu\n");
    sandbox.git(&["switch", "-qC", "nova", "main"]);
    ui.wait_until("mudar", |ui| ui.shows("Branch atual: nova"));
    ui.right_click("main, 1 para enviar");
    ui.click("Rebasear nova aqui");
    ui.wait_until("abrir", |ui| ui.shows("Rebasear"));
    ui.shot("rebasear-nada");
    ui.press("enter");
    assert!(ui.shows("Cancelar"));
    ui.click("Cancelar");
    assert!(!ui.shows("Cancelar"));
}
