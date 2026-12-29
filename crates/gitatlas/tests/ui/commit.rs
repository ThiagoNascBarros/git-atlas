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

fn tool(ui: &mut Ui, name: &str) {
    ui.click("Ferramentas do commit");
    ui.click(name);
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
    assert!(ui.shows("0 de 72 letras no título") && ui.shows("0 de 5.000 letras na descrição"));
    // Nothing is staged now, and it only says so to who wants a commit.
    let missing = "Nenhum arquivo preparado. Prepare o que vai no commit.";
    assert!(!ui.shows(missing));
    ui.fill("commit-title", "Outro");
    assert!(ui.shows(missing));
}

#[test]
fn a_long_title_goes_on_in_the_description() {
    let (mut ui, sandbox) = open();
    ui.fill("commit-title", "Título ".repeat(12).trim());
    assert!(ui.shows("83 de 72 letras no título"));
    assert!(ui.shows("Passou 11 letras do limite. Encurte o título para confirmar."));
    ui.shot("commit-titulo-longo");
    ui.press("ctrl-enter");
    ui.click("Confirmar 1 arquivo");
    assert_eq!(message(&sandbox), "Início");
    ui.click("Passar o resto para a descrição");
    assert!(ui.shows("69 de 72 letras no título") && ui.shows("13 de 5.000 letras na descrição"));
    ui.press("ctrl-enter");
    let expected = format!("{}\n\nTítulo Título", "Título ".repeat(10).trim());
    ui.wait_until("o commit sair", |_| message(&sandbox) == expected);
}

#[test]
fn the_message_stays_while_looking_at_other_things() {
    let (mut ui, sandbox) = open();
    ui.fill("commit-title", "Pela metade");
    ui.press("ctrl-,");
    ui.click("Voltar");
    // The shortcuts still work after the field leaves the screen.
    ui.fill("commit-title", "Pela metade");
    ui.click("Commit: Início");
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
    tool(&mut ui, "Corrigir o último commit");
    ui.wait_until("a mensagem chegar", |ui| ui.shows("6 de 72 letras no título"));
    ui.shot("commit-corrigir");
    ui.click("Voltar a um novo commit");
    assert!(!ui.shows("6 de 72 letras no título"));
    tool(&mut ui, "Corrigir o último commit");
    ui.wait_until("a mensagem chegar", |ui| ui.shows("6 de 72 letras no título"));
    ui.fill("commit-title", "Começo");
    ui.click("Corrigir com 1 arquivo");
    ui.wait_until("o commit mudar", |_| message(&sandbox) == "Começo");
    assert_eq!(sandbox.git(&["rev-list", "--count", "HEAD"]).trim(), "2");
    assert_eq!(sandbox.git(&["show", "HEAD:a.txt"]), "dois\n");
    // It goes back to a new commit by itself.
    ui.wait_until("a opção sair", |ui| !ui.shows("Voltar a um novo commit"));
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
    tool(&mut ui, "Corrigir o último commit");
    assert!(ui.shows(warning));
}

#[test]
fn who_helped_goes_in_the_message() {
    let (mut ui, sandbox) = open();
    ui.fill("commit-title", "A quatro mãos");
    ui.click("Ferramentas do commit");
    ui.click("Adicionar coautor");
    ui.shot("ferramentas-do-commit");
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
    // The title that Git makes is longer than the limit, and that stops nobody.
    let branch = format!("feature/{}", "tema-".repeat(16));
    sandbox.git(&["switch", "-q", "-c", &branch]);
    sandbox.commit("a.txt", "tema\n", "Tema");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("a.txt", "main\n", "Main");
    // Without any file to stage.
    sandbox.git(&["merge", "-q", "-s", "ours", "--no-commit", &branch]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Ver alterações");
    ui.shot("commit-junção");
    ui.click("Concluir a junção");
    ui.wait_until("a junção terminar", |_| {
        message(&sandbox) == format!("Merge branch '{branch}'")
    });
    assert_eq!(sandbox.git(&["log", "-1", "--format=%P"]).split(' ').count(), 2);
}

#[test]
fn corrects_a_commit_with_a_title_that_was_already_long() {
    let (_, sandbox) = open();
    let title = "Título ".repeat(12).trim().to_owned();
    sandbox.git(&["commit", "-qm", &title]);
    sandbox.git(&["add", "b.txt"]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    tool(&mut ui, "Corrigir o último commit");
    ui.wait_until("a mensagem chegar", |ui| ui.shows("83 de 72 letras no título"));
    ui.click("Corrigir com 1 arquivo");
    ui.wait_until("o commit mudar", |_| {
        sandbox.git(&["show", "--format=", "--name-only", "HEAD"]).contains("b.txt")
    });
    assert_eq!(message(&sandbox), title);
}
