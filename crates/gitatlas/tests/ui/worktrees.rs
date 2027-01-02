//! The same repository in more than one folder (Atlas-042).

use std::{fs, path::PathBuf};

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// On `main`, with two other branches and a place for other folders.
fn sandbox() -> (Sandbox, TempDir, PathBuf) {
    let sandbox = Sandbox::new();
    sandbox.commit("src/tabs.rs", "um\n", "Abas");
    sandbox.commit("CHANGELOG.md", "um\n", "Notas");
    sandbox.git(&["branch", "fix/abas"]);
    sandbox.git(&["branch", "develop"]);
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().canonicalize().unwrap();
    (sandbox, place, folder)
}

fn add(sandbox: &Sandbox, folder: &std::path::Path, branch: &str) {
    sandbox.git(&["worktree", "add", "-q", folder.to_str().unwrap(), branch]);
}

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

fn gone(folder: &std::path::Path) -> String {
    format!("A pasta {} não existe mais.", folder.display())
}

const CLEAN: &str = "loja-abas, fix/abas";
const CHANGED: &str = "loja-abas, fix/abas, 2 arquivos alterados";

#[test]
fn the_other_folders_are_in_the_panel_and_open_in_a_tab() {
    let (sandbox, _place, folder) = sandbox();
    let there = folder.join("loja-abas");
    add(&sandbox, &there, "fix/abas");
    fs::write(there.join("src/tabs.rs"), "dois\n").unwrap();
    fs::write(there.join("CHANGELOG.md"), "dois\n").unwrap();
    let mut ui = open(&sandbox);
    ui.wait_until("the changes there", |ui| ui.shows(CHANGED));
    assert!(ui.shows("Worktrees, 2"));
    ui.right_click(CHANGED);
    for item in ["Abrir em nova aba", "Abrir a pasta", "Copiar caminho", "Remover worktree"] {
        assert!(ui.shows(item), "{item}");
    }
    ui.shot("worktrees");
    ui.click("Abrir em nova aba");
    ui.wait_until("the tab", |ui| ui.shows("Branch atual: fix/abas"));
    assert!(ui.shows("Fechar loja-abas"));
    ui.wait_until("this one", |ui| ui.shows("loja-abas, atual, aqui"));
    // With the keyboard, back to the first one: its tab is already open.
    let name = sandbox.repository.name();
    ui.click(&format!("{name}, main"));
    ui.press("enter");
    ui.wait_until("the first tab", |ui| ui.shows("Branch atual: main"));
}

#[test]
fn one_made_by_someone_else_shows_up() {
    let (sandbox, _place, folder) = sandbox();
    let mut ui = open(&sandbox);
    assert!(!ui.shows("Worktrees, 1"));
    add(&sandbox, &folder.join("loja-abas"), "fix/abas");
    ui.wait_until("the new one", |ui| ui.shows("Worktrees, 2") && ui.shows(CLEAN));
    fs::remove_dir_all(folder.join("loja-abas")).unwrap();
    sandbox.git(&["worktree", "prune"]);
    ui.wait_until("only this one", |ui| !ui.shows("Worktrees, 2"));
}

#[test]
fn opens_a_branch_in_another_folder() {
    let (sandbox, _place, folder) = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click("fix/abas");
    ui.click("Abrir em outra pasta");
    assert!(ui.shows("Trabalhar em outra pasta ao mesmo tempo"));
    ui.shot("nova-worktree");
    let there = folder.join("loja-abas");
    ui.fill("worktree-folder", there.to_str().unwrap());
    ui.click("Criar worktree");
    ui.wait_until("the tab", |ui| ui.shows("Branch atual: fix/abas"));
    assert!(there.join("src/tabs.rs").exists());
    ui.wait_until("both folders", |ui| ui.shows("Worktrees, 2"));
}

#[test]
fn a_new_branch_may_start_in_another_folder() {
    let (sandbox, _place, folder) = sandbox();
    let mut ui = open(&sandbox);
    ui.click("Ferramentas");
    ui.click("Criar worktree");
    ui.click("Uma branch nova");
    ui.fill("worktree-branch", "feature/busca");
    fs::write(folder.join("ocupada"), "").unwrap();
    ui.fill("worktree-folder", folder.join("ocupada").to_str().unwrap());
    ui.click("Abrir em nova aba");
    ui.click("Criar worktree");
    let taken = format!(
        "A pasta {} já existe e não está vazia. Escolha outra.",
        folder.join("ocupada").display()
    );
    ui.wait_until("why not", |ui| ui.shows(&taken));
    ui.shot("nova-worktree-problema");
    ui.fill("worktree-folder", folder.join("loja-busca").to_str().unwrap());
    ui.press("enter");
    ui.wait_until("the new one", |ui| ui.shows("loja-busca, feature/busca"));
    // It stays here, as the user asked.
    assert!(ui.shows("Branch atual: main") && !ui.shows("Fechar loja-busca"));
    assert!(!ui.shows("Trabalhar em outra pasta ao mesmo tempo"));
    // Not while something is only there.
    let there = folder.join("loja-busca");
    fs::write(there.join("novo.txt"), "novo\n").unwrap();
    ui.press("ctrl-z");
    let first = format!(
        "Desfazer apagaria {}, que tem arquivos ou commits só dela. Confira e remova essa pasta \
         pelo painel primeiro.",
        there.display()
    );
    ui.wait_until("what to do", |ui| ui.shows(&first));
    fs::remove_file(there.join("novo.txt")).unwrap();
    ui.press("ctrl-z");
    ui.wait_until("the way back", |ui| !there.exists() && !ui.shows("Worktrees, 2"));
    assert_eq!(sandbox.git(&["branch", "--list", "feature/busca"]), "");
}

#[test]
fn undoing_a_new_one_closes_its_tab() {
    let (sandbox, _place, folder) = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click("fix/abas");
    ui.click("Abrir em outra pasta");
    let there = folder.join("loja-busca");
    ui.click("Uma branch nova");
    ui.fill("worktree-branch", "feature/busca");
    ui.fill("worktree-folder", there.to_str().unwrap());
    ui.press("enter");
    ui.wait_until("the tab", |ui| ui.shows("Branch atual: feature/busca"));
    ui.press("ctrl-shift-tab");
    ui.wait_until("the first tab", |ui| ui.shows("Branch atual: main"));
    ui.press("ctrl-z");
    ui.wait_until("the way back", |ui| !there.exists() && !ui.shows("Worktrees, 2"));
    ui.wait_until("only this tab", |ui| !ui.shows("Fechar loja-busca"));
    ui.settle();
    assert!(ui.shows("Branch atual: main") && !ui.shows(&gone(&there)));
}

#[test]
fn a_folder_that_left_says_so_in_its_tab() {
    let (sandbox, _place, folder) = sandbox();
    let there = folder.join("loja-abas");
    add(&sandbox, &there, "fix/abas");
    let mut ui = open(&sandbox);
    ui.open_folder(&there);
    ui.wait_until("the tab", |ui| ui.shows("Branch atual: fix/abas"));
    fs::remove_dir_all(&there).unwrap();
    ui.wait_until("why", |ui| ui.shows("Fechar a aba"));
    assert!(ui.shows(&gone(&there)));
    ui.shot("pasta-sumiu");
    ui.click("Fechar a aba");
    ui.wait_until("the other tab", |ui| ui.shows("Branch atual: main"));
}

#[test]
fn warns_before_removing_what_has_changes() {
    let (sandbox, _place, folder) = sandbox();
    let there = folder.join("loja-abas");
    add(&sandbox, &there, "fix/abas");
    fs::write(there.join("src/tabs.rs"), "dois\n").unwrap();
    fs::write(there.join("CHANGELOG.md"), "dois\n").unwrap();
    let mut ui = open(&sandbox);
    ui.wait_until("the changes there", |ui| ui.shows(CHANGED));
    ui.click(CHANGED);
    ui.press("enter");
    ui.wait_until("the tab", |ui| ui.shows("Branch atual: fix/abas"));
    ui.press("ctrl-shift-tab");
    ui.click(CHANGED);
    ui.press("delete");
    ui.wait_until("the question", |ui| ui.shows("Remover loja-abas?"));
    assert!(ui.shows("2 arquivos alterados vão se perder"));
    assert!(ui.shows("Isto não dá para desfazer."));
    ui.shot("remover-worktree");
    // Something else changed there meanwhile: the question starts again with it.
    fs::write(there.join("novo.txt"), "novo\n").unwrap();
    ui.click("Remover e perder as alterações");
    ui.wait_until("the new file", |ui| ui.shows("3 arquivos alterados vão se perder"));
    assert!(there.exists());
    ui.click("Remover e perder as alterações");
    ui.wait_until("the end", |ui| !there.exists() && !ui.shows("Worktrees, 2"));
    assert!(ui.shows("Branch atual: main") && !ui.shows("Fechar loja-abas"));
    assert!(ui.shows("fix/abas"), "the branch stays");
}

#[test]
fn a_clean_one_leaves_with_one_question() {
    let (sandbox, _place, folder) = sandbox();
    let there = folder.join("loja-abas");
    add(&sandbox, &there, "fix/abas");
    let mut ui = open(&sandbox);
    ui.wait_until("the other one", |ui| ui.shows(CLEAN));
    ui.right_click(CLEAN);
    ui.click("Remover worktree");
    ui.wait_until("the question", |ui| ui.shows("Remover loja-abas?"));
    assert!(!ui.shows("Remover e perder as alterações"));
    ui.press("enter");
    ui.wait_until("the end", |ui| !there.exists() && !ui.shows("Worktrees, 2"));
}

#[test]
fn a_folder_that_is_gone_can_be_forgotten() {
    let (sandbox, _place, folder) = sandbox();
    let there = folder.join("loja-abas");
    add(&sandbox, &there, "fix/abas");
    fs::remove_dir_all(&there).unwrap();
    let mut ui = open(&sandbox);
    let gone = "loja-abas, fix/abas, pasta sumiu";
    ui.wait_until("that it is gone", |ui| ui.shows(gone));
    ui.right_click(gone);
    assert!(!ui.shows("Abrir em nova aba"));
    ui.click("Remover worktree");
    ui.wait_until("the question", |ui| ui.shows("Remover loja-abas?"));
    ui.press("enter");
    ui.wait_until("the end", |ui| !ui.shows("Worktrees, 2"));
}
