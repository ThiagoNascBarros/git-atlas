//! The history and the blame of a file (Atlas-040).

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::Modifiers;

use crate::common::Ui;

const TABS: &str = "use std::path::{Path, PathBuf};\n\n/// Uma aba para cada repositório aberto.\n\
                    pub struct Tabs {\n    tabs: Vec<Tab>,\n    active: Option<usize>,\n}\n\n\
                    impl Tabs {\n    pub fn open(&mut self, path: &Path) {\n        \
                    self.tabs.push(Tab::new(path));\n    }\n}\n";

/// Born with another name, renamed, and changed by someone else.
fn sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("src/window/tabs.rs", TABS, "Abre repositórios em abas");
    std::fs::create_dir_all(sandbox.path().join("src/session")).unwrap();
    sandbox.git(&["mv", "src/window/tabs.rs", "src/session/tabs.rs"]);
    sandbox.git(&["commit", "-qm", "Separa as abas da janela"]);
    let text = TABS.replace("        self.tabs.push(Tab::new(path));", {
        "        let tab = Tab::new(path);\n        self.tabs.push(tab.watch());"
    });
    sandbox.write("src/session/tabs.rs", &text);
    sandbox.git(&["commit", "-qa", "--author=Bia <bia@example.com>", "-m", "Avisa quando muda"]);
    sandbox
}

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

fn diff(ui: &mut Ui) -> String {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| repository.read(cx).diff().read(cx).text().to_owned())
}

fn subject(ui: &mut Ui) -> String {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| {
        let details = repository.read(cx).details().read(cx);
        details.details().map_or_else(String::new, |it| it.commit.subject.clone())
    })
}

#[test]
fn the_history_goes_through_the_old_name() {
    let sandbox = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click("Modificado tabs.rs");
    ui.shot("arquivo-menu");
    ui.click("Histórico do arquivo");
    assert!(ui.shows("Arquivo tabs.rs") && !ui.shows("Commit: Avisa quando muda"));
    assert!(ui.shows("Revisão: Separa as abas da janela, Era src/window/tabs.rs"));
    ui.click("Revisão: Abre repositórios em abas");
    assert_eq!(subject(&mut ui), "Abre repositórios em abas");
    assert!(diff(&mut ui).contains("+++ b/src/window/tabs.rs"));
    ui.shot("arquivo-historico");
    // The arrows go on, and the one below follows.
    ui.press("home");
    assert!(diff(&mut ui).contains("+        self.tabs.push(tab.watch());"));
    ui.click("Voltar ao grafo (Esc)");
    assert!(ui.shows("Commit: Avisa quando muda") && !ui.shows("Diferenças"));
}

#[test]
fn the_blame_tells_who_wrote_each_line() {
    let sandbox = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click("Modificado tabs.rs");
    ui.click("Blame do arquivo");
    assert!(ui.shows("Linha 1: Abre repositórios em abas"));
    assert!(ui.shows("Linha 11: Avisa quando muda") && ui.shows("Linha 12: Avisa quando muda"));
    ui.click("Linha 3: Abre repositórios em abas");
    assert_eq!(subject(&mut ui), "Abre repositórios em abas");
    ui.click("Linha 12: Avisa quando muda");
    assert_eq!(subject(&mut ui), "Avisa quando muda");
    ui.shot("arquivo-blame");
    ui.right_click("Linha 12: Avisa quando muda");
    ui.shot("arquivo-blame-menu");
    ui.click("Mostrar no grafo");
    assert!(ui.shows("Commit: Avisa quando muda") && !ui.shows("Arquivo tabs.rs"));
}

#[test]
fn goes_back_to_an_older_revision() {
    let sandbox = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click("Modificado tabs.rs");
    ui.click("Blame do arquivo");
    ui.right_click("Linha 12: Avisa quando muda");
    ui.click("Ver antes deste commit");
    assert!(
        ui.shows("Linha 11: Abre repositórios em abas") && !ui.shows("Linha 14: Avisa quando muda")
    );
    let before = sandbox.git(&["rev-parse", "HEAD~1"]);
    assert!(ui.shows(&format!("Revisão: {}", &before[..7])));
    // One more, under the old name.
    ui.click("Revisão anterior");
    let first = sandbox.git(&["rev-parse", "HEAD~2"]);
    assert!(ui.shows(&format!("Revisão: {}", &first[..7])));
    ui.click(&format!("Revisão: {}", &first[..7]));
    ui.shot("arquivo-revisoes");
    let last = sandbox.git(&["rev-parse", "HEAD"]);
    ui.click(&format!("{}  Avisa quando muda", &last[..7]));
    assert!(ui.shows("Linha 12: Avisa quando muda"));
    ui.press("backspace");
    assert!(ui.shows(&format!("Revisão: {}", &before[..7])));
}

#[test]
fn some_lines_have_a_history_of_their_own() {
    let sandbox = sandbox();
    // What is in the folder moves the lines.
    let text = sandbox.read("src/session/tabs.rs");
    sandbox.write("src/session/tabs.rs", &format!("// Sessão\n{text}"));
    let mut ui = open(&sandbox);
    ui.right_click("Modificado tabs.rs");
    ui.click("Blame do arquivo");
    assert!(ui.shows("Linha 1: Ainda sem commit"));
    ui.click("Linha 11: Abre repositórios em abas");
    let shift = Modifiers { shift: true, ..Modifiers::default() };
    ui.click_with("Linha 13: Avisa quando muda", shift);
    ui.right_click("Linha 12: Avisa quando muda");
    ui.click("Histórico das linhas 11 a 13");
    assert!(ui.shows("Só linhas 11 a 13"));
    assert!(
        ui.shows("Revisão: Avisa quando muda") && ui.shows("Revisão: Abre repositórios em abas")
    );
    // It only moved the file: these lines stayed the same.
    assert!(!ui.shows("Revisão: Separa as abas da janela, Era src/window/tabs.rs"));
    // The first comes open, with only these lines.
    let patch = diff(&mut ui);
    assert!(patch.contains("+        let tab") && !patch.contains("Option<usize>"), "{patch}");
    ui.shot("arquivo-linhas");
    ui.click("Ver o histórico do arquivo todo");
    assert!(ui.shows("Revisão: Separa as abas da janela, Era src/window/tabs.rs"));
}

#[test]
fn the_keyboard_is_enough() {
    let sandbox = sandbox();
    let mut ui = open(&sandbox);
    ui.click("Modificado tabs.rs");
    ui.click("Histórico e blame do arquivo");
    ui.press("down enter");
    assert!(ui.shows("Linha 1: Abre repositórios em abas"));
    ui.press("down shift-down enter");
    assert!(ui.shows("Só linhas 1 a 2"));
    ui.press("escape");
    assert!(!ui.shows("Só linhas 1 a 2") && ui.shows("Arquivo tabs.rs"));
    ui.press("escape");
    assert!(!ui.shows("Arquivo tabs.rs"));
}

#[test]
fn follows_what_changes_in_the_folder() {
    let sandbox = sandbox();
    let text = sandbox.read("src/session/tabs.rs");
    sandbox.write("src/session/tabs.rs", &format!("// Sessão\n{text}"));
    let mut ui = open(&sandbox);
    ui.right_click("Modificado tabs.rs");
    ui.click("Blame do arquivo");
    assert!(ui.shows("Linha 1: Ainda sem commit"));
    sandbox.git(&["commit", "-qam", "Diz o que é"]);
    ui.wait_until("o blame mostra o commit", |ui| ui.shows("Linha 1: Diz o que é"));
}

#[test]
fn a_file_without_lines_says_why() {
    let sandbox = Sandbox::new();
    std::fs::write(sandbox.path().join("dados.bin"), [0; 600]).unwrap();
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Dados"]);
    sandbox.write("novo.txt", "um\n");
    let mut ui = open(&sandbox);
    // Git knows nothing of this one.
    ui.right_click("Novo novo.txt");
    assert!(!ui.shows("Blame do arquivo"));
    ui.press("escape");
    ui.click("Commit: Dados");
    ui.right_click("Novo dados.bin");
    ui.click("Blame do arquivo");
    assert!(ui.shows("Arquivo binário, sem linhas para mostrar de quem são."));
}

#[test]
fn the_keyboard_goes_back_to_the_graph() {
    let sandbox = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click("Modificado tabs.rs");
    ui.click("Blame do arquivo");
    ui.press("escape");
    ui.press("down down");
    assert_eq!(subject(&mut ui), "Abre repositórios em abas");
    ui.right_click("Novo tabs.rs");
    ui.click("Histórico do arquivo");
    ui.press("escape");
    ui.press("up");
    assert_eq!(subject(&mut ui), "Separa as abas da janela");
    ui.press("home");
    ui.right_click("Modificado tabs.rs");
    ui.click("Blame do arquivo");
    ui.press("escape");
    ui.press("ctrl-k");
    ui.type_text("Avisa");
    ui.wait_until("the search", |ui| ui.shows("1 de 1"));
}
