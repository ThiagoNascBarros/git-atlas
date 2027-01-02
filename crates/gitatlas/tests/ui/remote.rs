//! Fetching, pulling and pushing (Atlas-030).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// Ana's repository, the server, and Bruno's copy of it.
struct World {
    ui: Ui,
    ana: Sandbox,
    bruno: Sandbox,
    _server: TempDir,
}

/// `before` runs with everything in the same place, and then the window opens.
fn open(before: impl FnOnce(&Sandbox, &Sandbox)) -> World {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let server = ana.with_server();
    let bruno = Sandbox::colleague(server.path());
    before(&ana, &bruno);
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));
    World { ui, ana, bruno, _server: server }
}

fn send(bruno: &Sandbox, file: &str, message: &str) {
    bruno.commit(file, "do bruno\n", message);
    bruno.git(&["push", "-q", "origin", "HEAD"]);
}

fn tip(sandbox: &Sandbox, name: &str) -> String {
    sandbox.git(&["rev-parse", name]).trim().to_owned()
}

#[test]
fn fetching_shows_what_there_is_to_pull() {
    let World { mut ui, ana, bruno: _bruno, _server } =
        open(|_, bruno| send(bruno, "b.txt", "Do Bruno"));
    ui.click("Buscar");
    ui.wait_until("a busca acabar", |ui| ui.shows("Puxar main, 1 commit"));
    // The commits may show up while the fetch is still ending.
    ui.wait_until("a hora da busca", |ui| ui.shows("Buscou agora"));
    ui.shot("buscar");
    ui.click("Puxar main, 1 commit");
    ui.wait_until("o commit chegar", |ui| ui.shows("main recebeu 1 commit."));
    assert_eq!(tip(&ana, "main"), tip(&ana, "origin/main"));
    assert_eq!(ana.read("b.txt"), "do bruno\n");
    ui.click("Desfazer isto");
    ui.wait_until("o commit sair", |ui| ui.shows("Puxar main, 1 commit"));
    assert!(!ana.path().join("b.txt").exists());
    ui.click("Puxar main, 1 commit");
    ui.wait_until("o commit voltar", |ui| ui.shows("Puxar main"));
    ui.click("Puxar main");
    ui.wait_until("a resposta", |ui| ui.shows("main já tem tudo o que está no servidor."));
}

#[test]
fn a_branch_is_pulled_from_another_one() {
    let World { mut ui, ana, bruno: _bruno, _server } = open(|ana, bruno| {
        bruno.git(&["switch", "-q", "-c", "fix/abas"]);
        send(bruno, "b.txt", "Um");
        ana.git(&["fetch", "-q"]);
        ana.git(&["branch", "-q", "fix/abas", "origin/fix/abas"]);
        send(bruno, "c.txt", "Outro");
    });
    ui.right_click("fix/abas, igual ao remoto");
    ui.shot("puxar-outra-menu");
    ui.click("Puxar");
    let told = "fix/abas recebeu 1 commit. Você continua em main.";
    ui.wait_until("o commit chegar", |ui| ui.shows(told));
    ui.shot("puxar-outra");
    assert_eq!(tip(&ana, "fix/abas"), tip(&ana, "origin/fix/abas"));
    assert_eq!(ana.git(&["branch", "--show-current"]), "main\n");
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |ui| ui.shows("fix/abas, 1 para puxar"));
}

#[test]
fn every_branch_is_pulled_at_once() {
    let World { mut ui, ana, bruno: _bruno, _server } = open(|ana, bruno| {
        for name in ["um", "dois"] {
            bruno.git(&["switch", "-q", "-c", name, "main"]);
            bruno.git(&["push", "-q", "--set-upstream", "origin", name]);
            ana.git(&["fetch", "-q"]);
            ana.git(&["branch", "-q", name, &format!("origin/{name}")]);
            send(bruno, name, name);
        }
        ana.git(&["switch", "-q", "dois"]);
        ana.commit("a.txt", "meu\n", "Meu");
        ana.git(&["switch", "-q", "main"]);
    });
    ui.click("Como puxar");
    ui.shot("como-puxar");
    ui.click("Puxar todas as branches");
    let told = "um recebeu 1 commit. dois ficou como estava: tem commits dos dois lados ou está \
                aberta em outra pasta.";
    ui.wait_until("os commits chegarem", |ui| ui.shows(told));
    assert_eq!(tip(&ana, "um"), tip(&ana, "origin/um"));
}

#[test]
fn how_to_pull_is_a_choice_that_stays() {
    let World { mut ui, ana, bruno: _bruno, _server } = open(|ana, bruno| {
        send(bruno, "b.txt", "Do Bruno");
        ana.commit("a.txt", "meu\n", "Meu");
    });
    ui.click("Como puxar");
    ui.click("Pôr os meus commits por cima");
    let workspace = ui.workspace.clone();
    let chosen = ui.with(|_, cx| workspace.read(cx).settings().pull);
    assert_eq!(chosen, Some(gitatlas_core::vcs::git::PullMode::Rebase));
    ui.click("Puxar main");
    ui.wait_until("o commit chegar", |ui| ui.shows("main recebeu 1 commit."));
    // Without a merge.
    assert_eq!(tip(&ana, "main~1"), tip(&ana, "origin/main"));
}

#[test]
fn a_pull_that_stopped_is_told_until_it_ends() {
    let World { mut ui, ana, bruno: _bruno, _server } = open(|ana, bruno| {
        send(bruno, "a.txt", "Do Bruno");
        ana.commit("a.txt", "meu\n", "Meu");
        ana.git(&["config", "pull.rebase", "false"]);
    });
    let told = "main recebeu 1 commit. 1 arquivo tem conflito e espera você.";
    ui.click("Puxar main");
    ui.wait_until("parar no conflito", |ui| ui.shows(told) && ui.shows("Abortar merge"));
    ui.shot("puxar-conflito");
    ui.click("Abortar merge");
    ui.click("Confirmar abortar");
    ui.wait_until("o aviso sair", |ui| !ui.shows(told));
    // Also when it ends somewhere else.
    ui.click("Puxar main, 1 commit");
    ui.wait_until("parar de novo", |ui| ui.shows(told) && ui.shows("Abortar merge"));
    ana.write("a.txt", "os dois\n");
    ana.git(&["commit", "-q", "-a", "--no-edit"]);
    ui.wait_until("o aviso sair de novo", |ui| !ui.shows(told));
}

#[test]
fn a_new_branch_is_sent_and_followed() {
    let World { mut ui, ana, bruno: _bruno, _server } = open(|ana, _| {
        ana.git(&["switch", "-q", "-c", "feature/nova"]);
        ana.commit("a.txt", "novo\n", "Novo");
    });
    ui.click("Enviar feature/nova");
    ui.wait_until("a branch chegar", |ui| ui.shows("feature/nova agora está em origin."));
    assert_eq!(tip(&ana, "feature/nova"), tip(&ana, "origin/feature/nova"));
    ana.commit("a.txt", "mais\n", "Mais");
    ui.wait_until("o commit aparecer", |ui| ui.shows("Enviar feature/nova, 1 commit"));
    ui.click("Enviar feature/nova, 1 commit");
    ui.wait_until("o commit ir", |ui| ui.shows("feature/nova foi enviada para origin."));
    assert_eq!(tip(&ana, "feature/nova"), tip(&ana, "origin/feature/nova"));
}

/// Both have a commit of their own, and Ana does not know.
fn rejected() -> World {
    let mut world = open(|ana, bruno| {
        send(bruno, "b.txt", "Corrige o título");
        ana.commit("a.txt", "meu\n", "Meu");
    });
    world.ui.wait_until("o commit aparecer", |ui| ui.shows("Enviar main, 1 commit"));
    world.ui.click("Enviar main, 1 commit");
    let told = "O origin tem 1 commit que você ainda não tem.";
    world.ui.wait_until("a recusa", |ui| ui.shows(told));
    world
}

#[test]
fn a_refused_push_pulls_first() {
    let World { mut ui, ana, bruno, _server } = rejected();
    ui.shot("envio-recusado");
    ui.click("Puxar e enviar");
    let told = "main recebeu 1 commit e foi enviada para origin.";
    ui.wait_until("ir", |ui| ui.shows(told));
    bruno.git(&["pull", "-q"]);
    assert_eq!(tip(&ana, "main"), tip(&bruno, "main"));
    assert_eq!(bruno.read("a.txt"), "meu\n");
}

#[test]
fn forcing_shows_what_the_server_loses() {
    let World { mut ui, ana, bruno, _server } = rejected();
    ui.click("Forçar envio");
    ui.wait_until("a pergunta", |ui| ui.shows("Corrige o título, de Bruno"));
    ui.shot("forcar-envio");
    ui.click("Cancelar");
    assert!(!ui.shows("Corrige o título, de Bruno"));
    bruno.git(&["fetch", "-q"]);
    assert_ne!(tip(&ana, "main"), tip(&bruno, "origin/main"));
}

#[test]
fn forcing_stops_when_there_is_something_newer() {
    let World { mut ui, ana: _ana, bruno, _server } = rejected();
    ui.click("Forçar envio");
    ui.wait_until("a pergunta", |ui| ui.shows("Corrige o título, de Bruno"));
    send(&bruno, "c.txt", "Mais novo");
    ui.click("Forçar envio de main");
    let told = "Alguém enviou algo novo depois que você olhou. Nada foi enviado.";
    ui.wait_until("a recusa", |ui| ui.shows(told));
    bruno.git(&["fetch", "-q"]);
    assert_eq!(tip(&bruno, "main"), tip(&bruno, "origin/main"));
}

#[test]
fn forcing_replaces_what_the_server_has() {
    let World { mut ui, ana, bruno, _server } = rejected();
    ui.click("Forçar envio");
    ui.wait_until("a pergunta", |ui| ui.shows("Corrige o título, de Bruno"));
    ui.click("Forçar envio de main");
    ui.wait_until("ir", |ui| ui.shows("main foi enviada para origin."));
    bruno.git(&["fetch", "-q"]);
    assert_eq!(tip(&ana, "main"), tip(&bruno, "origin/main"));
}

/// The project does not get what goes to the fork of Ana, not even after a refusal.
#[test]
fn what_is_sent_goes_to_the_fork() {
    let fork = tempfile::tempdir().unwrap();
    let World { mut ui, ana, bruno, _server } = open(|ana, bruno| {
        let folder = fork.path().to_str().unwrap();
        ana.git(&["init", "-q", "--bare", "--initial-branch=main", folder]);
        ana.git(&["remote", "add", "fork", folder]);
        ana.git(&["push", "-q", "fork", "main"]);
        ana.git(&["config", "remote.pushDefault", "fork"]);
        bruno.commit("b.txt", "do bruno\n", "No fork");
        bruno.git(&["push", "-q", folder, "HEAD:main"]);
        ana.commit("a.txt", "meu\n", "Meu");
    });
    ui.wait_until("o commit aparecer", |ui| ui.shows("Enviar main, 1 commit"));
    ui.click("Enviar main, 1 commit");
    ui.wait_until("a recusa", |ui| ui.shows("O fork tem 1 commit que você ainda não tem."));
    ui.click("Forçar envio");
    ui.wait_until("a pergunta", |ui| ui.shows("No fork, de Bruno"));
    ui.click("Cancelar");
    ui.click("Enviar main, 1 commit");
    ui.wait_until("a recusa", |ui| ui.shows("Puxar e enviar"));
    ui.click("Puxar e enviar");
    let told = "main recebeu 1 commit e foi enviada para fork.";
    ui.wait_until("ir", |ui| ui.shows(told));
    assert_eq!(tip(&ana, "main"), tip(&ana, "fork/main"));
    bruno.git(&["fetch", "-q", "origin"]);
    assert_eq!(bruno.git(&["log", "--format=%s", "origin/main"]), "Início\n");
}

#[test]
fn the_first_commits_come_to_an_empty_copy() {
    let (ana, bruno, server) = (Sandbox::new(), Sandbox::new(), tempfile::tempdir().unwrap());
    let folder = server.path().to_str().unwrap();
    ana.git(&["init", "-q", "--bare", "--initial-branch=main", folder]);
    ana.git(&["remote", "add", "origin", folder]);
    ana.git(&["config", "branch.main.remote", "origin"]);
    ana.git(&["config", "branch.main.merge", "refs/heads/main"]);
    bruno.commit("b.txt", "do bruno\n", "Do Bruno");
    bruno.git(&["push", "-q", folder, "HEAD:main"]);
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("abrir", |ui| ui.shows("Puxar main"));
    ui.click("Puxar main");
    ui.wait_until("o commit chegar", |ui| ui.shows("main recebeu 1 commit."));
    assert_eq!(ana.read("b.txt"), "do bruno\n");
}

#[test]
fn what_is_running_can_be_cancelled() {
    let World { mut ui, ana, bruno: _bruno, _server } = open(|_, _| {});
    ana.git(&["config", "protocol.ext.allow", "always"]);
    ana.git(&["remote", "set-url", "origin", "ext::sleep 100"]);
    ui.click("Buscar");
    ui.wait_until("começar", |ui| ui.shows("Buscando"));
    // One at a time.
    ui.click("Enviar main");
    assert!(ui.shows("Buscando"));
    ui.shot("buscando");
    ui.click("Cancelar a operação");
    ui.wait_until("parar", |ui| !ui.shows("Buscando"));
    ui.wait_until("os botões voltarem", |ui| ui.shows("Buscar"));
    ui.shot("cancelado");
}
