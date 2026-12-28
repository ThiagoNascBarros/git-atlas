//! What another program does to the repository shows up by itself (Atlas-011).

use gitatlas::views::repository::history::Selection;
use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

fn selected(ui: &mut Ui) -> Option<Selection> {
    let history = ui.history();
    ui.with(|_, cx| history.read(cx).selected().cloned())
}

fn subject(ui: &mut Ui) -> String {
    let history = ui.history();
    ui.with(|_, cx| {
        let history = history.read(cx);
        let Some(Selection::Commit(hash)) = history.selected() else { return String::new() };
        let commit = history.commits().iter().find(|commit| commit.hash == *hash);
        commit.map(|commit| commit.subject.clone()).unwrap_or_default()
    })
}

/// Where the list is in memory: it moves when the history is read again.
fn list(ui: &mut Ui) -> usize {
    let history = ui.history();
    ui.with(|_, cx| history.read(cx).commits().as_ptr().addr())
}

fn diff(ui: &mut Ui) -> String {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| repository.read(cx).diff().read(cx).text().to_string())
}

/// More commits than fit in the window.
fn long(ui: &mut Ui) -> Sandbox {
    let sandbox = Sandbox::new();
    for number in 1..=80 {
        sandbox.commit("a.txt", &format!("{number}\n"), &format!("Commit {number}"));
    }
    ui.open_folder(sandbox.path());
    sandbox
}

#[test]
fn files_commits_and_branches_show_up() {
    let (mut ui, sandbox) = Ui::with_repository();
    assert!(!ui.shows("Alterações locais"));
    sandbox.write("nova/pasta/b.txt", "um\n");
    ui.wait_until("a alteração aparecer", |ui| ui.shows("Alterações locais"));
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Feito no terminal"]);
    ui.wait_until("o commit aparecer", |ui| {
        ui.shows("Commit: Feito no terminal") && !ui.shows("Alterações locais")
    });
    // The folder that was made after the repository opened is watched too.
    sandbox.write("nova/pasta/b.txt", "dois\n");
    ui.wait_until("a pasta nova ser observada", |ui| ui.shows("Alterações locais"));
    sandbox.git(&["switch", "-q", "-c", "feature/nova"]);
    let repository = ui.repository().unwrap();
    ui.wait_until("a branch aparecer", |ui| {
        ui.with(|_, cx| {
            let references = repository.read(cx).references().read(cx).references();
            references.current().is_some_and(|branch| branch.name == "feature/nova")
        })
    });
}

#[test]
fn keeps_the_selection_and_the_place_in_the_list() {
    let mut ui = Ui::new();
    let sandbox = long(&mut ui);
    ui.click("Commit: Commit 80");
    for _ in 0..3 {
        ui.press("pagedown");
    }
    ui.click("Commit: Commit 25");
    let place = ui.bounds("Commit: Commit 25");
    sandbox.commit("a.txt", "fim\n", "Outro");
    let history = ui.history();
    ui.wait_until("o commit chegar", |ui| ui.with(|_, cx| history.read(cx).commits().len() == 81));
    assert_eq!(subject(&mut ui), "Commit 25");
    assert_eq!(ui.bounds("Commit: Commit 25"), place);
    sandbox.write("a.txt", "local\n");
    ui.wait_until("a linha das alterações entrar", |ui| {
        ui.with(|_, cx| history.read(cx).has_local_changes())
    });
    assert_eq!(ui.bounds("Commit: Commit 25"), place);
}

#[test]
fn what_did_not_change_is_not_read_again() {
    let (mut ui, sandbox) = Ui::with_repository();
    sandbox.write("a.txt", "dois\n");
    ui.wait_until("a alteração aparecer", |ui| ui.shows("Alterações locais"));
    let before = list(&mut ui);
    sandbox.write("b.txt", "um\n");
    let repository = ui.repository().unwrap();
    let files = |ui: &mut Ui| ui.with(|_, cx| repository.read(cx).status().changed_files());
    ui.wait_until("o segundo arquivo aparecer", |ui| files(ui) == 2);
    // Another name for a commit that is already there.
    sandbox.git(&["branch", "outra"]);
    ui.wait_until("a branch aparecer", |ui| {
        ui.with(|_, cx| repository.read(cx).references().read(cx).references().local.len() == 2)
    });
    assert_eq!(list(&mut ui), before);
}

#[test]
fn the_open_diff_follows_the_file() {
    let (mut ui, sandbox) = Ui::with_repository();
    sandbox.write("a.txt", "dois\n");
    ui.wait_until("a alteração aparecer", |ui| ui.shows("Alterações locais"));
    ui.click("Alterações locais");
    ui.click("Modificado a.txt");
    ui.wait_until("o diff abrir", |ui| diff(ui).contains("dois"));
    sandbox.write("a.txt", "três\n");
    ui.wait_until("o diff mudar", |ui| diff(ui).contains("três"));
    sandbox.write("a.txt", "um\n");
    ui.wait_until("o diff fechar", |ui| {
        !ui.shows("Fechar diferenças") && !ui.shows("Alterações locais")
    });
    // What was selected no longer exists.
    assert_eq!(subject(&mut ui), "Início");
}

#[test]
fn a_selected_commit_that_leaves_gives_place_to_the_current_one() {
    let (mut ui, sandbox) = Ui::with_repository();
    ui.click("Commit: Início");
    assert_eq!(subject(&mut ui), "Início");
    sandbox.git(&["commit", "-q", "--amend", "-m", "Refeito"]);
    ui.wait_until("a seleção mudar", |ui| subject(ui) == "Refeito");
    assert!(matches!(selected(&mut ui), Some(Selection::Commit(_))));
}
