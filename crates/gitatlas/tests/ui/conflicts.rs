//! Solving what Git could not join (Atlas-034).

use std::fs;

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

const BASE: &str = "pub fn restaurar(pasta: &Path) -> Aba {\n    let limite = 10;\n    \
                    let aba = abrir(pasta);\n    aba.ordenar();\n    aba.marcar();\n    aba\n}\n";
const CURRENT: &str = "pub fn restaurar(pasta: &Path) -> Aba {\n    let limite = 10;\n    \
                       let aba = abrir(pasta, limite)?;\n    aba.ordenar();\n    \
                       aba.marcar_recente();\n    aba.guardar(limite);\n    aba\n}\n";
const INCOMING: &str = "pub fn restaurar(pasta: &Path) -> Aba {\n    let limite = 10;\n    \
                        let aba = abrir(&pasta).ok();\n    aba.ordenar();\n    \
                        aba.avisar_pasta_ausente();\n    aba\n}\n";

/// A merge of `fix/abas` into `main` that stopped: `tabs.rs` with two conflicts, `antigo.rs` that
/// was deleted in `fix/abas`, `icone.bin` and `novo.rs`, that is only there.
fn stopped() -> Sandbox {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.path().join("src")).unwrap();
    sandbox.write("src/tabs.rs", BASE);
    sandbox.write("src/antigo.rs", "um\n");
    fs::write(sandbox.path().join("icone.bin"), [0, 1]).unwrap();
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Início"]);
    sandbox.git(&["checkout", "-qb", "fix/abas"]);
    sandbox.write("src/tabs.rs", INCOMING);
    sandbox.write("src/novo.rs", "novo\n");
    fs::write(sandbox.path().join("icone.bin"), [0; 1500]).unwrap();
    sandbox.git(&["rm", "-q", "src/antigo.rs"]);
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Avisa quando a pasta sumiu"]);
    sandbox.git(&["checkout", "-q", "main"]);
    sandbox.write("src/tabs.rs", CURRENT);
    sandbox.write("src/antigo.rs", "dois\n");
    fs::write(sandbox.path().join("icone.bin"), [0; 2]).unwrap();
    sandbox.git(&["commit", "-qam", "Guarda as recentes"]);
    sandbox.git_stops(&["merge", "fix/abas"]);
    sandbox
}

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

fn result(ui: &mut Ui) -> String {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| {
        let conflicts = repository.read(cx).conflicts().read(cx);
        conflicts.result().unwrap().read(cx).value().to_string()
    })
}

fn open_tabs(ui: &mut Ui) {
    ui.click("Resolver conflitos");
    ui.click("Conflito tabs.rs: 2 conflitos");
}

#[test]
fn a_file_is_solved_by_blocks_and_by_lines() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    assert!(ui.shows("Merge parado: fix/abas em main · 3 arquivos em conflito"));
    ui.shot("conflitos-faixa");
    open_tabs(&mut ui);
    assert!(ui.shows("Atual: main"));
    assert!(ui.shows("Entrada: fix/abas"));
    assert!(ui.shows("0 de 2 resolvidos"));
    assert!(ui.shows("Sem conflito: novo.rs"));
    // Until something is picked, the result is as it was in the base.
    assert_eq!(result(&mut ui), BASE);
    ui.click("Atual no conflito 1");
    assert!(ui.shows("Conflito tabs.rs: 1 conflito"));
    ui.click("Linha 5 de Atual");
    ui.click("Entrada no conflito 2");
    assert!(ui.shows("2 de 2 resolvidos"));
    let expected = "pub fn restaurar(pasta: &Path) -> Aba {\n    let limite = 10;\n    \
                    let aba = abrir(pasta, limite)?;\n    aba.ordenar();\n    \
                    aba.marcar_recente();\n    aba.avisar_pasta_ausente();\n    aba\n}\n";
    assert_eq!(result(&mut ui), expected);
    ui.shot("conflitos-editor");
    ui.click("Mostrar a base");
    assert!(ui.shows("Base: o que as duas tinham antes"));
    ui.shot("conflitos-base");
    ui.click("Marcar como resolvido");
    ui.wait_until("resolver o arquivo", |ui| ui.shows("tabs.rs foi resolvido."));
    assert_eq!(sandbox.read("src/tabs.rs"), expected);
    // The next one that waits comes by itself.
    ui.wait_until("abrir o seguinte", |ui| !ui.shows("Conflito tabs.rs: resolvido"));
    assert!(ui.shows("Merge parado: fix/abas em main · 2 arquivos em conflito"));
    assert!(ui.shows("Sem conflito: tabs.rs"));
}

#[test]
fn the_result_can_be_written_and_the_whole_side_taken() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    open_tabs(&mut ui);
    ui.click("Aceitar tudo de Entrada");
    assert_eq!(result(&mut ui), INCOMING);
    ui.click("Recomeçar arquivo");
    assert!(ui.shows("0 de 2 resolvidos"));
    assert_eq!(result(&mut ui), BASE);
    // What was picked goes back one by one, without touching the repository.
    ui.click("Entrada no conflito 1");
    ui.press("ctrl-z");
    assert!(ui.shows("0 de 2 resolvidos"));
    ui.click("Entrada no conflito 1");
    ui.press("alt-down");
    ui.click("Texto do resultado");
    ui.press("ctrl-end");
    ui.type_text("// fim");
    assert!(result(&mut ui).ends_with("}\n// fim"));
    assert!(ui.shows("1 de 2 resolvidos"));
}

#[test]
fn work_stops_in_the_middle_and_goes_on_later() {
    let sandbox = stopped();
    let before = sandbox.read("src/tabs.rs");
    let mut ui = open(&sandbox);
    open_tabs(&mut ui);
    ui.click("Linha 6 de Atual");
    ui.click("Voltar ao histórico");
    assert!(ui.shows("Histórico"));
    // The repository is as Git left it.
    assert_eq!(sandbox.read("src/tabs.rs"), before);
    let mut ui = ui.reopen();
    ui.click("Resolver conflitos");
    ui.wait_until("ler os conflitos", |ui| ui.shows("Conflito tabs.rs: 1 conflito"));
    ui.click("Conflito tabs.rs: 1 conflito");
    assert!(ui.shows("1 de 2 resolvidos"));
    assert!(result(&mut ui).contains("aba.guardar(limite);"));
}

#[test]
fn a_file_deleted_on_one_side_and_a_binary_are_whole_choices() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    ui.click("Resolver conflitos");
    ui.click("Conflito antigo.rs: apagado em um lado");
    assert!(ui.shows("antigo.rs foi apagado em um lado"));
    ui.shot("conflitos-apagado");
    ui.click("Apagar o arquivo");
    ui.wait_until("apagar", |ui| {
        ui.shows("Merge parado: fix/abas em main · 2 arquivos em conflito")
    });
    assert!(!sandbox.path().join("src/antigo.rs").exists());
    ui.click("Conflito icone.bin: binário");
    assert!(ui.shows("icone.bin não pode ser juntado por linhas"));
    ui.shot("conflitos-binario");
    ui.click("Versão de Entrada");
    ui.wait_until("tomar", |ui| ui.shows("Merge parado: fix/abas em main · 1 arquivo em conflito"));
    assert_eq!(fs::read(sandbox.path().join("icone.bin")).unwrap().len(), 1500);
}

#[test]
fn the_menu_of_the_file_takes_a_side() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    ui.right_click("Conflito tabs.rs");
    ui.shot("conflitos-menu");
    ui.click("Ficar com Atual");
    ui.wait_until("tomar", |ui| {
        ui.shows("Merge parado: fix/abas em main · 2 arquivos em conflito")
    });
    assert_eq!(sandbox.read("src/tabs.rs"), CURRENT);
    ui.click("Desfazer: Ficar com Atual em tabs.rs");
    ui.wait_until("desfazer", |ui| {
        ui.shows("Merge parado: fix/abas em main · 3 arquivos em conflito")
    });
}

#[test]
fn a_file_changed_by_another_program_is_not_overwritten() {
    let sandbox = stopped();
    let mut ui = open(&sandbox);
    open_tabs(&mut ui);
    ui.click("Atual no conflito 1");
    sandbox.write("src/tabs.rs", INCOMING);
    let text = "Este arquivo mudou fora do GitAtlas. O que você resolveu aqui é do anterior.";
    ui.wait_until("notar a mudança", |ui| ui.shows(text));
    ui.click("Usar o arquivo de agora");
    assert!(!ui.shows(text));
    assert_eq!(result(&mut ui), INCOMING);
}
