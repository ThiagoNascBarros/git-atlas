//! Looking for news in the servers without anyone asking (Atlas-033).

use std::{
    io::{BufRead as _, BufReader, Write as _},
    net::TcpListener,
    time::Duration,
};

use gitatlas_core::{config::AutoFetch, vcs::git::testing::Sandbox};
use tempfile::TempDir;

use crate::common::Ui;

fn on_server() -> (Ui, Sandbox, Sandbox, TempDir) {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let server = ana.with_server();
    let bruno = Sandbox::colleague(server.path());
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));
    (ui, ana, bruno, server)
}

fn choose(ui: &mut Ui, every: &str) {
    ui.press("ctrl-,");
    ui.click("Git");
    ui.click(every);
    ui.press("escape");
}

fn send(bruno: &Sandbox, file: &str) {
    bruno.commit(file, "do bruno\n", "Do Bruno");
    bruno.git(&["push", "-q", "origin", "HEAD"]);
}

#[test]
fn news_come_without_asking_and_can_be_turned_off() {
    let (mut ui, ana, bruno, _server) = on_server();
    send(&bruno, "b.txt");
    ui.press("ctrl-,");
    ui.click("Git");
    ui.click("5 min");
    ui.shot("busca-automatica");
    ui.press("escape");
    let workspace = ui.workspace.clone();
    let chosen = ui.with(|_, cx| workspace.read(cx).settings().auto_fetch);
    assert_eq!(chosen, AutoFetch::FiveMinutes);
    ui.wait_until("o commit aparecer", |ui| ui.shows("Puxar main, 1 commit"));
    ui.wait_until("a hora da busca", |ui| ui.shows("Buscou agora"));

    // It was just now, so nothing happens until the time comes.
    send(&bruno, "c.txt");
    ui.cx.advance_clock(Duration::from_secs(61));
    ui.settle();
    assert!(ui.shows("Puxar main, 1 commit"));
    let old = std::time::SystemTime::now() - Duration::from_secs(6 * 60);
    let head = std::fs::File::options().write(true).open(ana.path().join(".git/FETCH_HEAD"));
    head.unwrap().set_modified(old).unwrap();
    choose(&mut ui, "Nunca");
    ui.cx.advance_clock(Duration::from_secs(61));
    ui.settle();
    assert!(ui.shows("Puxar main, 1 commit"));
    choose(&mut ui, "15 min");
    choose(&mut ui, "5 min");
    ui.wait_until("o outro commit aparecer", |ui| ui.shows("Puxar main, 2 commits"));
}

#[test]
fn it_never_asks_and_stops_after_being_refused() {
    let (mut ui, ana, _bruno, _server) = on_server();
    // Says that it needs a password.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}/x.git", listener.local_addr().unwrap().port());
    let (asked, visits) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            lines.map_while(Result::ok).take_while(|line| !line.is_empty()).for_each(drop);
            let head = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\n\
                        Content-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).ok();
            asked.send(()).ok();
        }
    });
    ana.git(&["remote", "set-url", "origin", &address]);
    ana.git(&["config", "credential.helper", ""]);
    choose(&mut ui, "5 min");
    let why = "A busca automática parou: O servidor não aceitou o seu acesso. Confira a sua \
               conta, a senha ou a chave SSH.";
    ui.wait_until("o aviso", |ui| ui.shows(why));
    ui.shot("busca-parada");
    assert!(!ui.shows("Entrar"));
    while visits.try_recv().is_ok() {}
    for _ in 0..10 {
        ui.cx.advance_clock(Duration::from_secs(61));
        ui.settle();
    }
    // Trying again and again could lock the account.
    assert!(visits.try_recv().is_err());
}

#[test]
fn one_that_refuses_does_not_stop_the_others() {
    let (mut ui, ana, bruno, _server) = on_server();
    ana.git(&["remote", "add", "casa", "/nao/existe.git"]);
    send(&bruno, "b.txt");
    choose(&mut ui, "5 min");
    let why = "A busca automática em casa parou: O servidor não tem este repositório, ou a sua \
               conta não pode vê-lo.";
    ui.wait_until("o aviso", |ui| ui.shows(why));
    ui.wait_until("o commit aparecer", |ui| ui.shows("Puxar main, 1 commit"));
    ui.shot("busca-parada-em-um");
    send(&bruno, "c.txt");
    let old = std::time::SystemTime::now() - Duration::from_secs(6 * 60);
    let head = std::fs::File::options().write(true).open(ana.path().join(".git/FETCH_HEAD"));
    head.unwrap().set_modified(old).unwrap();
    ui.cx.advance_clock(Duration::from_secs(61));
    ui.wait_until("o outro commit aparecer", |ui| ui.shows("Puxar main, 2 commits"));
    // It is still so.
    assert!(ui.shows(why));
}

#[test]
fn what_the_user_asks_for_goes_first() {
    let (mut ui, ana, bruno, server) = on_server();
    send(&bruno, "b.txt");
    // Accepts and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("git://127.0.0.1:{}/x", silent.local_addr().unwrap().port());
    ana.git(&["remote", "set-url", "origin", &address]);
    choose(&mut ui, "5 min");
    let _connection = silent.accept().unwrap();
    ana.git(&["remote", "set-url", "origin", server.path().to_str().unwrap()]);
    ui.click("Buscar");
    ui.wait_until("o commit aparecer", |ui| ui.shows("Puxar main, 1 commit"));
}

#[test]
fn sending_a_commit_does_not_wait_for_it() {
    let (mut ui, ana, _bruno, server) = on_server();
    ana.write("a.txt", "dois\n");
    ana.git(&["add", "a.txt"]);
    ui.wait_until("a alteração aparecer", |ui| ui.shows("Alterações locais"));
    ui.click("Alterações locais");
    // Accepts and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("git://127.0.0.1:{}/x", silent.local_addr().unwrap().port());
    ana.git(&["remote", "set-url", "origin", &address]);
    choose(&mut ui, "5 min");
    let _connection = silent.accept().unwrap();
    ana.git(&["remote", "set-url", "origin", server.path().to_str().unwrap()]);
    ui.fill("commit-title", "Meu");
    ui.click("Confirmar 1 arquivo e enviar");
    ui.wait_until("ir", |ui| ui.shows("main foi enviada para origin."));
    assert_eq!(ana.git(&["rev-parse", "main"]), ana.git(&["rev-parse", "origin/main"]));
}
