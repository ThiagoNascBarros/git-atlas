//! The seal of a signed commit, and what happens when Git cannot sign (Atlas-045).

use std::fs;

use gitatlas_core::vcs::git::testing::{Sandbox, SshKey};

use crate::common::Ui;

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

/// One commit without signature, one signed and one that someone changed after it was signed.
fn commits(key: &SshKey) -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Sem assinatura");
    key.sign_with(&sandbox);
    let hash = sandbox.commit_hash("a.txt", "dois\n", "Guarda o tamanho dos painéis");
    let text = sandbox.git(&["cat-file", "commit", &hash]);
    let fake = sandbox.path().join(".git/fake");
    fs::write(&fake, text.replace("Guarda", "Troca")).unwrap();
    let fake = sandbox.git(&["hash-object", "-t", "commit", "-w", fake.to_str().unwrap()]);
    sandbox.git(&["branch", "trocada", fake.trim()]);
    sandbox
}

#[test]
fn the_seal_tells_what_is_known_of_the_signature() {
    let key = SshKey::new();
    let sandbox = commits(&key);
    let mut ui = open(&sandbox);
    ui.click("Commit: Guarda o tamanho dos painéis");
    ui.wait_until("a chave ser conferida", |ui| ui.shows("Assinatura: Chave não confirmada"));
    ui.shot("selo-não-confirmada");
    ui.click("Commit: Troca o tamanho dos painéis");
    ui.wait_until("a troca aparecer", |ui| ui.shows("Assinatura: Assinatura inválida"));
    ui.shot("selo-inválida");
    // Nothing shows for the ones that nobody signed, not even the seal of the last one.
    ui.click("Commit: Sem assinatura");
    assert!(!ui.shows("Assinatura: Assinatura inválida"));
    key.trust(&sandbox, "ana@example.com");
    ui.click("Commit: Guarda o tamanho dos painéis");
    ui.wait_until("a chave ser aceita", |ui| ui.shows("Assinatura: Verificado"));
    ui.shot("selo-verificado");
}

/// With something to commit, and a key that is not there.
fn without_key() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    SshKey::new().sign_with(&sandbox);
    sandbox.write("a.txt", "dois\n");
    sandbox.git(&["add", "a.txt"]);
    sandbox.write("fica.txt", "um\n");
    let mut ui = open(&sandbox);
    ui.click("Alterações locais");
    ui.fill("commit-title", "Assinado");
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o motivo aparecer", |ui| ui.shows("O commit não foi feito"));
    (ui, sandbox)
}

fn subject(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%s"]).trim().to_owned()
}

#[test]
fn without_the_key_it_explains_and_can_go_unsigned() {
    let (mut ui, sandbox) = without_key();
    ui.shot("assinatura-falhou");
    ui.click("Fechar");
    assert!(!ui.shows("O commit não foi feito"));
    // The message is still there.
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o motivo voltar", |ui| ui.shows("O commit não foi feito"));
    ui.click("Confirmar sem assinar");
    ui.wait_until("o commit sair", |_| subject(&sandbox) == "Assinado");
    ui.wait_until("os campos esvaziarem", |ui| ui.shows("Nenhum arquivo preparado"));
    assert!(!sandbox.git(&["cat-file", "commit", "HEAD"]).contains("gpgsig"));
}

#[test]
fn with_the_key_back_it_tries_again() {
    let (mut ui, sandbox) = without_key();
    let key = SshKey::new();
    key.sign_with(&sandbox);
    ui.click("Tentar de novo");
    ui.wait_until("o commit sair", |_| subject(&sandbox) == "Assinado");
    assert!(!ui.shows("O commit não foi feito"));
    assert!(sandbox.git(&["cat-file", "commit", "HEAD"]).contains("gpgsig"));
}
