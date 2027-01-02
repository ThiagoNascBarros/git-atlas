//! The window: panels, theme and what it remembers (Atlas-002).

use crate::common::Ui;
use gitatlas_core::{
    config::{Layout, Settings, Startup, ThemeChoice},
    vcs::git::testing::Sandbox,
};
use gpui_kit::{component::ActiveTheme as _, point, px};

fn is_dark(ui: &mut Ui) -> bool {
    ui.with(|_, cx| cx.theme().mode.is_dark())
}

fn layout(ui: &mut Ui) -> Layout {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| workspace.read(cx).repository(cx).unwrap().read(cx).layout())
}

fn with_change() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.write("a.txt", "dois\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox)
}

#[test]
fn panels_have_the_sizes_of_the_design() {
    let (mut ui, _sandbox) = Ui::with_repository();
    let references = ui.bounds("Referências");
    let graph = ui.bounds("Histórico");
    let changes = ui.bounds("Painel do commit");
    assert_eq!((references.left(), references.size.width), (px(8.), px(256.)));
    assert_eq!(graph.left() - references.right(), px(6.));
    assert_eq!(changes.size.width, px(352.));
    assert_eq!(changes.right(), px(1432.));
    ui.shot("painéis");
}

#[test]
fn a_panel_keeps_the_size_it_was_given() {
    let (mut ui, sandbox) = with_change();
    let edge = ui.bounds("Referências").right() + px(3.);
    ui.drag(point(edge, px(400.)), point(edge + px(60.), px(400.)));
    assert_eq!(ui.bounds("Referências").size.width, px(316.));
    ui.click("Modificado a.txt");
    let edge = ui.bounds("Diferenças").top() - px(3.);
    ui.drag(point(px(700.), edge), point(px(700.), edge - px(100.)));
    let changed = layout(&mut ui);
    assert_eq!((changed.references, changed.diff), (316., 340.));

    let mut ui = ui.reopen();
    ui.open_folder(sandbox.path());
    assert_eq!(layout(&mut ui), changed);
    assert_eq!(ui.bounds("Referências").size.width, px(316.));
}

#[test]
fn a_narrow_window_leaves_the_references_out() {
    assert!(Ui::with_repository_in(1120.).0.shows("Referências"));
    let (mut ui, _sandbox) = Ui::with_repository_in(900.);
    assert!(!ui.shows("Referências"));
    assert_eq!(ui.bounds("Histórico").left(), px(8.));
    assert_eq!(ui.bounds("Painel do commit").right(), px(892.));
    assert!(ui.bounds("Histórico").size.width > px(400.));
    ui.shot("janela-estreita");
}

#[test]
fn the_toolbar_fits_in_any_width() {
    for width in [900., 1000., 1119., 1120., 1200., 1419., 1420., 1440., 1559., 1560., 1920.] {
        let (mut ui, _sandbox) = Ui::with_repository_in(width);
        let settings = ui.bounds("Configurações").right();
        assert!(settings <= px(width), "{width}: as configurações acabam em {settings}");
        // Numbers beside the names take room from the search, and it still has to be of use.
        let search = ui.bounds("Buscar commits").size.width;
        assert!(search >= px(200.), "{width}: a busca tem {search}");
    }
}

#[test]
fn the_theme_follows_the_status_bar_and_is_remembered() {
    let (mut ui, sandbox) = Ui::with_repository();
    let settings = |ui: &Ui| Settings::load(&ui.dirs.settings_file()).unwrap();
    assert_eq!(settings(&ui).theme, ThemeChoice::System);
    let (before, after, choice) = match is_dark(&mut ui) {
        true => ("Tema: Escuro", "Tema: Claro", ThemeChoice::Light),
        false => ("Tema: Claro", "Tema: Escuro", ThemeChoice::Dark),
    };
    ui.click(before);
    assert!(ui.shows(after));
    assert_eq!(settings(&ui).theme, choice);
    let mut ui = ui.reopen();
    ui.open_folder(sandbox.path());
    assert!(ui.shows(after));
}

#[test]
fn damaged_files_are_replaced_by_the_defaults() {
    let ui = Ui::new();
    std::fs::create_dir_all(&ui.dirs.config).unwrap();
    std::fs::write(ui.dirs.settings_file(), "{ quebrado").unwrap();
    let ui = ui.reopen();
    assert!(Startup::load(ui.dirs.clone()).problems.is_empty());
    assert!(ui.dirs.config.join("settings.json.bak").exists());
}
