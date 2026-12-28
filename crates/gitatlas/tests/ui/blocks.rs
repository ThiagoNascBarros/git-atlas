//! Only some of the changes of a file in the next commit (Atlas-015).

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::component::diff::{DiffLineRange, DiffSide};

use crate::common::Ui;

const BEFORE: &str = "impl Graph {\r\n    fn a() {}\r\n\r\n    fn b() {}\r\n\r\n    fn c() {}\r\n}";

fn after() -> String {
    BEFORE.replace("fn a()", "fn primeira()").replace("fn c()", "fn ultima()")
}

/// With the diff of a file with two changes open.
fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("grafo.rs", BEFORE, "Início");
    sandbox.write("grafo.rs", &after());
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    ui.click("Modificado grafo.rs");
    (ui, sandbox)
}

fn staged(sandbox: &Sandbox) -> String {
    sandbox.git(&["show", ":grafo.rs"])
}

#[test]
fn a_block_goes_and_comes_back() {
    let (mut ui, sandbox) = open();
    ui.shot("trechos");
    ui.click("Preparar trecho 2");
    let last = BEFORE.replace("fn c()", "fn ultima()");
    ui.wait_until("o trecho entrar", |_| staged(&sandbox) == last);
    // What is left on this side is the other one.
    ui.wait_until("o trecho sair da tela", |ui| !ui.shows("Preparar trecho 2"));
    ui.click("Preparar trecho 1");
    ui.wait_until("tudo entrar", |_| staged(&sandbox) == after());
    ui.wait_until("a lista mudar", |ui| !ui.shows("Preparar tudo"));
    ui.click("Modificado grafo.rs");
    ui.click("Retirar trecho 1");
    ui.wait_until("o trecho sair", |_| staged(&sandbox) == last);
}

#[test]
fn only_the_selected_lines() {
    let (mut ui, sandbox) = open();
    let diff = ui.repository().unwrap();
    let diff = ui.with(|_, cx| diff.read(cx).diff().clone());
    let range = DiffLineRange::new("grafo.rs", DiffSide::Modified, 1, 3);
    ui.with(|_, cx| diff.update(cx, |diff, cx| diff.select_lines(range, cx)));
    ui.settle();
    ui.shot("linhas");
    ui.click("Preparar 1 linha");
    let both = BEFORE.replace("    fn a() {}\r\n", "    fn a() {}\r\n    fn primeira() {}\r\n");
    ui.wait_until("a linha entrar", |_| staged(&sandbox) == both);
}

#[test]
fn not_in_a_commit_nor_without_the_spaces() {
    let (mut ui, _sandbox) = open();
    ui.click("Ignorar espaços");
    assert!(!ui.shows("Preparar trecho 1"));
    ui.click("Mostrar espaços");
    assert!(ui.shows("Preparar trecho 1"));
    ui.click("Commit: Início");
    ui.click("Novo grafo.rs");
    assert!(!ui.shows("Preparar trecho 1"));
}
