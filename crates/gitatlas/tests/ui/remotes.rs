//! The servers of a repository (Atlas-032).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

fn on_server() -> (Ui, Sandbox, TempDir) {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let server = ana.with_server();
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));
    (ui, ana, server)
}

fn addresses(sandbox: &Sandbox) -> String {
    sandbox.git(&["remote", "-v"])
}

#[test]
fn adds_changes_and_removes_a_server() {
    let (mut ui, ana, server) = on_server();
    ui.right_click("origin, 1");
    ui.shot("remotos-menu");
    ui.click("Configurar remotos");
    ui.wait_until("a lista chegar", |ui| ui.shows("Testar origin"));
    ui.click("Adicionar remoto");
    ui.fill("remote-name", "origin");
    ui.fill("remote-address", "https://ana:segredo@git.exemplo.com/git-atlas.git");
    ui.press("enter");
    ui.wait_until("recusar", |ui| ui.shows("Já existe um remoto chamado \"origin\"."));
    ui.fill("remote-name", "servidor");
    ui.shot("remoto-novo");
    ui.press("enter");
    ui.wait_until("o remoto chegar", |ui| ui.shows("Testar servidor"));
    // The password is not for who is looking.
    assert!(ui.shows("servidor, https://ana:***@git.exemplo.com/git-atlas.git"));
    assert!(addresses(&ana).contains("ana:segredo@git.exemplo.com"));

    ui.click("Alterar servidor");
    ui.fill("remote-name", "casa");
    ui.fill("remote-address", server.path().to_str().unwrap());
    ui.click("Salvar");
    ui.wait_until("o nome mudar", |ui| ui.shows("Testar casa"));
    assert!(!ui.shows("Testar servidor"));

    ui.click("Remover casa");
    ui.wait_until("o remoto sair", |ui| !ui.shows("Testar casa"));
    assert!(!addresses(&ana).contains("casa"));
    ui.click("Desfazer isto");
    ui.wait_until("o remoto voltar", |ui| ui.shows("Testar casa"));
    ui.click("Concluir");
    assert!(!ui.shows("Testar casa"));
}

#[test]
fn tells_which_servers_answer() {
    let (mut ui, ana, _server) = on_server();
    ana.git(&["remote", "add", "servidor", "/nao/existe.git"]);
    ui.click("Como puxar");
    ui.click("Configurar remotos");
    ui.wait_until("a lista chegar", |ui| ui.shows("Testar servidor"));
    ui.click("Testar origin");
    ui.wait_until("a resposta", |ui| ui.shows("origin respondeu"));
    ui.click("Testar servidor");
    let why = "servidor não respondeu: O servidor não tem este repositório, ou a sua conta não \
               pode vê-lo.";
    ui.wait_until("a falta de resposta", |ui| ui.shows(why));
    ui.shot("remotos");
}

#[test]
fn a_server_without_branches_is_in_the_list() {
    let (mut ui, ana, _server) = on_server();
    ui.click("Como puxar");
    ui.click("Configurar remotos");
    ui.wait_until("a lista chegar", |ui| ui.shows("Testar origin"));
    ui.click("Adicionar remoto");
    ui.fill("remote-name", "novo");
    ui.fill("remote-address", "/tmp/nada");
    ui.press("enter");
    ui.wait_until("o remoto chegar", |ui| ui.shows("Testar novo"));
    ui.click("Concluir");
    ui.wait_until("entrar na lista", |ui| ui.shows("novo, 0"));
    // Another program counts too.
    ana.git(&["remote", "remove", "novo"]);
    ui.wait_until("sair da lista", |ui| !ui.shows("novo, 0"));
}

#[test]
fn a_key_in_the_address_is_not_shown() {
    let (mut ui, ana, _server) = on_server();
    ana.git(&["remote", "add", "fork", "https://ghp_segredo@localhost/x.git"]);
    ui.click("Como puxar");
    ui.click("Configurar remotos");
    ui.wait_until("a lista chegar", |ui| ui.shows("fork, https://***@localhost/x.git"));
    ui.shot("remoto-com-chave");
    ui.click("Remover fork");
    ui.wait_until("o remoto sair", |ui| !ui.shows("Testar fork"));
    // After closing the app, nobody here knows the key.
    let mut ui = ui.reopen();
    ui.wait_until("abrir de novo", |ui| ui.shows("origin/main"));
    ui.press("ctrl-z");
    ui.wait_until("o remoto voltar", |_| addresses(&ana).contains("https://localhost/x.git"));
    let notice = "O endereço do remoto voltou sem a senha, que o GitAtlas não guarda. O Git vai \
                  pedir de novo.";
    ui.wait_until("o aviso", |ui| ui.shows(notice));
}

#[test]
fn a_fetch_from_several_tells_which_one_failed() {
    let (mut ui, ana, _server) = on_server();
    ana.git(&["remote", "add", "casa", "/nao/existe.git"]);
    ui.click("Buscar");
    let why = "casa: O servidor não tem este repositório, ou a sua conta não pode vê-lo.";
    ui.wait_until("a falha", |ui| ui.shows(why));
}

#[test]
fn a_fetch_takes_out_what_left_when_asked() {
    let (mut ui, ana, server) = on_server();
    let bruno = Sandbox::colleague(server.path());
    bruno.git(&["push", "-q", "origin", "HEAD:refs/heads/x"]);
    ana.git(&["fetch", "-q"]);
    bruno.git(&["push", "-q", "origin", "--delete", "x"]);
    ui.wait_until("a branch chegar", |ui| ui.shows("origin, 2"));
    ui.right_click("origin, 2");
    ui.click("Configurar remotos");
    ui.wait_until("a lista chegar", |ui| ui.shows("Testar origin"));
    ui.click("Ao buscar, tirar da lista as branches apagadas no remoto");
    ui.wait_until("guardar", |_| ana.repository.forgets_what_left());
    ui.click("Concluir");
    ui.right_click("origin, 2");
    ui.click("Buscar em origin");
    ui.wait_until("a branch sair", |ui| ui.shows("origin, 1"));
}

#[test]
fn copies_the_address_of_a_server() {
    let (mut ui, _ana, server) = on_server();
    ui.right_click("origin, 1");
    ui.click("Copiar endereço");
    ui.wait_until("copiar", |ui| ui.shows("Endereço copiado"));
    let copied = ui.with(|_, cx| cx.read_from_clipboard().and_then(|it| it.text()));
    assert_eq!(copied.as_deref(), server.path().to_str());
}

#[test]
fn without_a_server_it_offers_to_add_one() {
    let (mut ui, ana) = Ui::with_repository();
    ui.click("Enviar main");
    ui.wait_until("o aviso", |ui| ui.shows("Adicionar um remoto"));
    ui.shot("sem-remoto");
    ui.click("Adicionar um remoto");
    ui.fill("remote-address", "/srv/loja.git");
    // The usual name is already there.
    ui.press("enter");
    ui.wait_until("o remoto chegar", |ui| ui.shows("Testar origin"));
    assert!(addresses(&ana).contains("/srv/loja.git"));
}
