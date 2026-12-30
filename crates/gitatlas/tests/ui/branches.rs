//! Going from branch to branch, from the menus, the keyboard and the toolbar (Atlas-022).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// On `main`, with `develop` one commit ahead on another file, `fix/abas` with one of its own, and
/// `nova` only on the server.
fn open() -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-qc", "nova"]);
    sandbox.commit("nova.txt", "um\n", "Nova");
    sandbox.git(&["push", "-q", "origin", "nova"]);
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.git(&["branch", "-qD", "nova"]);
    sandbox.git(&["switch", "-qc", "develop"]);
    sandbox.commit("a.txt", "dois\n", "Segundo");
    sandbox.git(&["push", "-q", "--set-upstream", "origin", "develop"]);
    sandbox.git(&["switch", "-qc", "fix/abas"]);
    sandbox.commit("abas.txt", "um\n", "Abas");
    sandbox.git(&["switch", "-q", "main"]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn current(sandbox: &Sandbox) -> String {
    sandbox.git(&["branch", "--show-current"]).trim().to_owned()
}

fn wait_for_branch(ui: &mut Ui, name: &str) {
    let label = format!("Branch atual: {name}");
    ui.wait_until("a branch mudar", |ui| ui.shows(&label));
}

#[test]
fn the_signs_tell_what_is_here_and_what_is_on_the_server() {
    let (mut ui, _sandbox, _server) = open();
    for label in [
        "main, atual, igual ao remoto",
        "develop, igual ao remoto",
        "fix/abas, só aqui",
        "origin/nova, só no remoto",
        "origin, 3",
        // In the graph.
        "main, branch atual, neste computador e em origin",
        "develop, neste computador e em origin",
        "fix/abas, neste computador",
        "origin/nova, no remoto",
        "Igual a origin/main",
    ] {
        assert!(ui.shows(label), "{label}");
    }
    ui.shot("local-e-remoto");
}

#[test]
fn a_merge_halfway_keeps_everyone_where_they_are() {
    let (mut ui, sandbox, _server) = open();
    sandbox.write(".git/MERGE_HEAD", &sandbox.git(&["rev-parse", "fix/abas"]));
    ui.wait_until("a faixa do merge aparecer", |ui| ui.shows("Abortar merge"));
    ui.right_click("fix/abas, só aqui");
    ui.click("Mudar para esta branch");
    let reason =
        "Há uma operação pela metade neste repositório. Termine ou cancele antes de continuar.";
    ui.wait_until("o motivo aparecer", |ui| ui.shows(reason));
    assert_eq!(current(&sandbox), "main");
}

#[test]
fn the_menu_goes_to_a_branch_and_the_message_comes_back() {
    let (mut ui, sandbox, _server) = open();
    sandbox.write("novo.txt", "novo\n");
    ui.right_click("fix/abas, só aqui");
    ui.shot("menu-branch");
    ui.click("Mudar para esta branch");
    wait_for_branch(&mut ui, "fix/abas");
    assert_eq!(current(&sandbox), "fix/abas");
    assert!(ui.shows("Só neste computador"));
    assert!(ui.shows("Você está em fix/abas. 1 arquivo alterado veio junto."));
    ui.shot("mudou-de-branch");
    ui.click("Desfazer isto");
    wait_for_branch(&mut ui, "main");
}

#[test]
fn two_clicks_or_enter_also_go() {
    let (mut ui, sandbox, _server) = open();
    ui.double_click("develop, igual ao remoto");
    wait_for_branch(&mut ui, "develop");
    // From the label in the graph.
    ui.double_click("main, neste computador e em origin");
    wait_for_branch(&mut ui, "main");
    // A branch of the server becomes one here, that follows it.
    ui.click("origin/nova, só no remoto");
    ui.press("enter");
    wait_for_branch(&mut ui, "nova");
    assert_eq!(sandbox.git(&["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/nova\n");
}

#[test]
fn a_commit_is_checked_out_from_its_menu() {
    let (mut ui, sandbox, _server) = open();
    ui.right_click("Commit: Segundo");
    ui.shot("menu-commit");
    ui.click("Mudar para este commit");
    wait_for_branch(&mut ui, "fora de uma branch");
    assert_eq!(current(&sandbox), "");
    assert!(ui.shows("Você está neste commit, fora de uma branch"));
}

#[test]
fn asks_what_to_do_with_changes_in_the_way() {
    let (mut ui, sandbox, _server) = open();
    sandbox.write("a.txt", "meu\n");
    ui.double_click("develop, igual ao remoto");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Guardar e mudar"));
    ui.shot("mudar-com-alteracoes");
    ui.click("Cancelar");
    assert_eq!((current(&sandbox), sandbox.read("a.txt")), ("main".into(), "meu\n".into()));

    ui.double_click("develop, igual ao remoto");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Guardar e mudar"));
    ui.click("Mudar assim");
    wait_for_branch(&mut ui, "develop");
    assert_eq!(sandbox.read("a.txt"), "dois\n");
    ui.wait_until("o stash aparecer", |ui| ui.shows("Stashes, 1"));
    ui.press("ctrl-z");
    wait_for_branch(&mut ui, "main");
    assert_eq!(sandbox.read("a.txt"), "meu\n");

    ui.double_click("develop, igual ao remoto");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Levar comigo"));
    ui.click("Levar comigo");
    ui.click("Mudar assim");
    wait_for_branch(&mut ui, "develop");
    let told = "Você está em develop. Há conflitos em 1 arquivo, e uma cópia ficou em um stash.";
    assert!(ui.shows(told));
}

#[test]
fn makes_a_branch_from_the_toolbar_and_goes() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Branch");
    ui.type_text("main");
    ui.press("enter");
    let problem = "Já existe uma branch chamada \"main\".";
    ui.wait_until("o problema aparecer", |ui| ui.shows(problem));
    ui.fill("branch-name", "feature/Atlas-1");
    ui.shot("criar-branch");
    ui.click("Criar branch");
    wait_for_branch(&mut ui, "feature/Atlas-1");
    assert_eq!(current(&sandbox), "feature/Atlas-1");
    assert!(!ui.shows("Nome da branch"));
}

#[test]
fn makes_a_branch_from_a_commit_without_leaving() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Commit: Abas");
    ui.press("ctrl-b");
    ui.type_text("outra");
    ui.click("Mudar para ela");
    ui.click("Criar branch");
    ui.wait_until("a branch aparecer", |ui| ui.shows("outra, só aqui"));
    assert_eq!(current(&sandbox), "main");
    assert_eq!(sandbox.git(&["log", "-1", "--format=%s", "outra"]), "Abas\n");
    // Escape leaves without making anything.
    ui.press("ctrl-b");
    assert!(ui.shows("Nome da branch"));
    ui.press("escape");
    assert!(!ui.shows("Nome da branch"));
}

#[test]
fn renames_with_f2() {
    let (mut ui, sandbox, _server) = open();
    ui.click("fix/abas, só aqui");
    ui.press("f2");
    ui.fill("branch-new-name", "nome ruim");
    ui.press("enter");
    ui.wait_until("o problema aparecer", |ui| {
        ui.shows(
            "\"nome ruim\" não serve como nome de branch. Use letras, números, - _ . e / sem \
             espaços.",
        )
    });
    ui.fill("branch-new-name", "fix/janelas");
    ui.shot("renomear");
    ui.press("enter");
    ui.wait_until("o nome mudar", |ui| ui.shows("fix/janelas, só aqui"));
    assert!(!ui.shows("Novo nome da branch"));
    assert!(sandbox.git(&["branch", "--list", "fix/abas"]).is_empty());
}

#[test]
fn deletes_and_brings_back() {
    let (mut ui, _sandbox, _server) = open();
    ui.click("fix/abas, só aqui");
    ui.press("delete");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Excluir branch"));
    ui.shot("excluir");
    ui.press("enter");
    ui.wait_until("a branch sair", |ui| !ui.shows("fix/abas, só aqui"));
    ui.click("Desfazer isto");
    ui.wait_until("a branch voltar", |ui| ui.shows("fix/abas, só aqui"));
}

#[test]
fn deletes_here_and_on_the_server() {
    let (mut ui, sandbox, _server) = open();
    ui.click("develop, igual ao remoto");
    ui.press("delete");
    let there = "Excluir também do origin. Isto não dá para desfazer.";
    ui.wait_until("a pergunta abrir", |ui| ui.shows(there));
    ui.click(there);
    ui.click("Excluir branch");
    ui.wait_until("a branch sair", |ui| {
        !ui.shows("develop, igual ao remoto") && !ui.shows("origin/develop")
    });
    assert!(!sandbox.git(&["ls-remote", "origin"]).contains("develop"));

    ui.right_click("origin/nova, só no remoto");
    ui.click("Excluir do origin");
    // The same words, now in the question.
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Cancelar"));
    ui.click("Excluir do origin");
    ui.wait_until("a branch sair", |ui| ui.shows("nova foi excluída do origin."));
    assert!(!sandbox.git(&["ls-remote", "origin"]).contains("nova"));
}

#[test]
fn copies_names_and_hashes() {
    let (mut ui, sandbox, _server) = open();
    let copied = |ui: &mut Ui| {
        ui.with(|_, cx| cx.read_from_clipboard().and_then(|it| it.text())).unwrap_or_default()
    };
    ui.click("fix/abas, só aqui");
    ui.press("ctrl-c");
    assert_eq!(copied(&mut ui), "fix/abas");
    ui.click("Commit: Segundo");
    ui.press("ctrl-c");
    assert_eq!(copied(&mut ui), sandbox.git(&["rev-parse", "develop"]).trim());
    assert!(ui.shows("Hash copiado"));
}

#[test]
fn the_local_changes_have_a_menu() {
    let (mut ui, sandbox, _server) = open();
    sandbox.write("a.txt", "dois\n");
    ui.wait_until("as alterações aparecerem", |ui| ui.shows("Alterações locais"));
    ui.right_click("Alterações locais");
    ui.shot("menu-alteracoes");
    ui.press("down enter");
    ui.wait_until("o arquivo ir", |_| sandbox.git(&["status", "--porcelain"]) == "M  a.txt\n");
    ui.press("ctrl-shift-s");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Guardar alterações"));
}
