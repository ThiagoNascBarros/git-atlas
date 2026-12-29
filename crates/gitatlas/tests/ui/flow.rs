//! Git Flow: starting and finishing features, releases and hotfixes (Atlas-028).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// `main` and `develop` are the same here and on the server, with the version 0.3.0.
fn open() -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox.git(&["tag", "v0.3.0"]);
    let server = sandbox.with_server();
    sandbox.git(&["switch", "-q", "-c", "develop"]);
    sandbox.git(&["push", "-q", "-u", "origin", "develop"]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn current(sandbox: &Sandbox) -> String {
    sandbox.git(&["branch", "--show-current"]).trim().to_owned()
}

fn title(sandbox: &Sandbox, revision: &str) -> String {
    sandbox.git(&["log", "-1", "--format=%s", revision]).trim().to_owned()
}

#[test]
fn starts_a_feature_with_the_next_number_and_finishes_it() {
    let (mut ui, sandbox, _server) = open();
    sandbox.git(&["branch", "feature/Atlas-022"]);
    ui.wait_until("a branch aparecer", |ui| ui.shows("feature/Atlas-022, só aqui"));
    ui.click("Git Flow");
    ui.shot("git-flow");
    assert!(ui.shows("Começar feature"));
    ui.press("enter");
    ui.wait_until("começar", |ui| ui.shows("Branch atual: feature/Atlas-023"));
    assert!(!ui.shows("Começar feature"));
    sandbox.commit("b.txt", "novo\n", "Novo");
    ui.wait_until("o commit aparecer", |ui| ui.shows("Commit: Novo"));

    ui.right_click("feature/Atlas-023, atual, só aqui");
    ui.shot("menu-feature");
    ui.click("Concluir feature");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Mesclar em develop"));
    ui.shot("concluir-feature");
    ui.press("enter");
    let told = "A branch feature/Atlas-023 foi concluída em develop.";
    ui.wait_until("a mensagem aparecer", |ui| ui.shows(told));
    assert_eq!(current(&sandbox), "develop");
    assert_eq!(title(&sandbox, "develop"), "Merge branch 'feature/Atlas-023' into develop");
    assert!(!sandbox.git(&["branch"]).contains("Atlas-023"));
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| current(&sandbox) == "feature/Atlas-023");
}

#[test]
fn finishes_a_release_and_sends_it() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Git Flow");
    ui.click("Release");
    ui.shot("git-flow-release");
    ui.click("Começar release");
    ui.wait_until("começar", |ui| ui.shows("Branch atual: release/0.4.0"));
    sandbox.commit("versao.txt", "0.4.0\n", "Versão 0.4.0");
    ui.wait_until("o commit aparecer", |ui| ui.shows("Commit: Versão 0.4.0"));
    ui.click("Git Flow");
    ui.shot("git-flow-em-release");
    ui.click("Concluir release");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Criar a tag v0.4.0"));
    assert!(ui.shows("Mesclar em main") && ui.shows("Mesclar de volta em develop"));
    ui.click("Enviar main, develop e a tag para origin");
    ui.shot("concluir-release");
    ui.click("Concluir release");
    let told = "A branch release/0.4.0 foi concluída em main e develop, com a tag v0.4.0. Tudo \
                foi enviado para origin.";
    ui.wait_until("a mensagem aparecer", |ui| ui.shows(told));
    ui.shot("release-concluida");
    assert_eq!(title(&sandbox, "main"), "Merge branch 'release/0.4.0'");
    assert_eq!(title(&sandbox, "origin/main"), "Merge branch 'release/0.4.0'");
    assert_eq!(title(&sandbox, "origin/develop"), "Merge tag 'v0.4.0' into develop");
    assert!(sandbox.git(&["ls-remote", "--tags", "origin"]).contains("v0.4.0"));
}

#[test]
fn stops_with_conflicts_at_the_last_step() {
    let (mut ui, sandbox, _server) = open();
    sandbox.git(&["switch", "-q", "-c", "hotfix/0.3.1", "main"]);
    sandbox.commit("a.txt", "hotfix\n", "Conserta");
    sandbox.git(&["switch", "-q", "develop"]);
    sandbox.commit("a.txt", "develop\n", "Desenvolve");
    ui.wait_until("a branch aparecer", |ui| ui.shows("hotfix/0.3.1, só aqui"));
    ui.right_click("hotfix/0.3.1, só aqui");
    ui.click("Concluir hotfix");
    let forecast = "1 arquivo vai ter conflito em develop. O GitAtlas para ali, e você resolve \
                    antes de concluir o merge.";
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Criar a tag v0.3.1"));
    if gitatlas_core::vcs::git::Git::default().version().unwrap().to_string().as_str() >= "2.38" {
        assert!(ui.shows(forecast));
    }
    ui.shot("concluir-com-conflito");
    ui.click("Enviar main, develop e a tag para origin");
    ui.click("Concluir hotfix");
    let told = "Falta resolver os conflitos em develop e concluir o merge. A branch hotfix/0.3.1 \
                continua. Nada foi enviado.";
    ui.wait_until("parar", |ui| ui.shows("Abortar merge") && ui.shows(told));
    ui.shot("hotfix-parado");
    assert_eq!(title(&sandbox, "v0.3.1"), "Merge branch 'hotfix/0.3.1'");
    // It all goes back, `main` and the tag too.
    ui.click("Abortar merge");
    ui.click("Confirmar abortar");
    ui.wait_until("voltar", |_| title(&sandbox, "main") == "Início");
    assert_eq!(sandbox.git(&["tag"]), "v0.3.0\n");
    assert_eq!(current(&sandbox), "develop");
}

#[test]
fn makes_develop_when_there_is_none() {
    let (mut ui, sandbox) = Ui::with_repository();
    ui.click("Git Flow");
    ui.shot("git-flow-sem-develop");
    ui.click("Criar develop a partir de main");
    ui.wait_until("a develop aparecer", |ui| ui.shows("Começar feature"));
    assert_eq!(current(&sandbox), "main");
    ui.fill("flow-name", "abas");
    ui.press("enter");
    ui.wait_until("começar", |ui| ui.shows("Branch atual: feature/abas"));
}

#[test]
fn uses_other_names() {
    let (mut ui, sandbox, _server) = open();
    ui.click("Git Flow");
    ui.click("Nomes do Git Flow");
    ui.fill("flow-feature", "release/");
    ui.shot("git-flow-nomes");
    ui.press("enter");
    let problem = "As branches e os prefixos do Git Flow precisam ser nomes válidos e diferentes \
                   entre si.";
    ui.wait_until("o problema aparecer", |ui| ui.shows(problem));
    ui.fill("flow-feature", "tarefa/");
    ui.click("Guardar nomes");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("Os nomes do Git Flow mudaram."));
    assert_eq!(sandbox.git(&["config", "gitflow.prefix.feature"]), "tarefa/\n");
    ui.click("Git Flow");
    ui.type_text("x");
    ui.press("enter");
    ui.wait_until("começar", |ui| ui.shows("Branch atual: tarefa/x"));
}
