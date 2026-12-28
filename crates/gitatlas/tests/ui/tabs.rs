//! Tabs and the session (Atlas-004).

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::{point, px};

use crate::common::Ui;

/// The names of the tabs, with the active one between brackets.
fn tabs(ui: &mut Ui) -> String {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| {
        let strip = workspace.read(cx).strip().read(cx);
        let names = strip.items().iter().enumerate().map(|(index, item)| {
            if strip.active() == Some(index) {
                format!("[{}]", item.name)
            } else {
                item.name.to_string()
            }
        });
        names.collect::<Vec<_>>().join(" ")
    })
}

fn open(ui: &mut Ui, name: &str) {
    let folder = ui.repository_folder(name);
    ui.open_folder(&folder);
}

#[test]
fn each_repository_has_one_tab() {
    let mut ui = Ui::new();
    for name in ["loja", "site", "notas"] {
        open(&mut ui, name);
    }
    assert_eq!(tabs(&mut ui), "loja site [notas]");
    ui.shot("abas");
    open(&mut ui, "loja");
    assert_eq!(tabs(&mut ui), "[loja] site notas");
    ui.click("site");
    assert_eq!(tabs(&mut ui), "loja [site] notas");
    ui.press("ctrl-tab ctrl-tab");
    assert_eq!(tabs(&mut ui), "[loja] site notas");
    ui.press("ctrl-shift-tab");
    assert_eq!(tabs(&mut ui), "loja site [notas]");
    ui.click("Fechar site");
    assert_eq!(tabs(&mut ui), "loja [notas]");
    ui.press("ctrl-w");
    assert_eq!(tabs(&mut ui), "[loja]");
    ui.click("Abrir outro repositório");
    assert_eq!(tabs(&mut ui), "loja");
    assert!(ui.shows("Abrir pasta"));
    ui.click("loja");
    ui.press("ctrl-w");
    assert!(ui.shows("Abrir pasta") && !ui.shows("Abrir outro repositório"));
}

#[test]
fn the_session_comes_back_without_what_is_gone() {
    let mut ui = Ui::new();
    for name in ["loja", "site", "notas"] {
        open(&mut ui, name);
    }
    ui.click("site");
    let gone = ui.repository_folder("loja");
    std::fs::rename(&gone, gone.with_file_name("outra")).unwrap();
    let mut ui = ui.reopen();
    assert_eq!(tabs(&mut ui), "loja [site] notas");
    assert!(ui.shows("Branch atual: main"));
    ui.click("loja");
    assert!(ui.repository().is_none() && ui.shows("Tentar de novo"));
    ui.shot("repositório-sumiu");
    std::fs::rename(gone.with_file_name("outra"), &gone).unwrap();
    ui.click("Tentar de novo");
    assert!(ui.shows("Branch atual: main"));
}

#[test]
fn a_size_changed_in_one_tab_is_the_same_in_the_others() {
    let sandbox = Sandbox::new();
    let mut ui = Ui::new();
    open(&mut ui, "loja");
    ui.open_folder(sandbox.path());
    let edge = ui.bounds("Referências").right() + px(3.);
    ui.drag(point(edge, px(400.)), point(edge + px(60.), px(400.)));
    ui.click("loja");
    assert_eq!(ui.bounds("Referências").size.width, px(316.));
}

#[test]
fn the_shortcuts_work_from_the_start_screen() {
    let mut ui = Ui::new();
    open(&mut ui, "loja");
    ui.press("ctrl-t");
    assert_eq!(tabs(&mut ui), "loja");
    ui.press("ctrl-shift-tab");
    assert_eq!(tabs(&mut ui), "[loja]");
    ui.press("ctrl-,");
    ui.click("Voltar");
    ui.press("ctrl-t");
    assert_eq!(tabs(&mut ui), "loja");
    ui.press("ctrl-tab");
    assert_eq!(tabs(&mut ui), "[loja]");
    // With the keyboard in something that is not there any more.
    ui.press("ctrl-k ctrl-t");
    assert_eq!(tabs(&mut ui), "loja");
    ui.press("ctrl-tab");
    assert_eq!(tabs(&mut ui), "[loja]");
}
