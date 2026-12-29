//! Cloning and creating repositories (Atlas-029).

use std::{fs, net::TcpListener};

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// The name of the repository on screen.
fn open_name(ui: &mut Ui) -> Option<String> {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| Some(workspace.read(cx).repository(cx)?.read(cx).name().to_string()))
}

#[test]
fn clones_a_repository_and_opens_it() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    let folder = tempfile::tempdir().unwrap();
    let server = folder.path().join("loja.git");
    sandbox.git(&["clone", "-q", "--bare", ".", server.to_str().unwrap()]);
    let mut ui = Ui::new();
    ui.click("Clonar repositório");
    ui.fill("clone-address", "loja");
    ui.press("enter");
    let wrong = "Use um endereço https://, ssh://, usuario@servidor:pasta ou uma pasta.";
    assert!(ui.shows(wrong));
    ui.fill("clone-address", &format!("file://{}", server.display()));
    assert!(!ui.shows(wrong));
    ui.shot("clonar");
    // What is already there is not touched.
    let place = ui.dirs.home.join("Projetos/loja");
    fs::create_dir_all(&place).unwrap();
    fs::write(place.join("meu.txt"), "meu").unwrap();
    ui.click("Clonar");
    let taken = format!("{} já existe e não está vazia.", place.display());
    ui.wait_until("recusar", |ui| ui.shows(&taken));
    assert_eq!(fs::read_to_string(place.join("meu.txt")).unwrap(), "meu");
    ui.fill("clone-folder", "~/Projetos/outra");
    ui.click("Só os commits mais recentes. Baixa menos e mostra menos história.");
    ui.click("Clonar");
    ui.wait_until("abrir", |ui| open_name(ui).as_deref() == Some("outra"));
    assert!(ui.dirs.home.join("Projetos/outra/a.txt").exists());
    assert!(!ui.shows("Clonar"));
}

#[test]
fn a_clone_can_be_cancelled() {
    // Accepts and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("git://127.0.0.1:{}/loja", silent.local_addr().unwrap().port());
    let mut ui = Ui::new();
    ui.click("Clonar repositório");
    ui.fill("clone-address", &address);
    ui.click("Clonar");
    let _connection = silent.accept().unwrap();
    assert!(ui.shows("Conectando"));
    ui.shot("clonando");
    ui.click("Cancelar");
    ui.wait_until("parar", |ui| ui.shows("Clonar"));
    assert!(!ui.dirs.home.join("Projetos/loja").exists());
    // Now it only closes.
    ui.click("Cancelar");
    assert!(!ui.shows("Clonar") && ui.shows("Clonar repositório"));
}

#[test]
fn creates_a_repository_and_opens_it() {
    let mut ui = Ui::new();
    ui.click("Criar repositório");
    ui.fill("new-name", "a/b");
    ui.press("enter");
    assert!(ui.shows("Use um nome sem barras."));
    ui.fill("new-name", "meu-projeto");
    ui.click("Ignorar arquivos de");
    ui.click("Rust");
    ui.click("Licença");
    ui.click("MIT");
    ui.fill("new-branch", "a..b");
    ui.press("enter");
    let wrong =
        "\"a..b\" não serve como nome de branch. Use letras, números, - _ . e / sem espaços.";
    ui.wait_until("recusar", |ui| ui.shows(wrong));
    ui.fill("new-branch", "trunk");
    ui.shot("criar");
    ui.press("enter");
    ui.wait_until("abrir", |ui| open_name(ui).as_deref() == Some("meu-projeto"));
    let folder = ui.dirs.home.join("Projetos/meu-projeto");
    assert!(fs::read_to_string(folder.join(".gitignore")).unwrap().contains("target/"));
    assert!(folder.join("LICENSE").exists());
    assert_eq!(fs::read_to_string(folder.join(".git/HEAD")).unwrap(), "ref: refs/heads/trunk\n");
}
