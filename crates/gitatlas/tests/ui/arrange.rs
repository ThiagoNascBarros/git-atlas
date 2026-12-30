//! Arranging the commits of a rebase before it starts (Atlas-037).

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::{Point, point, px};
use tempfile::TempDir;

use crate::common::Ui;

const NEWEST: &str = "Cria a branch já mudando para ela";
const FIX: &str = "corrige erro de digitação";
const LISTS: &str = "Lista as branches locais e do remoto";
const TRY: &str = "teste, apagar depois";
const READS: &str = "Lê as referências do repositório";

/// On `feature`, with five commits about different files. The first two were sent, and `main` has
/// another one when it is `apart`.
fn open(is_apart: bool) -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Guarda o tamanho dos painéis");
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-qc", "feature"]);
    sandbox.commit("b.txt", "um\n", READS);
    sandbox.commit("c.txt", "um\n", TRY);
    sandbox.git(&["push", "-q", "--set-upstream", "origin", "feature"]);
    sandbox.commit("d.txt", "um\n", LISTS);
    sandbox.commit("e.txt", "um\n", FIX);
    sandbox.commit("f.txt", "um\n", NEWEST);
    if is_apart {
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "dois\n", "Outro em main");
        sandbox.git(&["switch", "-q", "feature"]);
    }
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn arrange(ui: &mut Ui, main: &str) {
    ui.right_click(main);
    ui.click("Rebase interativo até aqui");
    ui.wait_until("abrir", |ui| ui.shows("feature sobre main"));
}

fn titles(sandbox: &Sandbox) -> Vec<String> {
    sandbox.git(&["log", "--format=%s"]).lines().map(str::to_owned).collect()
}

fn short(sandbox: &Sandbox, revision: &str) -> String {
    sandbox.git(&["rev-parse", "--short=7", revision]).trim().to_owned()
}

fn row(ui: &mut Ui, label: &str) -> Point<gpui_kit::Pixels> {
    let bounds = ui.bounds(label);
    point(bounds.origin.x + px(120.), bounds.center().y)
}

#[test]
fn the_keyboard_arranges_everything() {
    let (mut ui, sandbox, _server) = open(false);
    let before = titles(&sandbox);
    arrange(&mut ui, "main, igual ao remoto");
    let (fix, lists, reads) =
        (short(&sandbox, "HEAD~1"), short(&sandbox, "HEAD~2"), short(&sandbox, "HEAD~4"));
    assert!(ui.shows(&format!("{LISTS}: {lists}, igual")));
    ui.press("down");
    ui.press("j");
    assert!(ui.shows(&format!("{FIX}: Juntar")));
    assert!(ui.shows(&format!("{LISTS}: {lists} com {fix} dentro")));
    ui.press("down");
    ui.press("down");
    ui.press("delete");
    ui.press("up");
    ui.press("up");
    assert!(ui.shows(&format!("{READS}: {reads}, igual")));
    assert!(ui.shows("Guarda o tamanho dos painéis: main"));
    assert!(ui.shows(
        "1 commit já foi enviado. Depois do rebase, enviar vai pedir para substituir a branch no \
         remoto, e quem baixou a antiga terá de se ajustar."
    ));
    ui.shot("interativo");
    ui.press("alt-up");
    ui.press("alt-down");
    ui.click("Rebasear 5 commits");
    ui.wait_until("rebasear", |ui| ui.shows("2 commits refeitos sobre main."));
    assert_eq!(titles(&sandbox), [NEWEST, LISTS, READS, "Guarda o tamanho dos painéis"]);
    assert_eq!(short(&sandbox, "HEAD~2"), reads);
    let files = sandbox.git(&["show", "--format=", "--name-only", "HEAD~1"]);
    assert_eq!(files.trim(), "d.txt\ne.txt");
    ui.click("Desfazer isto");
    ui.wait_until("desfazer", |_| titles(&sandbox) == before);
}

#[test]
fn commits_are_dragged_and_reworded() {
    let (mut ui, sandbox, _server) = open(true);
    let before = titles(&sandbox);
    sandbox.write("b.txt", "meu\n");
    ui.wait_until("ver a mudança", |ui| ui.shows("Alterações locais"));
    arrange(&mut ui, "main, 1 para enviar");
    let from = row(&mut ui, &format!("{FIX}: Manter"));
    let to = row(&mut ui, &format!("{NEWEST}: Manter"));
    ui.drag(from, to);
    let (first, second) =
        (row(&mut ui, &format!("{FIX}: Manter")), row(&mut ui, &format!("{NEWEST}: Manter")));
    assert!(first.y < second.y);
    ui.click(&format!("Reescrever {LISTS}"));
    ui.press("ctrl-a");
    ui.type_text("Mostra jr na lista");
    assert!(ui.shows(&format!("{LISTS}: Reescrever")));
    let hash = short(&sandbox, "HEAD~2");
    assert!(ui.shows(&format!("Mostra jr na lista: {hash}, mensagem nova")));
    ui.press("enter");
    ui.type_text("Com a descrição.");
    ui.shot("interativo-reescrever");
    ui.press("escape");
    // The keyboard is on the list again.
    ui.press("m");
    assert!(ui.shows(&format!("{LISTS}: Manter")));
    ui.press("r");
    ui.click("Rebasear 5 commits");
    ui.wait_until("rebasear", |ui| ui.shows("5 commits refeitos sobre main."));
    let expected = [FIX, NEWEST, "Mostra jr na lista", TRY, READS, "Outro em main"];
    assert_eq!(titles(&sandbox)[..6], expected);
    let message = sandbox.git(&["log", "-1", "--format=%B", "HEAD~2"]);
    assert_eq!(message.trim(), "Mostra jr na lista\n\nCom a descrição.");
    assert_eq!(sandbox.read("b.txt"), "meu\n");
    // The title had the keyboard, and it is gone.
    ui.press("ctrl-z");
    ui.wait_until("desfazer", |_| titles(&sandbox) == before);
}

#[test]
fn starts_at_a_commit_and_leaves_without_a_trace() {
    let (mut ui, sandbox, _server) = open(false);
    let before = sandbox.git(&["rev-parse", "HEAD"]);
    ui.click(&format!("Commit: {FIX}"));
    ui.press("ctrl-shift-r");
    let base = short(&sandbox, "HEAD~2");
    ui.wait_until("abrir", |ui| ui.shows(&format!("feature sobre commit {base}")));
    assert!(ui.shows(&format!("{FIX}: Manter")) && !ui.shows(&format!("{LISTS}: Manter")));
    // The oldest one has nowhere to go inside of.
    ui.press("down");
    ui.press("j");
    assert!(ui.shows(&format!("{FIX}: Manter")));
    // With nothing to do, the button does nothing.
    ui.click("Rebasear 2 commits");
    ui.press("escape");
    ui.wait_until("sair", |ui| !ui.shows(&format!("{FIX}: Manter")));
    assert_eq!(sandbox.git(&["rev-parse", "HEAD"]), before);
    assert!(!ui.shows("Desfazer isto"));
}

#[test]
fn the_question_leads_to_it() {
    let (mut ui, _sandbox, _server) = open(true);
    ui.right_click("main, 1 para enviar");
    ui.click("Rebasear feature aqui");
    ui.wait_until("abrir", |ui| ui.shows("Rebase interativo"));
    ui.shot("rebasear");
    ui.click("Rebase interativo");
    ui.wait_until("abrir a tela", |ui| ui.shows("feature sobre main"));
    assert!(ui.shows(&format!("{NEWEST}: Manter")));
}
