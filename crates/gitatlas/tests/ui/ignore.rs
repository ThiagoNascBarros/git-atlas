//! Files that Git should not see (Atlas-020).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.write("a.txt", "dois\n");
    sandbox.write("saida/um.log", "novo\n");
    sandbox.write("saida/dois.log", "novo\n");
    sandbox.write("tres.log", "novo\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

#[test]
fn ignores_a_file_an_extension_or_a_folder() {
    for (item, pattern, is_left) in [
        ("Ignorar um.log", "/saida/um.log\n", [false, true, true]),
        ("Ignorar a pasta saida", "/saida/\n", [false, false, true]),
        ("Ignorar arquivos .log", "*.log\n", [false, false, false]),
    ] {
        let (mut ui, sandbox) = open();
        ui.right_click("Novo um.log");
        if pattern.starts_with('*') {
            ui.shot("ignorar-menu");
        }
        ui.click(item);
        ui.wait_until("o arquivo sair", |ui| !ui.shows("Novo um.log"));
        assert_eq!(sandbox.read(".gitignore"), pattern);
        let names = ["Novo um.log", "Novo dois.log", "Novo tres.log"];
        assert_eq!(names.map(|name| ui.shows(name)), is_left);
        ui.click("Desfazer isto");
        ui.wait_until("o arquivo voltar", |ui| ui.shows("Novo um.log"));
        assert!(!sandbox.path().join(".gitignore").exists());
    }
}

#[test]
fn ignores_all_the_selected_files() {
    let (mut ui, sandbox) = open();
    ui.click("Novo dois.log");
    ui.press("shift-down");
    ui.right_click("Novo um.log");
    assert!(!ui.shows("Ignorar a pasta saida"));
    ui.click("Ignorar 2 arquivos");
    ui.wait_until("os arquivos saírem", |ui| !ui.shows("Novo um.log"));
    assert_eq!(sandbox.read(".gitignore"), "/saida/dois.log\n/saida/um.log\n");
}

#[test]
fn a_file_with_changes_stops_being_tracked() {
    let (mut ui, sandbox) = open();
    ui.right_click("Modificado a.txt");
    assert!(!ui.shows("Ignorar a.txt"));
    ui.click("Parar de rastrear a.txt");
    ui.wait_until("o arquivo sair", |ui| ui.shows("Apagado a.txt"));
    assert_eq!(sandbox.read("a.txt"), "dois\n");
    assert_eq!(sandbox.read(".gitignore"), "/a.txt\n");
    ui.shot("parar-de-rastrear");
}

#[test]
fn edits_the_whole_file() {
    let (mut ui, sandbox) = open();
    sandbox.write(".gitignore", "*.log\r\n");
    ui.click("Ferramentas das alterações");
    ui.click("Editar o .gitignore");
    ui.wait_until("o editor abrir", |ui| ui.shows("Salvar o .gitignore"));
    ui.press("ctrl-end");
    ui.type_text("/a");
    ui.shot("gitignore");
    // What someone else writes in the meantime is not lost, and neither is what is in the field.
    sandbox.write(".gitignore", "*.o\r\n");
    ui.click("Salvar o .gitignore");
    ui.wait_until("o aviso aparecer", |ui| {
        ui.shows(".gitignore mudou enquanto você editava. Copie o que escreveu e abra outra vez.")
    });
    assert!(ui.shows("Salvar o .gitignore"));
    ui.shot("gitignore-mudou");
    sandbox.write(".gitignore", "*.log\r\n");
    ui.click("Salvar o .gitignore");
    ui.wait_until("o editor fechar", |ui| !ui.shows("Salvar o .gitignore"));
    assert_eq!(sandbox.read(".gitignore"), "*.log\r\n/a");
}

#[test]
fn the_keyboard_saves_and_the_window_waits_for_it() {
    let (mut ui, sandbox) = open();
    ui.click("Ferramentas das alterações");
    ui.click("Editar o .gitignore");
    ui.wait_until("o editor abrir", |ui| ui.shows("Salvar o .gitignore"));
    ui.type_text("*.log");
    sandbox.write(".gitignore", "*.o\n");
    ui.press("ctrl-enter");
    ui.wait_until("o aviso aparecer", |ui| {
        ui.shows(".gitignore mudou enquanto você editava. Copie o que escreveu e abra outra vez.")
    });
    assert!(ui.shows("Salvar o .gitignore"));
    std::fs::remove_file(sandbox.path().join(".gitignore")).unwrap();
    ui.press("ctrl-enter");
    ui.wait_until("o editor fechar", |ui| !ui.shows("Salvar o .gitignore"));
    assert_eq!(sandbox.read(".gitignore"), "*.log");
}
