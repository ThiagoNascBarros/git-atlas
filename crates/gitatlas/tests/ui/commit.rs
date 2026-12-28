//! Making a commit and correcting the last one (Atlas-016).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// With `a.txt` staged and `b.txt` not.
fn open() -> (Ui, Sandbox) {
    let sandbox = Sandbox::new();
    sandbox.git(&["config", "user.name", "Bruno"]);
    sandbox.git(&["config", "user.email", "bruno@example.com"]);
    sandbox.commit("a.txt", "zero\n", "De Bruno");
    sandbox.git(&["config", "user.name", "Ana"]);
    sandbox.git(&["config", "user.email", "ana@example.com"]);
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.write("a.txt", "dois\n");
    sandbox.git(&["add", "a.txt"]);
    sandbox.write("b.txt", "um\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    (ui, sandbox)
}

fn message(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%B"]).trim().to_owned()
}

#[test]
fn a_title_and_a_description() {
    let (mut ui, sandbox) = open();
    // Without a title there is no commit.
    ui.click("Confirmar 1 arquivo");
    assert_eq!(message(&sandbox), "Início");
    ui.fill("commit-title", "feat(graph): cores de trilha do tema");
    assert!(ui.shows("36 de 72 letras no título"));
    ui.press("enter");
    ui.type_text("Depois da última, volta à primeira.");
    ui.shot("commit");
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o commit sair", |ui| ui.shows("Commit: feat(graph): cores de trilha do tema"));
    assert_eq!(
        message(&sandbox),
        "feat(graph): cores de trilha do tema\n\nDepois da última, volta à primeira."
    );
    ui.wait_until("os campos esvaziarem", |ui| !ui.shows("36 de 72 letras no título"));
    assert!(ui.shows("Nenhum arquivo preparado"));
}

#[test]
fn a_long_title_is_only_a_warning() {
    let (mut ui, sandbox) = open();
    let title = "Título ".repeat(12);
    ui.fill("commit-title", &title);
    assert!(ui.shows("84 de 72 letras no título"));
    ui.shot("commit-título-longo");
    ui.press("ctrl-enter");
    ui.wait_until("o commit sair", |_| message(&sandbox) == title.trim());
}

#[test]
fn the_message_stays_while_looking_at_other_things() {
    let (mut ui, sandbox) = open();
    ui.fill("commit-title", "Pela metade");
    ui.press("ctrl-,");
    ui.click("Voltar");
    // The shortcuts still work after the field leaves the screen.
    ui.fill("commit-title", "Pela metade");
    ui.click("Commit");
    ui.press("ctrl-,");
    ui.click("Voltar");
    ui.press("ctrl-t");
    let name = sandbox.path().file_name().unwrap().to_string_lossy().into_owned();
    ui.click(&name);
    ui.click("Alterações locais");
    assert!(ui.shows("11 de 72 letras no título"));
    // Nor when it does not work.
    sandbox.write(".git/hooks/pre-commit", "#!/bin/sh\necho faltou o teste >&2\nexit 1\n");
    let hook = sandbox.path().join(".git/hooks/pre-commit");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(hook, mode).unwrap();
    ui.click("Confirmar 1 arquivo");
    ui.wait_until("o aviso aparecer", |ui| ui.shows("faltou o teste"));
    assert!(ui.shows("11 de 72 letras no título"));
    assert_eq!(message(&sandbox), "Início");
}

#[test]
fn corrects_the_last_commit() {
    let (mut ui, sandbox) = open();
    ui.click("Corrigir o último commit");
    ui.wait_until("a mensagem chegar", |ui| ui.shows("6 de 72 letras no título"));
    ui.shot("commit-corrigir");
    ui.click("Corrigir o último commit");
    assert!(!ui.shows("6 de 72 letras no título"));
    ui.click("Corrigir o último commit");
    ui.wait_until("a mensagem chegar", |ui| ui.shows("6 de 72 letras no título"));
    ui.fill("commit-title", "Começo");
    ui.click("Corrigir com 1 arquivo");
    ui.wait_until("o commit mudar", |_| message(&sandbox) == "Começo");
    assert_eq!(sandbox.git(&["rev-list", "--count", "HEAD"]).trim(), "2");
    assert_eq!(sandbox.git(&["show", "HEAD:a.txt"]), "dois\n");
    // It goes back to a new commit by itself.
    ui.wait_until("a opção sair", |ui| ui.shows("Nenhum arquivo preparado"));
}

#[test]
fn warns_when_the_commit_is_already_on_the_server() {
    let (_, sandbox) = open();
    let _server = sandbox.with_server();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações locais");
    let warning = "Este commit já está em origin/main. Corrigir vai exigir um envio forçado.";
    assert!(!ui.shows(warning));
    ui.click("Corrigir o último commit");
    assert!(ui.shows(warning));
}

#[test]
fn who_helped_goes_in_the_message() {
    let (mut ui, sandbox) = open();
    ui.fill("commit-title", "A quatro mãos");
    ui.click("Adicionar coautor");
    assert!(!ui.shows("Ana"));
    ui.click("Bruno");
    assert!(ui.shows("Coautor Bruno"));
    ui.shot("commit-coautor");
    ui.click("Confirmar 1 arquivo");
    let expected = "A quatro mãos\n\nCo-authored-by: Bruno <bruno@example.com>";
    ui.wait_until("o commit sair", |_| message(&sandbox) == expected);
    ui.wait_until("o coautor sair", |ui| !ui.shows("Coautor Bruno"));
}

#[test]
fn ends_a_merge_with_the_message_that_git_made() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.git(&["switch", "-q", "-c", "tema"]);
    sandbox.commit("a.txt", "tema\n", "Tema");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "main\n", "Main");
    // Without any file to stage.
    sandbox.git(&["merge", "-q", "-s", "ours", "--no-commit", "tema"]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Alterações");
    ui.shot("commit-junção");
    ui.click("Concluir a junção");
    ui.wait_until("a junção terminar", |_| message(&sandbox) == "Merge branch 'tema'");
    assert_eq!(sandbox.git(&["log", "-1", "--format=%P"]).split(' ').count(), 2);
}
