//! Other repositories inside the one that is open (Atlas-043).

use std::{fs, path::Path};

use gitatlas_core::vcs::git::{Git, testing::Sandbox};

use crate::common::Ui;

/// Where the submodules come from.
fn library() -> Sandbox {
    let library = Sandbox::new();
    library.commit("lupa.svg", "um\n", "Primeiro ícone");
    library
}

fn project() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Início");
    sandbox
}

fn git() -> Git {
    Git::new(Sandbox::LOCAL_GIT)
}

fn add(sandbox: &Sandbox, library: &Sandbox, path: &str) {
    let from = library.path().to_str().unwrap();
    let allow = "protocol.file.allow=always";
    sandbox.git(&["-c", allow, "submodule", "--quiet", "add", "--", from, path]);
}

fn commit_in(sandbox: &Sandbox, path: &str, subject: &str) {
    let me = ["-C", path, "-c", "user.name=Ana", "-c", "user.email=ana@example.com"];
    sandbox.git(&[&me[..], &["commit", "-q", "--allow-empty", "-m", subject]].concat());
}

/// With one as the project wants, one ahead of it and one that was not started.
fn with_three() -> (Sandbox, Sandbox) {
    let (sandbox, library) = (project(), library());
    for path in ["docs/site", "vendor/icones", "vendor/temas"] {
        add(&sandbox, &library, path);
    }
    sandbox.git(&["commit", "-qm", "Submódulos"]);
    sandbox.git(&["submodule", "--quiet", "deinit", "-f", "--", "docs/site"]);
    for subject in ["Troca o ícone de tag", "Corrige o traço da pasta", "Adiciona a lupa"] {
        commit_in(&sandbox, "vendor/icones", subject);
    }
    (sandbox, library)
}

fn open(folder: &Path) -> Ui {
    let mut ui = Ui::open(tempfile::tempdir().unwrap(), git(), 1440.);
    ui.open_folder(folder);
    ui
}

const AHEAD: &str = "vendor/icones, 3 à frente";
const SAME: &str = "vendor/icones, no commit do projeto";
const NOT_STARTED: &str = "docs/site, não iniciado";

#[test]
fn shows_how_far_each_one_is_and_the_project_can_use_its_commit() {
    let (sandbox, _library) = with_three();
    let mut ui = open(sandbox.path());
    ui.wait_until("the submodules", |ui| ui.shows(AHEAD));
    assert!(ui.shows("Submódulos, 3") && ui.shows(NOT_STARTED));
    assert!(ui.shows("vendor/temas, no commit do projeto"));
    ui.click(AHEAD);
    ui.wait_until("the commits", |ui| ui.shows("Commits a mais, 3"));
    assert!(ui.shows("3 commits à frente do que o projeto usa"));
    assert!(ui.shows("Corrige o traço da pasta"));
    ui.shot("submodulo");
    ui.click("Usar o commit da pasta");
    ui.wait_until("the same", |ui| ui.shows(SAME));
    ui.wait_until("the panel", |ui| ui.shows("No commit que o projeto usa"));
    assert!(!ui.shows("Usar o commit da pasta") && !ui.shows("Commits a mais, 3"));
    ui.press("ctrl-z");
    ui.wait_until("the way back", |ui| ui.shows(AHEAD) && ui.shows("Voltar ao do projeto"));
    ui.click("Voltar ao do projeto");
    ui.wait_until("the one of the project", |ui| ui.shows(SAME));
    assert_eq!(sandbox.git(&["status", "--porcelain"]), "");
    // It leaves the panel when something else is chosen.
    ui.click("main, atual");
    assert!(!ui.shows("No commit que o projeto usa"));
}

#[test]
fn goes_after_a_project_that_moved_on() {
    let (sandbox, _library) = with_three();
    sandbox.git(&["add", "vendor/icones"]);
    sandbox.git(&["commit", "-qm", "Ícones novos"]);
    sandbox.git(&["-C", "vendor/icones", "reset", "-q", "--hard", "HEAD~3"]);
    let mut ui = open(sandbox.path());
    ui.wait_until("that it is behind", |ui| ui.shows("vendor/icones, 3 atrás"));
    ui.click("vendor/icones, 3 atrás");
    ui.wait_until("the commits", |ui| ui.shows("Commits a menos, 3"));
    assert!(ui.shows("3 commits atrás do que o projeto usa"));
    ui.shot("submodulo-atras");
    ui.click("Atualizar para o do projeto");
    ui.wait_until("the one of the project", |ui| ui.shows(SAME));
}

#[test]
fn starts_the_ones_that_are_not_here() {
    let (sandbox, _library) = with_three();
    let mut ui = open(sandbox.path());
    ui.wait_until("the submodules", |ui| ui.shows(NOT_STARTED));
    ui.right_click(NOT_STARTED);
    for item in ["Iniciar e baixar", "Copiar endereço", "Remover submódulo"] {
        assert!(ui.shows(item), "{item}");
    }
    assert!(!ui.shows("Abrir em nova aba"));
    ui.shot("menu-submodulo");
    // The panel on the right has the same button.
    ui.press("down enter");
    ui.wait_until("that one", |ui| ui.shows("docs/site, no commit do projeto"));
    assert!(sandbox.path().join("docs/site/lupa.svg").exists());
    // And all of them.
    sandbox.git(&["submodule", "--quiet", "deinit", "-f", "--", "docs/site", "vendor/temas"]);
    ui.wait_until("that they left", |ui| ui.shows("vendor/temas, não iniciado"));
    ui.right_click("Submódulos, 3");
    assert!(ui.shows("Adicionar submódulo"));
    ui.click("Iniciar e atualizar todos");
    ui.wait_until("all of them", |ui| {
        ui.shows("docs/site, no commit do projeto")
            && ui.shows("vendor/temas, no commit do projeto")
    });
}

#[test]
fn adds_the_first_one() {
    let (sandbox, library) = (project(), library());
    let mut ui = open(sandbox.path());
    assert!(!ui.shows("Submódulos, 0"));
    ui.click("Ferramentas");
    ui.click("Adicionar submódulo");
    ui.fill("submodule-url", "/nao/existe/temas.git");
    ui.shot("novo-submodulo");
    ui.press("enter");
    let missing = "O servidor não tem este repositório, ou a sua conta não pode vê-lo.";
    ui.wait_until("why not", |ui| ui.shows(missing));
    assert!(!sandbox.path().join("temas").exists());
    ui.fill("submodule-url", library.path().to_str().unwrap());
    ui.fill("submodule-path", "vendor/temas");
    ui.press("enter");
    let row = "vendor/temas, no commit do projeto";
    ui.wait_until("the new one", |ui| ui.shows("Submódulos, 1") && ui.shows(row));
    ui.wait_until("the end", |ui| !ui.shows("Pasta no projeto"));
    assert!(ui.shows("vendor/temas está pronto para o próximo commit."));
    assert_eq!(sandbox.git(&["status", "--porcelain"]), "A  .gitmodules\nA  vendor/temas\n");
    ui.click("Desfazer isto");
    ui.wait_until("the way back", |ui| !ui.shows("Submódulos, 1"));
    assert!(!sandbox.path().join("vendor/temas").exists());
    assert_eq!(sandbox.git(&["status", "--porcelain"]), "");
}

#[test]
fn opens_in_a_tab_and_what_is_done_there_shows_here() {
    let (sandbox, _library) = with_three();
    let mut ui = open(sandbox.path());
    ui.wait_until("the submodules", |ui| ui.shows(AHEAD));
    ui.double_click("vendor/temas, no commit do projeto");
    ui.wait_until("the tab", |ui| ui.shows("Fechar temas") && ui.shows("Branch atual: main"));
    commit_in(&sandbox, "vendor/temas", "Mais um");
    ui.press("ctrl-shift-tab");
    ui.wait_until("the news", |ui| ui.shows("vendor/temas, 1 à frente"));
}

#[test]
fn a_clean_one_leaves_at_once_and_comes_back() {
    let (sandbox, _library) = with_three();
    let mut ui = open(sandbox.path());
    let row = "vendor/temas, no commit do projeto";
    ui.wait_until("the submodules", |ui| ui.shows(row));
    ui.click(row);
    ui.press("delete");
    ui.wait_until("the end", |ui| ui.shows("Submódulos, 2"));
    assert!(ui.shows("O submódulo vendor/temas foi removido."));
    assert!(!sandbox.path().join("vendor/temas").exists());
    assert!(!ui.shows("No commit que o projeto usa"), "the panel is not about it any more");
    ui.press("ctrl-z");
    ui.wait_until("the way back", |ui| ui.shows(row));
    assert!(sandbox.path().join("vendor/temas/lupa.svg").exists());
}

#[test]
fn its_tab_goes_with_the_undo_and_the_redo() {
    let (sandbox, library) = (project(), library());
    let mut ui = open(sandbox.path());
    ui.click("Ferramentas");
    ui.click("Adicionar submódulo");
    ui.fill("submodule-url", library.path().to_str().unwrap());
    ui.fill("submodule-path", "vendor/temas");
    ui.press("enter");
    let row = "vendor/temas, no commit do projeto";
    ui.wait_until("the end", |ui| ui.shows(row) && !ui.shows("Pasta no projeto"));
    let open_and_come_back = |ui: &mut Ui| {
        ui.double_click(row);
        ui.wait_until("the tab", |ui| ui.shows("Fechar temas"));
        ui.press("ctrl-shift-tab");
        ui.wait_until("the project", |ui| ui.shows(row));
    };
    open_and_come_back(&mut ui);
    ui.press("ctrl-z");
    ui.wait_until("only this tab", |ui| !ui.shows("Fechar temas") && !ui.shows(row));
    ui.press("ctrl-shift-z");
    ui.wait_until("the way forward", |ui| ui.shows(row));
    ui.click(row);
    ui.press("delete");
    ui.wait_until("that it left", |ui| !ui.shows(row));
    ui.press("ctrl-z");
    ui.wait_until("the way back", |ui| ui.shows(row));
    open_and_come_back(&mut ui);
    ui.press("ctrl-shift-z");
    ui.wait_until("only this tab again", |ui| !ui.shows("Fechar temas") && !ui.shows(row));
}

#[test]
fn asks_before_losing_what_is_in_one() {
    let (sandbox, _library) = with_three();
    fs::write(sandbox.path().join("vendor/icones/lupa.svg"), "dois\n").unwrap();
    let mut ui = open(sandbox.path());
    let row = "vendor/icones, 1 arquivo alterado, 3 à frente";
    ui.wait_until("the submodules", |ui| ui.shows(row));
    ui.right_click(row);
    ui.click("Remover submódulo");
    ui.wait_until("the question", |ui| ui.shows("Remover vendor/icones?"));
    assert!(ui.shows("1 arquivo alterado vai se perder"));
    ui.shot("remover-submodulo");
    ui.click("Remover e perder as alterações");
    ui.wait_until("the end", |ui| ui.shows("Submódulos, 2"));
    assert!(!ui.shows("Remover vendor/icones?"));
}

#[test]
fn asks_before_losing_what_git_ignores_in_one() {
    let (sandbox, _library) = with_three();
    let folder = sandbox.path().join("vendor/temas");
    let ignored = sandbox.path().join(".git/modules/vendor/temas/info/exclude");
    fs::write(ignored, "saida/\nsegredo.env\n").unwrap();
    fs::write(folder.join("segredo.env"), "senha\n").unwrap();
    fs::create_dir(folder.join("saida")).unwrap();
    fs::write(folder.join("saida/tema.css"), "a {}\n").unwrap();
    let mut ui = open(sandbox.path());
    let row = "vendor/temas, no commit do projeto";
    ui.wait_until("the submodules", |ui| ui.shows(row));
    ui.click(row);
    ui.press("delete");
    ui.wait_until("the question", |ui| ui.shows("Remover vendor/temas?"));
    assert!(ui.shows("2 itens que o Git ignora vão se perder"));
    assert!(ui.shows("Ignorado saida") && ui.shows("Ignorado segredo.env"));
    assert!(ui.shows("Isto não dá para desfazer."));
    assert!(folder.join("segredo.env").exists());
    ui.shot("remover-submodulo-ignorados");
    ui.click("Remover e perder os arquivos");
    ui.wait_until("the end", |ui| ui.shows("Submódulos, 2"));
    assert!(!folder.exists());
}

#[test]
fn discarding_everything_leaves_the_submodules() {
    let (sandbox, _library) = with_three();
    sandbox.write("a.txt", "dois\n");
    let mut ui = open(sandbox.path());
    ui.wait_until("the submodules", |ui| ui.shows(AHEAD));
    ui.click("Ferramentas das alterações");
    ui.click("Descartar tudo que não foi preparado");
    ui.wait_until("the end", |ui| ui.shows("a.txt foi descartado."));
    assert_eq!(sandbox.read("a.txt"), "um\n");
    assert!(ui.shows(AHEAD));
}
