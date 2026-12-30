//! Joining a branch with another (Atlas-023).

use gitatlas_core::vcs::git::testing::Sandbox;
use tempfile::TempDir;

use crate::common::Ui;

/// On `main`. `tema` has two commits that change the same line as `main` in `a.txt`, `limpa` has one
/// over another file, and `velha` is behind.
fn open() -> (Ui, Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    sandbox.commit("src/a.txt", "um\n", "Início");
    let server = sandbox.with_server();
    sandbox.git(&["branch", "velha"]);
    sandbox.git(&["switch", "-qc", "limpa"]);
    sandbox.commit("limpa.txt", "um\n", "Limpa");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.git(&["switch", "-qc", "tema"]);
    sandbox.commit("src/a.txt", "tema\n", "Tema");
    sandbox.commit("tema.txt", "tema\n", "Mais tema");
    sandbox.git(&["switch", "-q", "main"]);
    sandbox.commit("src/a.txt", "main\n", "Principal");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    (ui, sandbox, server)
}

fn ask(ui: &mut Ui, branch: &str) {
    ui.right_click(&format!("{branch}, só aqui"));
    ui.click("Mesclar em main");
}

fn title(sandbox: &Sandbox) -> String {
    sandbox.git(&["log", "-1", "--format=%s"]).trim().to_owned()
}

#[test]
fn joins_a_branch_and_takes_it_back() {
    let (mut ui, sandbox, _server) = open();
    ask(&mut ui, "limpa");
    let forecast = "Sem conflitos: 1 commit entra em main";
    ui.wait_until("a pergunta abrir", |ui| ui.shows(forecast));
    ui.shot("mesclar-sem-conflito");
    // Both have commits of their own, so it stays chosen as it was.
    ui.click("Só avançar");
    ui.click("Mesclar");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("limpa foi mesclada em main."));
    assert_eq!(title(&sandbox), "Merge branch 'limpa'");
    ui.click("Desfazer isto");
    ui.wait_until("voltar", |_| title(&sandbox) == "Principal");
}

#[test]
fn joins_in_a_single_commit_with_enter() {
    let (mut ui, sandbox, _server) = open();
    ask(&mut ui, "limpa");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Juntar em um commit só"));
    ui.click("Juntar em um commit só");
    ui.press("enter");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("limpa virou um commit só em main."));
    assert_eq!(title(&sandbox), "Limpa");
    assert_eq!(sandbox.git(&["log", "-1", "--format=%P"]).split(' ').count(), 1);
}

#[test]
fn tells_the_conflicts_before_and_can_go_back_after() {
    let (mut ui, sandbox, _server) = open();
    ask(&mut ui, "tema");
    ui.wait_until("a prévia aparecer", |ui| ui.shows("1 arquivo vai ter conflito"));
    ui.shot("mesclar");
    // It would have nowhere to stop.
    ui.click("Juntar em um commit só");
    ui.click("Mesclar");
    let stopped = "Merge parado: tema em main · 1 arquivo em conflito";
    ui.wait_until("a faixa aparecer", |ui| ui.shows(stopped));
    ui.shot("mesclar-parou");
    ui.click("Abortar merge");
    ui.click("Confirmar abortar");
    ui.wait_until("voltar", |ui| !ui.shows(stopped));
    assert_eq!((title(&sandbox), sandbox.read("src/a.txt")), ("Principal".into(), "main\n".into()));
}

#[test]
fn only_moves_forward_when_there_is_nothing_of_its_own() {
    let (mut ui, sandbox, _server) = open();
    ui.double_click("velha, só aqui");
    ui.wait_until("a branch mudar", |ui| ui.shows("Branch atual: velha"));
    ui.right_click("limpa, só aqui");
    ui.click("Mesclar em velha");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Só avançar"));
    ui.click("Só avançar");
    ui.click("Mesclar");
    ui.wait_until("a mensagem aparecer", |ui| ui.shows("velha avançou até limpa."));
    assert_eq!(title(&sandbox), "Limpa");
}

#[test]
fn says_when_there_is_nothing_to_join_or_something_is_in_the_way() {
    let (mut ui, sandbox, _server) = open();
    ask(&mut ui, "velha");
    let told = "main já tem todos os commits de velha.";
    ui.wait_until("a mensagem aparecer", |ui| ui.shows(told));
    sandbox.write("limpa.txt", "minha\n");
    ask(&mut ui, "limpa");
    ui.wait_until("a pergunta abrir", |ui| ui.shows("Criar um commit de merge"));
    ui.click("Mesclar");
    let problem = "1 arquivo com alterações que seriam perdidas: limpa.txt. Faça um commit, guarde \
                   em um stash ou descarte antes de mesclar.";
    ui.wait_until("o problema aparecer", |ui| ui.shows(problem));
    ui.shot("mesclar-com-alteracoes");
    ui.click("Cancelar");
    assert_eq!(
        (title(&sandbox), sandbox.read("limpa.txt")),
        ("Principal".into(), "minha\n".into())
    );
}
