//! The settings screen (Atlas-074).

use gitatlas_core::{config::ThemeChoice, vcs::git::Git};

use crate::{common::Ui, start::git_with_version};

fn theme(ui: &mut Ui) -> ThemeChoice {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| workspace.read(cx).settings().theme)
}

#[test]
fn opens_from_the_start_screen_and_goes_back() {
    let mut ui = Ui::new();
    ui.click("Configurações");
    assert!(ui.shows("Aparência") && !ui.shows("Abrir pasta"));
    ui.click("Voltar");
    assert!(ui.shows("Abrir pasta"));
    ui.press("ctrl-,");
    assert!(ui.shows("Aparência"));
    ui.press("escape");
    assert!(ui.shows("Abrir pasta"));
}

#[test]
fn goes_back_to_the_repository_it_came_from() {
    let (mut ui, _sandbox) = Ui::with_repository();
    ui.click("Configurações");
    assert!(ui.shows("Aparência"));
    ui.click("Voltar");
    assert!(ui.shows("Branch atual: main"));
}

#[test]
fn the_theme_is_kept_and_can_follow_the_system_again() {
    let mut ui = Ui::new();
    ui.press("ctrl-,");
    ui.click("Claro");
    assert_eq!(theme(&mut ui), ThemeChoice::Light);
    ui.shot("configurações-aparência");
    let mut ui = ui.reopen();
    assert_eq!(theme(&mut ui), ThemeChoice::Light);
    ui.press("ctrl-,");
    ui.click("Do sistema");
    assert_eq!(theme(&mut ui), ThemeChoice::System);
}

#[test]
fn says_which_git_it_uses() {
    let dir = tempfile::tempdir().unwrap();
    let git = git_with_version(dir.path(), "2.31.4");
    let program = git.program().to_string_lossy().into_owned();
    let mut ui = Ui::open(dir, git, 1440.);
    assert!(!ui.shows(&format!("Git 2.31.4, em {program}")));
    ui.press("ctrl-,");
    ui.click("Git");
    assert!(ui.shows(&format!("Git 2.31.4, em {program}")));
    ui.shot("configurações-git");
}

#[test]
fn another_git_is_only_kept_if_it_answers() {
    let (mut ui, _sandbox) = Ui::with_repository();
    let other = git_with_version(ui.folder(), "2.31.4").program().to_os_string();
    let workspace = ui.workspace.clone();
    let choose = |ui: &mut Ui, program: std::path::PathBuf| {
        ui.with(|window, cx| workspace.update(cx, |it, cx| it.use_git(program, window, cx)));
        ui.settle();
    };
    choose(&mut ui, "/etc/hostname".into());
    assert!(ui.shows("/etc/hostname não é um Git que funcione. O de antes continua."));
    choose(&mut ui, other.clone().into());
    assert!(ui.shows("Branch atual: main"));
    let mut ui = ui.reopen();
    let program = ui.workspace.clone();
    let program = ui.with(|_, cx| program.read(cx).git().clone());
    assert_eq!(program, Git::new(other));
}

#[test]
fn copies_what_a_problem_report_needs() {
    let mut ui = Ui::new();
    ui.press("ctrl-,");
    ui.click("Sobre");
    ui.shot("configurações-sobre");
    ui.click("Copiar");
    let copied = ui.with(|_, cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap();
    assert!(copied.starts_with(concat!("GitAtlas ", env!("CARGO_PKG_VERSION"), "\nGit 2.")));
    assert!(copied.contains("\nSistema: "));
}

#[test]
fn motion_can_be_reduced() {
    let mut ui = Ui::new();
    ui.press("ctrl-,");
    ui.click("Reduzir movimento");
    // The tests always run without motion. If it was not kept, this would turn it on.
    let mut ui = ui.reopen();
    ui.press("ctrl-,");
    ui.click("Reduzir movimento");
    assert!(!ui.with(|_, cx| cx.reduce_motion()));
}
