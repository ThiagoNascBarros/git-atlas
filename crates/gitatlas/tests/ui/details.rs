//! What a commit is and its files (Atlas-007).

use gitatlas_core::vcs::git::testing::Sandbox;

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
    ui.click(&format!("Ir para o pai {}", &parent[..7]));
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
fn local_changes_have_their_own_tab() {
    let sandbox = sandbox();
    sandbox.write("LEIAME.md", "dois\n");
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    assert!(ui.shows("Modificado LEIAME.md") && !ui.shows("Copiar hash"));
    ui.click("Commit");
    assert!(!ui.shows("Modificado LEIAME.md"));
    ui.click("Commit: Cores do tema");
    ui.click("Alterações");
    assert!(ui.shows("Modificado LEIAME.md"));
}
