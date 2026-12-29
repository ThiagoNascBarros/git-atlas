//! The other programs of the user (Atlas-038).

use std::fs;

use gitatlas_core::{
    tools::{ToolChoice, ToolSetting, ToolSettings},
    vcs::git::testing::Sandbox,
};

use crate::common::Ui;

/// `a.txt` with a conflict, and Git with a tool that joins both sides.
fn stopped() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.git(&["checkout", "-qb", "outra"]);
    sandbox.commit("a.txt", "entrada\n", "Entrada");
    sandbox.git(&["checkout", "-q", "main"]);
    sandbox.commit("a.txt", "atual\n", "Atual");
    sandbox.git_stops(&["merge", "outra"]);
    sandbox.git(&["config", "merge.tool", "meld"]);
    sandbox.git(&["config", "mergetool.meld.cmd", r#"cat "$LOCAL" "$REMOTE" > "$MERGED""#]);
    sandbox
}

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

fn settings(ui: &mut Ui) -> ToolSettings {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| workspace.read(cx).settings().tools.clone())
}

#[test]
fn a_conflict_is_solved_in_the_tool_of_git() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    ui.right_click("Conflito a.txt");
    assert!(ui.shows("Ficar com Atual"));
    ui.shot("ferramentas-menu-conflito");
    ui.click("Abrir no Meld");
    ui.wait_until("o Meld fechar", |ui| {
        ui.shows("a.txt voltou do Meld. Confira e marque como resolvido.")
    });
    assert_eq!(sandbox.read("a.txt"), "atual\nentrada\n");
    // The person tells when it is solved.
    assert!(!sandbox.git(&["ls-files", "--unmerged"]).is_empty());
    ui.click("Resolver conflitos");
    ui.wait_until("abrir o editor", |ui| ui.shows("Marcar como resolvido"));
    ui.click("Marcar como resolvido");
    ui.wait_until("resolver", |_| sandbox.git(&["ls-files", "--unmerged"]).is_empty());
    assert_eq!(sandbox.git(&["show", ":a.txt"]), "atual\nentrada\n");
}

#[test]
fn the_editor_of_conflicts_offers_all_of_them() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    ui.click("Resolver conflitos");
    ui.wait_until("abrir o editor", |ui| ui.shows("Abrir em…"));
    ui.click("Abrir em…");
    ui.shot("ferramentas-abrir-em");
    ui.click("Meld");
    ui.wait_until("mudar o arquivo", |_| sandbox.read("a.txt") == "atual\nentrada\n");
    ui.wait_until("ler de novo", |ui| {
        let repository = ui.repository().unwrap();
        ui.with(|_, cx| {
            let conflicts = repository.read(cx).conflicts().read(cx);
            let result = conflicts.result().map(|it| it.read(cx).value().to_string());
            result.as_deref() == Some("atual\nentrada\n")
        })
    });
    ui.click("Abrir em…");
    ui.click("Escolher a ferramenta");
    assert!(ui.shows("Resolver conflitos: A do Git"));
}

#[test]
fn a_changed_file_is_compared_and_one_of_a_commit_too() {
    let (ui, sandbox) = Ui::with_repository();
    let out = sandbox.path().join(".git/out");
    sandbox.git(&["config", "diff.tool", "kdiff3"]);
    let command = format!(r#"cat "$LOCAL" "$REMOTE" > {}"#, out.display());
    sandbox.git(&["config", "difftool.kdiff3.cmd", &command]);
    sandbox.write("a.txt", "dois\n");
    let mut ui = ui.reopen();
    ui.wait_until("ver a mudança", |ui| ui.shows("Modificado a.txt"));
    ui.right_click("Modificado a.txt");
    ui.shot("ferramentas-menu-alterado");
    ui.click("Comparar no KDiff3");
    ui.wait_until("comparar", |_| fs::read_to_string(&out).is_ok_and(|it| it == "um\ndois\n"));
    assert!(!ui.shows("a.txt voltou do KDiff3. Confira e marque como resolvido."));

    sandbox.commit("a.txt", "três\n", "Três");
    sandbox.write("a.txt", "quatro\n");
    ui.wait_until("ver o commit", |ui| ui.shows("Commit: Três"));
    ui.click("Commit: Três");
    ui.wait_until("ver os arquivos dele", |ui| ui.shows("Modificado a.txt"));
    ui.right_click("Modificado a.txt");
    // What is done to local changes is not for a commit.
    assert!(!ui.shows("Editar o .gitignore"));
    ui.click("Comparar no KDiff3");
    ui.wait_until("comparar", |_| fs::read_to_string(&out).is_ok_and(|it| it == "um\ntrês\n"));
}

#[test]
fn a_file_of_a_comparison_opens_in_the_tool_with_its_two_sides() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    let out = sandbox.path().join(".git/out");
    sandbox.git(&["config", "diff.tool", "kdiff3"]);
    let command = format!(r#"cat "$LOCAL" "$REMOTE" > {}"#, out.display());
    sandbox.git(&["config", "difftool.kdiff3.cmd", &command]);
    sandbox.git(&["branch", "tema"]);
    sandbox.commit("a.txt", "dois\n", "Dois");
    sandbox.commit("a.txt", "três\n", "Três");
    let mut ui = open(&sandbox);
    ui.right_click("tema");
    ui.click("Comparar com main");
    ui.wait_until("a comparação", |ui| ui.shows("Modificado a.txt"));
    ui.right_click("Modificado a.txt");
    // What is done to local changes is not for the history.
    assert!(!ui.shows("Editar o .gitignore") && !ui.shows("Parar de rastrear a.txt"));
    ui.click("Comparar no KDiff3");
    ui.wait_until("comparar", |_| fs::read_to_string(&out).is_ok_and(|it| it == "três\num\n"));
}

#[test]
fn the_choice_and_the_command_are_kept() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    ui.press("ctrl-,");
    ui.click("Ferramentas externas");
    ui.wait_until("achar as ferramentas", |ui| ui.shows("merge.tool está como meld"));
    ui.shot("configurações-ferramentas");
    ui.click("Resolver conflitos: Outra");
    ui.fill("merge-command", r#"cp "$REMOTE" "$MERGED""#);
    ui.settle();
    ui.shot("configurações-ferramentas-comando");
    let chosen =
        ToolSetting { choice: ToolChoice::Custom, command: r#"cp "$REMOTE" "$MERGED""#.into() };
    assert_eq!(settings(&mut ui).merge, chosen);
    assert_eq!(settings(&mut ui).compare.choice, ToolChoice::Git);
    ui.click("Voltar");
    ui.right_click("Conflito a.txt");
    ui.click("Abrir no cp");
    ui.wait_until("copiar", |_| sandbox.read("a.txt") == "entrada\n");
    let mut ui = ui.reopen();
    assert_eq!(settings(&mut ui).merge, chosen);
}

#[test]
fn a_tool_that_does_not_open_says_why() {
    let sandbox = stopped();
    sandbox.git(&["config", "mergetool.meld.cmd", "echo sem tela >&2; false"]);
    let mut ui = open(&sandbox);
    ui.right_click("Conflito a.txt");
    ui.click("Abrir no Meld");
    ui.wait_until("falhar", |ui| ui.shows("Não foi possível abrir no Meld. sem tela"));
    assert!(sandbox.read("a.txt").contains("<<<<<<<"));
}
