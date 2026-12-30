//! Accounts of the sites, through SSH (Atlas-076).

use std::{
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::TcpListener,
    path::PathBuf,
    process::Command,
};

use gitatlas_core::{
    accounts::{Authorizer, Site, testing::ssh},
    config::AutoFetch,
    vcs::git::{Git, testing::Sandbox},
};

use crate::common::Ui;

/// Asks like OpenSSH and answers like Bitbucket, to who has the key.
const BITBUCKET: &str = r#"home="$(cd "$(dirname "$0")/.." && pwd -P)"
for last; do :; done
[ "$last" = git@ssh.bitbucket.org ] || exit 255
trust=$("$SSH_ASKPASS" "The authenticity of host 'ssh.bitbucket.org (10.0.0.1)' can't be established.
ED25519 key fingerprint is SHA256:ybgmFkzwOSotHTHLJgHO0QN8L0xErw6vd0VhFA9m3SM.
Are you sure you want to continue connecting (yes/no/[fingerprint])? ")
[ "$trust" = yes ] || { echo 'Host key verification failed.' >&2; exit 255; }
key="$home/.ssh/gitatlas_bitbucket"
frase=$("$SSH_ASKPASS" "Enter passphrase for key '$key': ")
ssh-keygen -y -P "$frase" -f "$key" > /dev/null || { echo 'Permission denied (publickey).' >&2; exit 255; }
echo 'logged in as ana.'"#;

const DENIED: &str = "echo 'Permission denied (publickey).' >&2; exit 255";
const REFUSED: &str = "O servidor ainda não aceita esta chave. Confira se ela foi salva na sua \
                       conta e teste de novo.";

fn open_accounts(ui: &mut Ui) {
    ui.press("ctrl-,");
    ui.click("Contas");
}

fn config(ui: &Ui) -> String {
    fs::read_to_string(ui.dirs.home.join(".ssh/config")).unwrap_or_default()
}

fn copied(ui: &mut Ui) -> String {
    ui.with(|_, cx| cx.read_from_clipboard().and_then(|it| it.text())).unwrap_or_default()
}

fn enter(ui: &mut Ui, account: &str) {
    ui.click(&format!("Entrar {account}"));
    ui.wait_until("o caminho aparecer", |ui| ui.shows("Ver o que muda no computador"));
}

/// Until it asks for the key in the page.
fn connect(ui: &mut Ui, account: &str) {
    ui.click(&format!("Entrar {account}"));
    ui.wait_until("pedir a chave na página", |ui| ui.shows("Já colei"));
}

#[test]
fn an_account_is_connected_with_a_protected_key() {
    let mut ui = Ui::new();
    ssh(&ui.dirs.home, BITBUCKET);
    let key = ui.dirs.home.join(".ssh/gitatlas_bitbucket");
    open_accounts(&mut ui);
    ui.shot("contas");
    enter(&mut ui, "no Bitbucket");
    ui.click("Ver o que muda no computador");
    assert!(ui.shows("Host ssh.bitbucket.org bitbucket.org"));
    ui.shot("contas-entrar");
    ui.click("Esconder o que muda no computador");
    // Without a password it does not go on, as the user asked for one.
    ui.click("Entrar no Bitbucket");
    assert!(!key.exists());
    ui.fill("key-password", "frase boa");
    connect(&mut ui, "no Bitbucket");
    ui.shot("contas-colar");
    assert_eq!(config(&ui), "");
    ui.click("Copiar chave");
    let public = fs::read_to_string(key.with_extension("pub")).unwrap();
    assert_eq!(copied(&mut ui), public.trim());
    let open = |password: &str| {
        let mut keygen = Command::new("ssh-keygen");
        keygen.args(["-y", "-P", password, "-f"]).arg(&key).output().unwrap().status.success()
    };
    assert!(open("frase boa") && !open(""));

    ui.click("Já colei");
    // Neither the known server nor the password in the vault is asked about.
    ui.wait_until("conectar", |ui| {
        assert!(!ui.shows("Confiar em ssh.bitbucket.org?"));
        assert!(!ui.shows("Abrir a chave gitatlas_bitbucket"));
        ui.shows("Bitbucket conectado")
    });
    assert!(config(&ui).contains("IdentityFile ~/.ssh/gitatlas_bitbucket"));
    ui.shot("contas-conectado");
    ui.click("Concluir");
    assert!(ui.shows("Conectada como ana"));
    // The last step was the test.
    assert!(ui.shows("O Bitbucket reconheceu você"));

    let mut ui = ui.reopen();
    open_accounts(&mut ui);
    ui.wait_until("lembrar a conta", |ui| ui.shows("Conectada como ana"));
    ui.click("Testar a conexão com o Bitbucket");
    ui.wait_until("reconhecer", |ui| ui.shows("O Bitbucket reconheceu você"));
    ui.shot("contas-lista");
    ssh(&ui.dirs.home, DENIED);
    ui.click("Testar a conexão com o Bitbucket");
    ui.wait_until("não reconhecer", |ui| ui.shows(REFUSED));

    ui.click("Desconectar do Bitbucket");
    ui.shot("contas-desconectar");
    ui.click("Apagar também a chave deste computador");
    ui.click("Desconectar");
    ui.wait_until("desconectar", |ui| ui.shows("Entrar no Bitbucket"));
    assert_eq!(config(&ui), "");
    let key = ui.dirs.home.join(".ssh/gitatlas_bitbucket");
    ui.wait_until("apagar a chave", |_| !key.exists());
    assert!(!ui.shows("Conectada como ana"));
}

#[test]
fn a_key_that_is_not_accepted_can_be_tried_again() {
    let mut ui = Ui::new();
    let folder = ui.dirs.home.join(".ssh");
    fs::create_dir_all(&folder).unwrap();
    let mine = "Host loja\n  User ana\n";
    fs::write(folder.join("config"), mine).unwrap();
    fs::write(folder.join("id_ed25519"), "").unwrap();
    fs::write(folder.join("id_ed25519.pub"), "ssh-ed25519 AAAA ana\n").unwrap();
    open_accounts(&mut ui);
    enter(&mut ui, "no GitHub");
    ui.click("Usar a que tenho");
    ui.click("Trocar HTTPS por SSH");
    connect(&mut ui, "no GitHub");
    ui.click("Já colei");
    ui.wait_until("recusar", |ui| ui.shows(REFUSED));
    ui.shot("contas-recusada");
    // Only a key that gets in goes to the configuration.
    assert_eq!(config(&ui), mine);
    ui.click("Voltar para as contas");
    let home = ui.dirs.home.clone();
    let read = || fs::read_to_string(home.join(".ssh/config")).unwrap();
    ui.settle();
    assert_eq!(read(), mine);
    assert!(!home.join(".gitconfig").exists());

    enter(&mut ui, "no GitHub");
    ui.click("Usar a que tenho");
    ui.click("Trocar HTTPS por SSH");
    connect(&mut ui, "no GitHub");
    ui.click("Já colei");
    ui.wait_until("recusar", |ui| ui.shows(REFUSED));
    ssh(&home, "echo \"Hi ana! You've successfully authenticated\" >&2; exit 1");
    ui.click("Tentar de novo");
    ui.wait_until("conectar", |ui| ui.shows("GitHub conectado"));
    assert!(fs::read_to_string(home.join(".gitconfig")).unwrap().contains("https://github.com/"));
    ui.click("Concluir");

    // Another key, without losing the one that works if it goes wrong.
    ui.click("Trocar a chave do GitHub");
    ui.wait_until("o caminho aparecer", |ui| ui.shows("Ver o que muda no computador"));
    ui.click("Proteger com senha");
    ssh(&home, DENIED);
    ui.click("Trocar a chave");
    ui.wait_until("pedir a chave na página", |ui| ui.shows("Já colei"));
    ui.click("Já colei");
    ui.wait_until("recusar", |ui| ui.shows(REFUSED));
    assert!(read().contains("~/.ssh/id_ed25519"));
    // Closing the window in the middle changes nothing.
    let before = read();
    let mut ui = ui.reopen();
    assert_eq!(read(), before);

    // The key of the user is not ours to delete.
    open_accounts(&mut ui);
    ui.wait_until("lembrar a conta", |ui| ui.shows("Conectada como ana"));
    ui.click("Desconectar do GitHub");
    assert!(!ui.shows("Apagar também a chave deste computador"));
    ui.click("Desconectar");
    ui.wait_until("voltar como era", |_| read() == mine);
    assert!(!fs::read_to_string(home.join(".gitconfig")).unwrap().contains("insteadOf"));
    assert!(folder.join("id_ed25519").exists());
}

#[test]
fn there_can_be_a_second_account_and_a_server_of_ones_own() {
    let mut ui = Ui::new();
    ssh(&ui.dirs.home, "echo 'Bem-vinda'");
    open_accounts(&mut ui);
    ui.click("Adicionar outra conta");
    ui.fill("server", "não é servidor");
    ui.press("enter");
    assert!(ui.shows("Escreva só o nome do servidor, como em git.empresa.com."));
    ui.fill("server", "git.loja.com:2222");
    ui.shot("contas-servidor");
    ui.press("enter");
    ui.wait_until("o caminho aparecer", |ui| ui.shows("Ver o que muda no computador"));
    ui.click("Proteger com senha");
    connect(&mut ui, "em git.loja.com");
    // There is no telling where its page of keys is.
    assert!(!ui.shows("Abrir a página de chaves"));
    ui.click("Já colei");
    ui.wait_until("conectar", |ui| ui.shows("git.loja.com conectado"));
    ui.click("Concluir");
    assert!(config(&ui).contains("Host git.loja.com\n  Port 2222\n"));

    ui.click("Adicionar outra conta");
    ui.fill("server", "github.com");
    ui.fill("nickname", "trabalho");
    ui.press("enter");
    ui.wait_until("o caminho aparecer", |ui| ui.shows("Ver o que muda no computador"));
    // The addresses with HTTPS stay with the first account.
    assert!(!ui.shows("Trocar HTTPS por SSH"));
    ui.click("Proteger com senha");
    connect(&mut ui, "no GitHub (trabalho)");
    ui.click("Já colei");
    ui.wait_until("conectar", |ui| ui.shows("GitHub (trabalho) conectado"));
    ui.click("Concluir");
    assert!(config(&ui).contains("Host trabalho\n  HostName github.com\n"));
    assert!(ui.shows("Entrar no GitHub"));
}

/// Answers each request with the next answer.
fn site(answers: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let running = std::thread::spawn(move || {
        let answer = |answer: &str| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut request, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(size) = line.to_lowercase().strip_prefix("content-length:") {
                    length = size.trim().parse().unwrap();
                }
                request.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let (status, text) = answer.split_once(' ').unwrap();
            let size = text.len();
            let head = format!("HTTP/1.1 {status} X\r\nConnection: close\r\n");
            write!(stream, "{head}Content-Length: {size}\r\n\r\n{text}").unwrap();
            request + str::from_utf8(&body).unwrap()
        };
        answers.into_iter().map(answer).collect()
    });
    (address, running)
}

#[test]
fn with_a_permission_from_the_browser_the_key_goes_by_itself() {
    // Longer than one look at the window, or the code could be over before it is seen.
    const CODE: &str = r#"200 {"device_code":"d","user_code":"WDJB-MJHT","expires_in":900,
        "verification_uri":"https://github.com/login/device","interval":5}"#;
    let (address, requests) = site(vec![
        CODE,
        r#"400 {"error":"access_denied"}"#,
        CODE,
        r#"200 {"error":"authorization_pending"}"#,
        r#"200 {"access_token":"abc"}"#,
        "201 {}",
    ]);
    let github = Authorizer::github("gitatlas", &address, &address);
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Ui::open_with(dir, Git::default(), 1440., |startup| {
        startup.computer = startup.computer.clone().with_authorizer(Site::GitHub, github);
    });
    ssh(&ui.dirs.home, "echo 'Hi ana! You' >&2; exit 1");
    open_accounts(&mut ui);
    enter(&mut ui, "no GitHub");
    ui.click("Proteger com senha");
    ui.click("Entrar no GitHub");
    ui.wait_until("mostrar o código", |ui| ui.shows("WDJB-MJHT"));
    ui.shot("contas-código");
    let pass = |ui: &mut Ui| {
        ui.cx.advance_clock(std::time::Duration::from_secs(2));
        ui.settle();
    };
    ui.wait_until("negar", |ui| {
        pass(ui);
        ui.shows("O acesso foi negado no navegador.")
    });
    ui.click("Tentar de novo");
    ui.wait_until("mostrar o código", |ui| ui.shows("WDJB-MJHT"));
    ui.wait_until("conectar", |ui| {
        pass(ui);
        ui.shows("GitHub conectado")
    });
    let requests = requests.join().unwrap();
    let public = fs::read_to_string(ui.dirs.home.join(".ssh/gitatlas_github.pub")).unwrap();
    assert!(requests[5].contains(public.trim()), "{}", requests[5]);
    assert!(!ui.shows("Já colei"));
}

/// A repository whose server is behind this script.
fn behind(ssh: PathBuf) -> (Ui, Sandbox, tempfile::TempDir) {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let server = ana.with_server();
    let bruno = Sandbox::colleague(server.path());
    bruno.commit("b.txt", "do bruno\n", "Do Bruno");
    bruno.git(&["push", "-q", "origin", "HEAD"]);
    let address = format!("git@servidor:{}", server.path().display());
    ana.git(&["remote", "set-url", "origin", &address]);
    ana.git(&["config", "core.sshCommand", ssh.to_str().unwrap()]);
    ana.git(&["config", "ssh.variant", "simple"]);
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));
    (ui, ana, server)
}

#[test]
fn looking_for_news_uses_the_password_in_the_vault() {
    let folder = tempfile::tempdir().unwrap();
    let key = folder.path().join("chave");
    let program = folder.path().join("programs/ssh");
    // It asks more than once, as OpenSSH does.
    let script = format!(
        "ask() {{ [ \"$(\"$SSH_ASKPASS\" \"Enter passphrase for key '{}': \")\" = frase ]; }}\n\
         ask || ask || {{ {DENIED}; }}\nfor command; do :; done\neval \"$command\"",
        key.display()
    );
    ssh(folder.path(), &script);
    let (mut ui, _ana, _server) = behind(program);
    let home = ui.dirs.home.clone();
    let vault = gitatlas_core::accounts::testing::computer(&home).vault;
    vault.keep(&key, "frase").unwrap();
    ui.press("ctrl-,");
    ui.click("Git");
    ui.click("5 min");
    ui.press("escape");
    let workspace = ui.workspace.clone();
    let every = ui.with(|_, cx| workspace.read(cx).settings().auto_fetch);
    assert_eq!(every, AutoFetch::FiveMinutes);
    ui.wait_until("o commit aparecer", |ui| ui.shows("Puxar main, 1 commit"));

    // One that is no longer right is asked for, and not tried again and again.
    vault.keep(&key, "outra").unwrap();
    ui.click("Buscar");
    ui.wait_until("pedir a frase", |ui| ui.shows("Não era esta. Tente de novo."));
    ui.fill("question-secret", "frase");
    ui.click("Abrir a chave");
    ui.wait_until("a busca acabar", |ui| !ui.shows("Cancelar a operação"));
    assert!(ui.shows("Buscou agora"));
}

#[test]
fn a_question_about_a_password_leads_to_the_accounts() {
    let ana = Sandbox::new();
    ana.commit("a.txt", "um\n", "Início");
    let _server = ana.with_server();
    // Says that it needs a password.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}/x.git", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            lines.map_while(Result::ok).take_while(|line| !line.is_empty()).for_each(drop);
            let head = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\n\
                        Content-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).ok();
        }
    });
    ana.git(&["remote", "set-url", "origin", &address]);
    ana.git(&["config", "credential.helper", ""]);
    let mut ui = Ui::new();
    ui.open_folder(ana.path());
    ui.wait_until("as referências chegarem", |ui| ui.shows("origin/main"));
    ui.click("Buscar");
    ui.wait_until("pedir a senha", |ui| ui.shows("Usar SSH"));
    ui.shot("senha-ou-ssh");
    ui.click("Usar SSH");
    ui.wait_until("abrir as contas", |ui| ui.shows("Entrar em 127.0.0.1"));
    assert!(ui.shows("Ver o que muda no computador"));
    ui.click("Ver o que muda no computador");
    // It came from an address with HTTPS.
    assert!(ui.shows("[url \"git@127.0.0.1:\"]"));
    ui.click("Voltar para as contas");
    ui.press("escape");
    ui.wait_until("parar", |ui| !ui.shows("Cancelar a operação"));
}
