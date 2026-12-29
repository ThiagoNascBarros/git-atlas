//! Starting a message from a template (Atlas-021).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// With `a.txt` staged and this in the `commit.template`.
fn open(template: Option<&str>) -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    if let Some(template) = template {
        sandbox.commit("modelo.txt", template, "Modelo");
        sandbox.git(&["config", "commit.template", "modelo.txt"]);
    }
    stage(&sandbox, "dois\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

fn stage(sandbox: &Sandbox, text: &str) {
    sandbox.write("a.txt", text);
    sandbox.git(&["add", "a.txt"]);
}

fn message(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%B"]).trim().to_owned()
}

fn written(ui: &mut Ui) -> (String, String) {
    let commit_box = ui.repository().unwrap();
    let message = ui.with(|_, cx| commit_box.read(cx).commit_box().read(cx).message(cx));
    (message.title, message.body)
}

fn tool(ui: &mut Ui, name: &str) {
    ui.click("Ferramentas do commit");
    ui.click(name);
}

/// Picks a template of the menu inside the menu.
fn use_template(ui: &mut Ui, name: &str) {
    tool(ui, "Usar um modelo de mensagem");
    ui.click(name);
}

fn commit(ui: &mut Ui, sandbox: &Sandbox, expected: &str) {
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o commit sair", |_| message(sandbox) == expected);
}

#[test]
fn starts_with_the_template_of_git() {
    let (mut ui, sandbox) = open(Some("ATLAS-: \n\n# Ajuda\nPor quê:\n"));
    ui.wait_until("o modelo aparecer", |ui| ui.shows("7 de 72 letras no título"));
    // As Git does, a template that nobody touched is not a message.
    assert!(ui.shows("Complete o modelo da mensagem."));
    ui.click("Confirmar 1 arquivo");
    ui.shot("modelo-do-git");
    assert_eq!(message(&sandbox), "Modelo");
    // The last message takes its place, and gives it back.
    tool(&mut ui, "Corrigir o último commit");
    ui.wait_until("a mensagem vir", |ui| ui.shows("6 de 72 letras no título"));
    ui.click("Voltar a um novo commit");
    ui.wait_until("o modelo voltar", |ui| ui.shows("7 de 72 letras no título"));
    ui.fill("commit-title", "ATLAS-21: modelos");
    commit(&mut ui, &sandbox, "ATLAS-21: modelos\n\nPor quê:");
    ui.wait_until("o modelo voltar depois do commit", |ui| written(ui).0 == "ATLAS-:");
}

#[test]
fn the_type_goes_in_front_of_the_title() {
    let (mut ui, sandbox) = open(None);
    ui.click("Tipo do commit");
    ui.shot("tipo-do-commit");
    ui.click("fix: Correção");
    ui.type_text("abas somem");
    assert_eq!(written(&mut ui).0, "fix: abas somem");
    // The type counts, because it is in the title of the commit.
    assert!(ui.shows("15 de 72 letras no título"));
    ui.click("Tipo do commit: fix");
    ui.click("Sem tipo");
    assert_eq!(written(&mut ui).0, "abas somem");
    // It also knows the one that someone types.
    ui.fill("commit-title", "docs(guia): abas somem");
    ui.click("Tipo do commit: docs(guia)");
    ui.click("feat: Novidade");
    ui.shot("tipo-escolhido");
    assert_eq!(written(&mut ui).0, "feat(guia): abas somem");
    ui.click("Tipo do commit: feat(guia)");
    ui.click("Quebra o que já existe (!)");
    assert!(ui.shows("Tipo do commit: feat(guia)!"));
    commit(&mut ui, &sandbox, "feat(guia)!: abas somem");
}

#[test]
fn a_repository_keeps_its_own_templates() {
    let (mut ui, sandbox) = open(None);
    ui.fill("commit-title", "chore: versão");
    ui.press("enter");
    ui.type_text("Notas:");
    tool(&mut ui, "Guardar e organizar modelos");
    ui.click("Guardar modelo");
    ui.fill("template-name", "Versão");
    ui.press("enter");
    ui.wait_until("o modelo entrar na lista", |ui| ui.shows("Modelo Versão"));
    ui.shot("modelos");
    ui.press("escape");
    commit(&mut ui, &sandbox, "chore: versão\n\nNotas:");
    stage(&sandbox, "três\n");
    let mut ui = ui.reopen();
    ui.wait_until("o repositório abrir", |ui| ui.repository().is_some());
    ui.click("Alterações locais");
    tool(&mut ui, "Usar um modelo de mensagem");
    ui.shot("modelos-menu");
    ui.click("Versão");
    assert_eq!(written(&mut ui), ("chore: versão".into(), "Notas:".into()));
    // What is written stays, and only gets what it does not have.
    ui.fill("commit-title", "Meu título");
    use_template(&mut ui, "Versão");
    assert_eq!(written(&mut ui), ("chore: Meu título".into(), "Notas:".into()));
}

#[test]
fn a_deleted_template_can_come_back() {
    let (mut ui, _sandbox) = open(None);
    ui.fill("commit-title", "chore: versão");
    tool(&mut ui, "Guardar e organizar modelos");
    ui.fill("template-name", "Versão");
    ui.click("Guardar modelo");
    ui.click("Apagar o modelo Versão");
    assert!(!ui.shows("Modelo Versão"));
    ui.click("Trazer de volta o modelo Versão");
    assert!(ui.shows("Modelo Versão"));
}
