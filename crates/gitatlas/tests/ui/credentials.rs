//! Passwords, keys and new servers (Atlas-031), with servers in this process.

use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// `ana:segredo` in Base64.
const LOGIN: &str = "Authorization: Basic YW5hOnNlZ3JlZG8=";

/// Serves the files of a bare repository over HTTP to who has the password.
fn serve(folder: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}/loja.git", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let folder = folder.clone();
            std::thread::spawn(move || answer(stream, &folder));
        }
    });
    address
}

fn answer(mut stream: TcpStream, folder: &Path) {
    let lines: Vec<_> = BufReader::new(stream.try_clone().unwrap())
        .lines()
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
        .collect();
    let path = lines.first().and_then(|line| line.split(' ').nth(1)).unwrap_or_default();
    let file = path.split('?').next().unwrap().trim_start_matches("/loja.git/");
    let (status, body) = match fs::read(folder.join(file)) {
        _ if !lines.iter().any(|line| line == LOGIN) => {
            ("401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"loja\"", Vec::new())
        }
        Ok(body) => ("200 OK", body),
        Err(_) => ("404 Not Found", Vec::new()),
    };
    let head =
        format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).ok();
    stream.write_all(&body).ok();
}

/// A repository whose server wants a password. Bruno sent something there.
struct World {
    ui: Ui,
    /// The question about the password.
    title: String,
    _ana: Sandbox,
    _server: TempDir,
}

fn with_password(helper: Option<&str>) -> World {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let server = ana.with_server();
    let bruno = Sandbox::colleague(server.path());
    bruno.commit("b.txt", "do bruno\n", "Do Bruno");
    bruno.git(&["push", "-q", "origin", "HEAD"]);
    let there = format!("--git-dir={}", server.path().display());
    ana.git(&[&there, "update-server-info"]);
    let address = serve(server.path().to_path_buf());
    ana.git(&["remote", "set-url", "origin", &address]);
    // Not what this computer has.
    ana.git(&["config", "credential.helper", ""]);
    if let Some(helper) = helper {
        ana.git(&["config", "--add", "credential.helper", helper]);
    }
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));
    let title = format!("Entrar em {}", address.split('/').nth(2).unwrap());
    World { ui, title, _ana: ana, _server: server }
}

fn log_in(ui: &mut Ui, title: &str, password: &str) {
    ui.wait_until("pedir a senha", |ui| ui.shows(title));
    ui.fill("question-username", "ana");
    ui.fill("question-secret", password);
}

#[test]
fn a_password_is_asked_and_used_once() {
    let World { mut ui, title, _ana, _server } = with_password(None);
    ui.click("Buscar");
    log_in(&mut ui, &title, "errada");
    assert!(ui.shows("Este Git não guarda senhas: ela vale só para esta vez."));
    ui.press("enter");
    let refused = "O servidor não aceitou o seu acesso. Confira a sua conta, a senha ou a chave \
                   SSH.";
    ui.wait_until("recusar", |ui| ui.shows(refused));
    assert!(!ui.shows(&title));
    ui.click("Buscar");
    log_in(&mut ui, &title, "segredo");
    ui.click("Entrar");
    ui.wait_until("a busca acabar", |ui| ui.shows("Puxar main, 1 commit"));
}

#[test]
fn a_password_is_kept_only_when_asked_to() {
    let folder = tempfile::tempdir().unwrap();
    let kept = folder.path().join("senhas");
    let read = || fs::read_to_string(&kept).unwrap_or_default();
    let World { mut ui, title, _ana, _server } =
        with_password(Some(&format!("store --file={}", kept.display())));
    ui.click("Buscar");
    log_in(&mut ui, &title, "segredo");
    ui.shot("senha");
    ui.click("Entrar");
    ui.wait_until("a busca acabar", |ui| ui.shows("Puxar main, 1 commit"));
    ui.wait_until("esquecer a senha", |_| read().trim().is_empty());

    ui.click("Buscar");
    log_in(&mut ui, &title, "segredo");
    ui.click("Guardar em um arquivo de texto, pelo Git");
    ui.click("Entrar");
    ui.wait_until("guardar a senha", |_| read().contains("ana:segredo"));
    ui.wait_until("a busca acabar", |ui| !ui.shows("Cancelar a operação"));
    assert!(read().contains("ana:segredo"));
    ui.click("Buscar");
    ui.wait_until("buscar sem perguntar", |ui| {
        assert!(!ui.shows(&title));
        !ui.shows("Cancelar a operação")
    });
}

#[test]
fn refusing_to_answer_stops_quietly() {
    let World { mut ui, title, _ana, _server } = with_password(None);
    for leave in ["escape", "Cancelar"] {
        ui.click("Buscar");
        ui.wait_until("pedir a senha", |ui| ui.shows(&title));
        match leave {
            "escape" => ui.press("escape"),
            label => ui.click(label),
        }
        ui.wait_until("parar", |ui| !ui.shows("Cancelar a operação"));
        assert!(!ui.shows(&title));
        assert!(ui.shows("Buscar"));
    }
}

/// Asks like OpenSSH, then runs here the command that would run there.
const SSH: &str = r#"#!/bin/sh
trust=$("$SSH_ASKPASS" "The authenticity of host 'servidor (10.0.0.1)' can't be established.
ED25519 key fingerprint is SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM.
Are you sure you want to continue connecting (yes/no/[fingerprint])? ") || exit 255
[ "$trust" = yes ] || exit 255
key="Enter passphrase for key '/home/ana/.ssh/id_ed25519': "
[ "$("$SSH_ASKPASS" "$key")" = frase ] || [ "$("$SSH_ASKPASS" "$key")" = frase ] || {
  echo "git@servidor: Permission denied (publickey)." >&2; exit 255; }
"$SSH_ASKPASS" "Confirm user presence for key ED25519-SK SHA256:abc" &
sleep 2; kill $!
for command; do :; done
eval "$command"
"#;

#[test]
fn sending_a_tag_also_asks() {
    let World { mut ui, title, _ana, _server } = with_password(None);
    _ana.git(&["tag", "v1"]);
    ui.wait_until("a tag aparecer", |ui| ui.shows("v1"));
    ui.right_click("v1");
    ui.click("Enviar tag");
    ui.wait_until("pedir a senha", |ui| ui.shows(&title));
    ui.press("escape");
    ui.wait_until("parar", |ui| !ui.shows(&title));
}

#[test]
fn sending_what_git_flow_finished_also_asks() {
    let World { mut ui, title, _ana, _server } = with_password(None);
    _ana.git(&["branch", "develop"]);
    _ana.git(&["switch", "-q", "-c", "feature/frete"]);
    _ana.commit("frete.txt", "um\n", "Frete");
    ui.wait_until("a branch mudar", |ui| ui.shows("Branch atual: feature/frete"));
    ui.click("Git Flow");
    ui.click("Concluir feature");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Mesclar em develop"));
    ui.click("Enviar develop para origin");
    ui.click("Concluir feature");
    ui.wait_until("pedir a senha", |ui| ui.shows(&title));
    ui.press("escape");
    let told = "A branch feature/frete foi concluída em develop. Mas nada foi \
                enviado: Cancelado.";
    ui.wait_until("contar", |ui| ui.shows(told));
}

#[test]
fn ssh_asks_about_the_server_and_the_key() {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let server = ana.with_server();
    ana.git(&["push", "-q", "origin", "main:velha"]);
    let folder = tempfile::tempdir().unwrap();
    let ssh = folder.path().join("ssh");
    fs::write(&ssh, SSH).unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    ana.git(&["config", "core.sshCommand", ssh.to_str().unwrap()]);
    ana.git(&["config", "ssh.variant", "simple"]);
    ana.git(&["fetch", "-q"]);
    let address = format!("git@servidor:{}", server.path().display());
    ana.git(&["remote", "set-url", "origin", &address]);
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));

    // What is deleted there goes the same way.
    ui.right_click("origin/velha, só no remoto");
    ui.click("Excluir do origin");
    ui.click("Excluir do origin");
    ui.wait_until("mostrar a impressão digital", |ui| ui.shows("Confiar em servidor?"));
    assert!(ui.shows("ED25519 SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM"));
    ui.shot("servidor-novo");
    ui.click("Confiar e continuar");
    ui.wait_until("pedir a frase", |ui| ui.shows("Abrir a chave id_ed25519"));
    ui.fill("question-secret", "errada");
    ui.click("Abrir a chave");
    ui.wait_until("pedir de novo", |ui| ui.shows("Não era esta. Tente de novo."));
    ui.shot("frase-da-chave");
    ui.fill("question-secret", "frase");
    ui.click("Abrir a chave");
    ui.wait_until("pedir o toque", |ui| ui.shows("Toque na sua chave de segurança"));
    ui.wait_until("excluir", |ui| ui.shows("velha foi excluída do origin."));
    assert!(!ui.shows("Toque na sua chave de segurança"));
}
