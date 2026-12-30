//! Going on with what stopped, or throwing it away (Atlas-035).

use std::{fs, os::unix::fs::PermissionsExt as _};

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// `main` and `fix/abas` changed the same line. `fix/abas` did it in two commits, and has a third
/// that touches another file.
fn apart() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "base\n", "Início");
    sandbox.git(&["switch", "-q", "-c", "fix/abas"]);
    sandbox.commit("a.txt", "deles\n", "Avisa quando a pasta sumiu");
    sandbox.commit("a.txt", "deles 2\n", "Mantém a aba aberta");
    sandbox.commit("b.txt", "novo\n", "Explica o aviso");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "nosso\n", "Guarda as recentes");
    sandbox
}

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

fn title(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%s"]).trim().to_owned()
}

/// Takes the incoming side of the only file.
fn solve(ui: &mut Ui) {
    ui.right_click("Conflito a.txt");
    ui.click("Ficar com Entrada");
}

#[test]
fn a_merge_from_the_terminal_is_finished_here() {
    let sandbox = apart();
    let mut ui = open(&sandbox);
    sandbox.git_stops(&["merge", "fix/abas"]);
    ui.wait_until("ver o merge", |ui| {
        ui.shows("Merge parado: fix/abas em main · 1 arquivo em conflito")
    });
    ui.click("Ver alterações");
    assert!(ui.shows("Resolva os conflitos antes de confirmar."));
    ui.shot("parado-merge");
    solve(&mut ui);
    ui.wait_until("resolver", |ui| ui.shows("Conflitos resolvidos: Merge de fix/abas em main"));
    ui.shot("parado-merge-resolvido");
    ui.click("Concluir merge de fix/abas");
    ui.wait_until("concluir", |ui| ui.shows("O merge foi concluído."));
    assert_eq!(title(&sandbox), "Merge branch 'fix/abas'");
    ui.wait_until("a faixa sair", |ui| !ui.shows("Abortar merge"));
}

#[test]
fn what_kept_the_merge_from_ending_is_told_until_it_ends() {
    let sandbox = apart();
    sandbox.git_stops(&["merge", "fix/abas"]);
    sandbox.write("a.txt", "os dois\n");
    sandbox.git(&["add", "a.txt"]);
    sandbox.write(".git/hooks/commit-msg", "#!/bin/sh\necho faltou o teste >&2\nexit 1\n");
    let hook = sandbox.path().join(".git/hooks/commit-msg");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let mut ui = open(&sandbox);
    let told = "O hook commit-msg terminou com o código 1.\nfaltou o teste";
    ui.click("Concluir merge de fix/abas");
    ui.wait_until("o aviso aparecer", |ui| ui.shows(told));
    fs::remove_file(hook).unwrap();
    ui.click("Concluir merge de fix/abas");
    ui.wait_until("concluir", |ui| ui.shows("O merge foi concluído."));
    ui.wait_until("o aviso sair", |ui| !ui.shows(told));
}

#[test]
fn a_rebase_goes_step_by_step() {
    let sandbox = apart();
    sandbox.git(&["switch", "-q", "fix/abas"]);
    sandbox.git_stops(&["rebase", "-q", "main"]);
    let mut ui = open(&sandbox);
    let first = "Rebase parado no passo 1 de 3: Avisa quando a pasta sumiu · 1 arquivo em conflito";
    assert!(ui.shows(first));
    assert!(ui.shows("Branch atual: fix/abas"));
    sandbox.write("a.txt", "os dois\n");
    sandbox.git(&["add", "a.txt"]);
    ui.wait_until("resolver", |ui| ui.shows("Conflitos resolvidos: Rebase no passo 1 de 3"));
    ui.shot("parado-rebase");
    // The message of the step is in the box, and can be another one.
    ui.fill("commit-title", "Avisa da pasta");
    ui.click("Continuar rebase");
    let second = "Rebase parado no passo 2 de 3: Mantém a aba aberta · 1 arquivo em conflito";
    ui.wait_until("parar no segundo", |ui| ui.shows(second));
    ui.click("Pular commit");
    ui.wait_until("concluir", |ui| ui.shows("O rebase foi concluído."));
    let titles = sandbox.git(&["log", "--format=%s"]);
    let expected = ["Explica o aviso", "Avisa da pasta", "Guarda as recentes", "Início"];
    assert_eq!(titles.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn a_solved_step_opens_the_next_one_in_the_editor() {
    let sandbox = apart();
    sandbox.git_stops(&["cherry-pick", "main..fix/abas"]);
    let mut ui = open(&sandbox);
    ui.click("Resolver conflitos");
    ui.click("Aceitar tudo de Entrada");
    ui.click("Marcar como resolvido");
    ui.wait_until("resolver", |ui| ui.shows("Continuar de Avisa quando a pasta sumiu"));
    ui.shot("parado-editor");
    ui.click("Continuar de Avisa quando a pasta sumiu");
    // The second one comes in without a conflict.
    ui.wait_until("concluir", |ui| ui.shows("O cherry-pick foi concluído."));
    assert!(ui.shows("Histórico"));
    assert!(!ui.shows("Voltar ao histórico"));
    assert_eq!(title(&sandbox), "Explica o aviso");
}

#[test]
fn aborting_asks_first() {
    let sandbox = apart();
    sandbox.write("meu.txt", "meu\n");
    sandbox.git_stops(&["revert", "--no-edit", "main~1"]);
    let mut ui = open(&sandbox);
    assert!(ui.shows("Revert parado: Início · 1 arquivo em conflito"));
    ui.click("Abortar revert");
    ui.shot("parado-abortar");
    ui.click("Continuar no revert");
    assert!(ui.shows("Revert parado: Início · 1 arquivo em conflito"));
    ui.click("Abortar revert");
    ui.click("Confirmar abortar");
    ui.wait_until("abortar", |ui| ui.shows("O revert foi abortado."));
    ui.wait_until("a faixa sair", |ui| !ui.shows("Abortar revert"));
    assert_eq!(sandbox.read("a.txt"), "nosso\n");
    assert_eq!(sandbox.read("meu.txt"), "meu\n");
}

#[test]
fn a_rebase_that_was_asked_to_stop_only_waits() {
    let sandbox = apart();
    let editor = "sequence.editor=sed -i -e 1s/^pick/edit/";
    sandbox.git(&["switch", "-q", "fix/abas"]);
    sandbox.git(&["-c", editor, "rebase", "-q", "-i", "HEAD~2"]);
    let mut ui = open(&sandbox);
    assert!(ui.shows("Rebase parado para editar: Passo 1 de 2 · Mantém a aba aberta"));
    assert!(!ui.shows("Pular commit"));
    ui.shot("parado-editar");
    ui.click("Continuar de Mantém a aba aberta");
    ui.wait_until("concluir", |ui| ui.shows("O rebase foi concluído."));
}

#[test]
fn what_stops_without_a_conflict_says_why() {
    let sandbox = apart();
    sandbox.git(&["switch", "-q", "fix/abas"]);
    sandbox.git_stops(&["rebase", "-q", "main"]);
    let mut ui = open(&sandbox);
    ui.click("Pular commit");
    let second = "Rebase parado no passo 2 de 3: Mantém a aba aberta · 1 arquivo em conflito";
    ui.wait_until("parar no segundo", |ui| ui.shows(second));
    sandbox.write("b.txt", "do usuário\n");
    ui.click("Pular commit");
    ui.wait_until("parar", |ui| ui.shows("Rebase parado: Passo 3 de 3"));
    ui.shot("parado-motivo");
    assert_eq!(sandbox.read("b.txt"), "do usuário\n");
}
