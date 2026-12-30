//! Making commits again, undoing them and taking the branch back (Atlas-025).

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::Modifiers;

use crate::common::Ui;

/// On `main`, with the commits "Um", "Dois" and "Três". `outra` has two that `main` does not.
fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("um.txt", "um\n", "Um");
    sandbox.git(&["switch", "-qc", "outra"]);
    sandbox.commit("a.txt", "a\n", "Outra A");
    sandbox.commit("b.txt", "b\n", "Outra B");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("dois.txt", "dois\n", "Dois");
    sandbox.commit("tres.txt", "três\n", "Três");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox)
}

fn titles(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "--format=%s"]).trim().replace('\n', ", ")
}

const START: &str = "Três, Dois, Um";

#[test]
fn makes_a_commit_again_and_takes_it_back() {
    let (mut ui, sandbox) = open();
    ui.right_click("Commit: Outra B");
    ui.shot("menu-commit");
    ui.click("Aplicar em main");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("Commit aplicado em main."));
    assert_eq!(titles(&sandbox), format!("Outra B, {START}"));
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| titles(&sandbox) == START);
}

#[test]
fn several_commits_go_together_in_the_right_order() {
    let (mut ui, sandbox) = open();
    ui.click("Commit: Outra A");
    ui.click_with("Commit: Outra B", Modifiers::control());
    ui.right_click("Commit: Outra A");
    ui.shot("menu-varios-commits");
    ui.click("Aplicar 2 em main");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("Commits aplicados em main."));
    assert_eq!(titles(&sandbox), format!("Outra B, Outra A, {START}"));
}

fn chosen(ui: &mut Ui) -> usize {
    let history = ui.history();
    ui.with(|_, cx| history.read(cx).chosen().len())
}

#[test]
fn the_keyboard_and_shift_choose_a_range() {
    let (mut ui, sandbox) = open();
    // Its commits are between the others.
    sandbox.git(&["branch", "-q", "-D", "outra"]);
    ui.wait_until("a branch sair", |ui| !ui.shows("Commit: Outra A"));
    ui.click("Commit: Três");
    ui.press("shift-down");
    assert_eq!(chosen(&mut ui), 2);
    ui.press("shift-f10");
    ui.click("Reverter 2 commits");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("Commits revertidos."));
    assert_eq!(titles(&sandbox), format!("Revert \"Dois\", Revert \"Três\", {START}"));

    ui.click("Commit: Um");
    ui.click_with("Commit: Três", Modifiers::shift());
    assert_eq!(chosen(&mut ui), 3);
    ui.click_with("Commit: Três", Modifiers::control());
    assert_eq!(chosen(&mut ui), 2);
    ui.click("Commit: Um");
    assert_eq!(chosen(&mut ui), 1);
}

#[test]
fn takes_the_branch_back_and_keeps_the_changes() {
    let (mut ui, sandbox) = open();
    ui.right_click("Commit: Um");
    ui.click("Voltar a branch até aqui");
    ui.shot("voltar-branch-menu");
    ui.click("Voltam a ficar preparados");
    ui.wait_until("voltar", |_| titles(&sandbox) == "Um");
    assert_eq!(sandbox.git(&["status", "--porcelain"]), "A  dois.txt\nA  tres.txt\n");
}

#[test]
fn asks_before_the_changes_leave_the_files() {
    let (mut ui, sandbox) = open();
    sandbox.write("um.txt", "alterado\n");
    let ask = |ui: &mut Ui| {
        ui.right_click("Commit: Um");
        ui.click("Voltar a branch até aqui");
        ui.click("Saem da branch e dos arquivos");
        ui.wait_until("a pergunta abrir", |ui| ui.shows("Voltar tudo"));
    };
    ask(&mut ui);
    ui.shot("voltar-branch");
    ui.click("Cancelar");
    assert_eq!((titles(&sandbox), sandbox.read("um.txt")), (START.into(), "alterado\n".into()));
    ask(&mut ui);
    ui.click("Voltar tudo");
    ui.wait_until("voltar", |ui| titles(&sandbox) == "Um" && ui.shows("Desfazer isto"));
    assert_eq!(sandbox.read("um.txt"), "um\n");
    ui.click("Desfazer isto");
    ui.wait_until("desfazer", |_| titles(&sandbox) == START);
    assert_eq!(sandbox.read("um.txt"), "alterado\n");
}

#[test]
fn stops_with_conflicts_and_says_when_nothing_would_change() {
    let (mut ui, sandbox) = open();
    ui.right_click("Commit: Dois");
    ui.click("Aplicar em main");
    let told = "A branch atual já está como ficaria: não há nada para mudar.";
    ui.wait_until("o aviso aparecer", |ui| ui.shows(told));
    sandbox.commit("a.txt", "nosso\n", "Nosso");
    ui.wait_until("o histórico mudar", |ui| ui.shows("Commit: Nosso"));
    ui.right_click("Commit: Outra A");
    ui.click("Aplicar em main");
    ui.wait_until("a faixa aparecer", |ui| ui.shows("Abortar cherry-pick"));
}
