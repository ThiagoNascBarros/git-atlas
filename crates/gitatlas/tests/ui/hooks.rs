//! What the hooks of a commit say, and what to do when they say no (Atlas-046).

use gitatlas_core::vcs::git::testing::{Sandbox, script};

use crate::common::Ui;

/// Asks for a commit, with this as the `pre-commit`.
fn commit(hook: &str) -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    script(&sandbox.path().join(".git/hooks/pre-commit"), hook);
    sandbox.write("a.txt", "dois\n");
    sandbox.git(&["add", "a.txt"]);
    sandbox.write("fica.txt", "um\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    ui.fill("commit-title", "Com hook");
    ui.click("Confirmar 1 arquivo");
    (ui, sandbox)
}

fn subject(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%s"]).trim().to_owned()
}

const REFUSED: &str = "O hook pre-commit impediu o commit";
const CHECKS: &str = "echo 'Diff in src/session/tabs.rs:42:'; echo '-  if layout!=self.layout {'; \
                      echo '+  if layout != self.layout {'; echo; \
                      echo 'error: could not compile `gitatlas`' >&2; exit 1";

#[test]
fn shows_everything_the_hook_said_and_goes_without_it_only_when_asked() {
    let (mut ui, sandbox) = commit(CHECKS);
    ui.wait_until("o motivo aparecer", |ui| ui.shows(REFUSED));
    assert!(ui.shows(
        "Diff in src/session/tabs.rs:42:\n-  if layout!=self.layout {\n\
         +  if layout != self.layout {\n\nerror: could not compile `gitatlas`"
    ));
    ui.shot("hook-impediu");
    ui.click("Fechar");
    assert_eq!(subject(&sandbox), "Início");
    // The message is still there, and the hook runs again.
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o motivo voltar", |ui| ui.shows(REFUSED));
    ui.click("Confirmar sem hooks");
    ui.wait_until("o commit sair", |_| subject(&sandbox) == "Com hook");
    ui.wait_until("os campos esvaziarem", |ui| ui.shows("Nenhum arquivo preparado"));
}

#[test]
fn once_it_is_fixed_it_tries_again() {
    let (mut ui, sandbox) = commit("test -f arrumado");
    ui.wait_until("o motivo aparecer", |ui| ui.shows(REFUSED));
    // Nothing to show is also something to say.
    assert!(ui.shows("O hook não disse nada."));
    sandbox.write("arrumado", "");
    ui.click("Tentar de novo");
    ui.wait_until("o commit sair", |_| subject(&sandbox) == "Com hook");
}

#[test]
fn shows_what_it_says_while_it_runs_and_can_stop_it() {
    let checks = "echo '$ cargo clippy'; echo '    Checking gitatlas-core v0.7.0'; sleep 60";
    let (mut ui, sandbox) = commit(checks);
    ui.wait_until("a saída aparecer", |ui| {
        ui.shows("$ cargo clippy\n    Checking gitatlas-core v0.7.0")
    });
    assert!(ui.shows("Rodando pre-commit"));
    ui.shot("hook-rodando");
    ui.click("Parar o hook");
    ui.wait_until("o hook parar", |ui| !ui.shows("Rodando pre-commit"));
    assert!(!ui.shows(REFUSED));
    assert_eq!(subject(&sandbox), "Início");
    // Everything is ready for another try.
    ui.wait_until("o botão voltar", |ui| ui.shows("Confirmar 1 arquivo"));
}
