//! Where each reference has been (Atlas-047).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// `main` went back one commit, and `x` was born after that.
fn sandbox() -> (Sandbox, String) {
    let sandbox = Sandbox::new();
    sandbox.commit("src/abas.rs", "um\n", "Abre repositórios em abas");
    sandbox.commit("src/abas.rs", "dois\n", "Guarda o tamanho dos painéis");
    let lost = sandbox.commit_hash("src/abas.rs", "três\n", "Mostra o caminho completo na aba");
    sandbox.git(&["reset", "-q", "--hard", "HEAD~1"]);
    sandbox.git(&["switch", "-qc", "feature/x"]);
    sandbox.commit("src/abas.rs", "quatro\n", "Cria a branch já mudando para ela");
    (sandbox, lost)
}

const LOST: &str = "Commit, Mostra o caminho completo na aba, fora das branches";

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Ferramentas");
    ui.shot("ferramentas");
    ui.click("Reflog");
    ui
}

#[test]
fn a_lost_commit_comes_back_as_a_branch() {
    let (sandbox, lost) = sandbox();
    let mut ui = open(&sandbox);
    ui.wait_until("the reflog", |ui| ui.shows(LOST));
    assert!(ui.shows("Mudou de branch, de main para feature/x"));
    assert!(ui.shows("Voltou a branch, reset até HEAD~1"));
    assert!(!ui.shows("Commit: Cria a branch já mudando para ela"));
    // The ones that a branch has carry no sign.
    assert!(ui.shows("Commit, Guarda o tamanho dos painéis"));
    ui.click(LOST);
    ui.wait_until("the commit", |ui| ui.shows("Mostra o caminho completo na aba"));
    assert!(ui.shows("Nenhuma branch tem este commit. O Git o apaga depois de algumas semanas."));
    ui.shot("reflog");
    ui.click("Criar branch daqui");
    ui.fill("branch-name", "volta");
    ui.click("Criar branch");
    ui.wait_until("no lost commit", |ui| {
        ui.shows("Commit, Mostra o caminho completo na aba") && !ui.shows(LOST)
    });
    assert_eq!(sandbox.git(&["rev-parse", "volta"]).trim(), lost);
    assert!(!ui.shows("Nenhuma branch tem este commit. O Git o apaga depois de algumas semanas."));
    ui.click("Voltar ao grafo (Esc)");
    assert!(ui.shows("Commit: Mostra o caminho completo na aba"));
}

#[test]
fn each_reference_has_its_own_list() {
    let (sandbox, _) = sandbox();
    let mut ui = open(&sandbox);
    ui.wait_until("the reflog", |ui| ui.shows(LOST));
    ui.click("Referência");
    ui.shot("reflog-referencias");
    ui.click("feature/x");
    ui.wait_until("the one of the branch", |ui| ui.shows("Criou a branch, a partir de HEAD"));
    assert!(!ui.shows(LOST));
    // Without the branch, there is only what is checked out to show.
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.git(&["branch", "-qD", "feature/x"]);
    ui.wait_until("the one of what is checked out", |ui| {
        ui.shows("Mudou de branch, de feature/x para main")
    });
}

#[test]
fn the_keyboard_does_it_all() {
    let (sandbox, lost) = sandbox();
    let mut ui = open(&sandbox);
    ui.wait_until("the reflog", |ui| ui.shows(LOST));
    // What the menu closed over does not have the keyboard: the list does.
    ui.press("down down down down");
    ui.wait_until("the commit", |ui| ui.shows("Criar branch daqui"));
    ui.press("ctrl-b");
    ui.type_text("volta");
    ui.press("enter");
    ui.wait_until("the branch", |ui| !ui.shows(LOST));
    assert_eq!(sandbox.git(&["rev-parse", "volta"]).trim(), lost);
    ui.press("escape");
    assert!(ui.shows("Commit: Mostra o caminho completo na aba"));
}

#[test]
fn a_right_click_offers_what_a_commit_does() {
    let (sandbox, lost) = sandbox();
    let mut ui = open(&sandbox);
    ui.wait_until("the reflog", |ui| ui.shows(LOST));
    ui.right_click(LOST);
    ui.shot("reflog-menu");
    ui.click("Mudar para este commit");
    let switched = format!("Mudou de branch, de feature/x para {}", &lost[..7]);
    ui.wait_until("the switch", |ui| ui.shows(&switched));
    assert_eq!(sandbox.git(&["rev-parse", "HEAD"]).trim(), lost);
    // From the file of a commit, its history takes the place of the list.
    ui.click("Commit, Guarda o tamanho dos painéis");
    ui.wait_until("the file", |ui| ui.shows("Modificado abas.rs"));
    ui.right_click("Modificado abas.rs");
    ui.click("Histórico do arquivo");
    assert!(ui.shows("Arquivo abas.rs") && !ui.shows("Referência"));
    ui.click("Voltar ao grafo (Esc)");
    assert!(ui.shows("Commit: Guarda o tamanho dos painéis") && !ui.shows("Referência"));
}

#[test]
fn a_new_repository_has_been_nowhere() {
    let sandbox = Sandbox::new();
    let mut ui = open(&sandbox);
    ui.wait_until("the notice", |ui| ui.shows("Não há registro desta referência."));
}

#[test]
fn the_keyboard_goes_back_to_the_graph() {
    let (sandbox, _) = sandbox();
    let mut ui = open(&sandbox);
    ui.wait_until("the reflog", |ui| ui.shows(LOST));
    ui.press("down enter");
    ui.press("escape");
    assert!(!ui.shows("Referência"));
    ui.press("down");
    let before = "Guarda o tamanho dos painéis";
    ui.wait_until("the commit before", |ui| ui.shows(before));
    ui.press("ctrl-k");
    ui.type_text("Guarda");
    ui.wait_until("the search", |ui| ui.shows("1 de 1"));
}
