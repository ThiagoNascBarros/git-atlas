//! What a commit is and its files (Atlas-007).

use gitatlas_core::vcs::git::testing::Sandbox;

use gitatlas::views::repository::history::Selection;

use crate::common::Ui;

fn subject(ui: &mut Ui) -> String {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| {
        let details = repository.read(cx).details().read(cx);
        details.details().map_or_else(String::new, |it| it.commit.subject.clone())
    })
}

fn sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("src/graph/theme.rs", "um\n", "Cores do tema");
    sandbox.write("src/graph/lanes.rs", "um\n");
    sandbox.write("src/graph/theme.rs", "dois\n");
    sandbox.write("LEIAME.md", "um\n");
    sandbox.git(&["add", "."]);
    let message = "Calcula as colunas do grafo\n\nCada página continua de onde a anterior parou.";
    sandbox.git(&["commit", "-qm", message]);
    sandbox
}

#[test]
fn shows_the_commit_and_goes_to_its_parent() {
    let sandbox = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    // Without local changes, what is checked out comes selected.
    assert_eq!(subject(&mut ui), "Calcula as colunas do grafo");
    assert!(ui.shows("Modificado theme.rs") && ui.shows("Novo LEIAME.md"));
    ui.shot("detalhes");
    ui.click("Copiar hash");
    let copied = ui.with(|_, cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap();
    assert_eq!(copied, sandbox.git(&["rev-parse", "HEAD"]).trim());
    let parent = sandbox.git(&["rev-parse", "HEAD~1"]);
    let parent_button = format!("Ir para o pai {}", &parent[..7]);
    assert!(!ui.shows(&parent_button));
    ui.click("Mais detalhes");
    ui.click(&parent_button);
    assert_eq!(subject(&mut ui), "Cores do tema");
}

#[test]
fn files_can_be_seen_by_folder() {
    let sandbox = sandbox();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui.click("Ver os arquivos por pasta");
    assert!(ui.shows("Pasta src/graph") && ui.shows("Novo lanes.rs"));
    ui.shot("detalhes-por-pasta");
    ui.click("Pasta src/graph");
    assert!(!ui.shows("Novo lanes.rs"));
    let mut ui = ui.reopen();
    assert!(ui.shows("Pasta src/graph"));
}

#[test]
fn local_changes_are_never_out_of_sight() {
    let sandbox = sandbox();
    sandbox.write("LEIAME.md", "dois\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    assert!(ui.shows("Modificado LEIAME.md") && !ui.shows("Copiar hash"));
    assert!(ui.shows("Painel: Alterações"));
    ui.click("Commit: Cores do tema");
    assert!(ui.shows("Painel: Commit") && !ui.shows("Modificado LEIAME.md"));
    assert!(ui.shows("1 arquivo ainda não commitado"));
    ui.click("Ver alterações");
    assert!(ui.shows("Modificado LEIAME.md"));
    let history = ui.history();
    let selected = ui.with(|_, cx| history.read(cx).selected().cloned());
    assert_eq!(selected, Some(Selection::Local));
}

#[test]
fn the_message_comes_apart_from_what_is_for_programs() {
    let sandbox = sandbox();
    sandbox.write("LEIAME.md", "dois\n");
    let message = "Explica como instalar\n\nSem falar de compilação.\n\n\
                   Co-Authored-By: Bia <bia@example.com>\nClaude-Session: https://example.com/a";
    sandbox.git(&["commit", "-qam", message]);
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    assert!(ui.shows("Ana com Bia") && ui.shows("Mensagem do commit"));
    ui.shot("mensagem-do-commit");
    ui.click("Mais detalhes");
    ui.shot("mais-detalhes");
}
