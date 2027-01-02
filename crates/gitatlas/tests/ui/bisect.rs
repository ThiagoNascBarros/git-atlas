//! Looking for the commit that brought an error (Atlas-048).

use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

const TITLES: [&str; 8] = [
    "Abre repositórios em abas",
    "Lê a versão do Git",
    "Desenha as trilhas do grafo",
    "Busca commits pelo autor",
    "Mostra o autor na lista",
    "Guarda o tamanho dos painéis",
    "Lista as branches",
    "Cria a branch já mudando para ela",
];

/// Eight commits, from the oldest to the newest, on a branch of its own.
fn sandbox() -> (Sandbox, Vec<String>) {
    let sandbox = Sandbox::new();
    sandbox.git(&["switch", "-qc", "feature/x"]);
    let commit = |(at, title): (usize, &&str)| {
        sandbox.commit_hash("src/painel.rs", &format!("{at}\n"), title)
    };
    let hashes = TITLES.iter().enumerate().map(commit).collect();
    (sandbox, hashes)
}

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

fn row(at: usize) -> String {
    format!("Commit: {}", TITLES[at])
}

const GOOD: &str = "Aqui ainda funcionava (bom)";
const BAD: &str = "Aqui já tem o erro (ruim)";

fn mark(ui: &mut Ui, at: usize, how: &str) {
    ui.right_click(&row(at));
    ui.click(how);
}

fn question(hashes: &[String], at: usize, left: &str) -> String {
    format!("O erro aparece em {}? {left}", &hashes[at][..7])
}

#[test]
fn finds_who_brought_the_error() {
    let (sandbox, hashes) = sandbox();
    let mut ui = open(&sandbox);
    ui.right_click(&row(7));
    ui.shot("bisect-menu");
    ui.click(BAD);
    let missing = "Falta um commit em que ainda funcionava. Marque no grafo com o botão direito.";
    ui.wait_until("what is missing", |ui| ui.shows(missing));
    assert!(ui.shows("Marcado como ruim: o erro já está aqui"));
    mark(&mut ui, 0, GOOD);
    let first = question(&hashes, 3, "Faltam 3 commits, cerca de 2 testes.");
    ui.wait_until("the first test", |ui| ui.shows(&first));
    // What is on the right is what is being tested.
    ui.wait_until("the note", |ui| {
        ui.shows(TITLES[3])
            && ui.shows("Os arquivos estão como neste commit. Teste e diga se o erro aparece.")
    });
    assert!(ui.shows(&format!("Branch atual: bisect em {}", &hashes[3][..7])));
    assert!(ui.shows("Saiu de feature/x"));
    ui.shot("bisect");
    ui.click("Bom");
    let second = question(&hashes, 5, "Falta 1 commit, cerca de 1 teste.");
    ui.wait_until("the second test", |ui| ui.shows(&second));
    ui.click("Ruim");
    let last = question(&hashes, 4, "Este é o último teste.");
    ui.wait_until("the last test", |ui| ui.shows(&last));
    ui.click("Bom");
    let found = format!("{} trouxe o erro. Guarda o tamanho dos painéis, de Ana.", &hashes[5][..7]);
    ui.wait_until("the culprit", |ui| ui.shows(&found));
    assert!(ui.shows("Este commit trouxe o erro"));
    ui.wait_until("its details", |ui| ui.shows(TITLES[5]));
    ui.shot("bisect-fim");
    ui.click("Encerrar e voltar para feature/x");
    ui.wait_until("the end", |ui| ui.shows("Branch atual: feature/x") && !ui.shows(&found));
    assert_eq!(sandbox.git(&["symbolic-ref", "--short", "HEAD"]).trim(), "feature/x");
    assert_eq!(sandbox.read("src/painel.rs"), "7\n");
    assert!(!ui.shows("Este commit trouxe o erro"));
}

#[test]
fn starts_from_the_tools_and_can_go_back() {
    let (sandbox, hashes) = sandbox();
    let mut ui = open(&sandbox);
    ui.click("Ferramentas");
    ui.click("Procurar o commit com erro");
    let start = question(&hashes, 7, "Marque também, no grafo, um commit de antes do erro.");
    ui.wait_until("the start", |ui| ui.shows(&start));
    ui.shot("bisect-inicio");
    ui.click("Ruim");
    let missing = "Falta um commit em que ainda funcionava. Marque no grafo com o botão direito.";
    ui.wait_until("what is missing", |ui| ui.shows(missing));
    // A wrong mark goes back as anything else.
    ui.press("ctrl-z");
    ui.wait_until("the start again", |ui| ui.shows(&start));
    ui.click("Encerrar");
    ui.wait_until("the end", |ui| !ui.shows(&start));
    assert!(sandbox.git(&["for-each-ref", "refs/bisect"]).is_empty());
}

#[test]
fn skipping_may_leave_a_doubt() {
    let (sandbox, hashes) = sandbox();
    sandbox.git(&["bisect", "start", &hashes[2], &hashes[0]]);
    let mut ui = open(&sandbox);
    let question = question(&hashes, 1, "Este é o último teste.");
    ui.wait_until("what someone else started", |ui| ui.shows(&question));
    ui.click("Pular");
    let doubt = "O erro veio de um destes 2 commits: os pulados não deixam saber qual.";
    ui.wait_until("the doubt", |ui| ui.shows(doubt));
    assert!(ui.shows("Pulado: não deu para testar"));
    ui.click("Encerrar e voltar para feature/x");
    ui.wait_until("the end", |ui| !ui.shows(doubt));
}

#[test]
fn asks_about_changes_in_the_way() {
    let (sandbox, hashes) = sandbox();
    let mut ui = open(&sandbox);
    mark(&mut ui, 7, BAD);
    ui.wait_until("the mark", |ui| ui.shows("Marcado como ruim: o erro já está aqui"));
    sandbox.write("src/painel.rs", "meu\n");
    mark(&mut ui, 0, GOOD);
    ui.wait_until("the question", |ui| ui.shows("Mudar assim"));
    ui.shot("bisect-alteracoes");
    ui.click("Mudar assim");
    let first = question(&hashes, 3, "Faltam 3 commits, cerca de 2 testes.");
    ui.wait_until("the first test", |ui| ui.shows(&first));
    assert!(sandbox.git(&["stash", "list"]).contains("Antes de marcar"));
    assert_eq!(sandbox.read("src/painel.rs"), "3\n");
}

#[test]
fn a_good_one_after_the_bad_one_is_refused() {
    let (sandbox, _) = sandbox();
    let mut ui = open(&sandbox);
    mark(&mut ui, 3, BAD);
    ui.wait_until("the mark", |ui| ui.shows("Marcado como ruim: o erro já está aqui"));
    // Also from the keyboard, with the row that is selected.
    ui.click(&row(5));
    ui.press("b");
    ui.wait_until("the reason", |ui| {
        ui.shows(
            "O commit bom precisa vir antes do ruim. Se uma das marcas foi engano, desfaça e \
             marque de novo.",
        )
    });
    ui.click(&row(1));
    ui.press("b");
    ui.wait_until("the test", |ui| ui.shows("Marcado como bom: aqui ainda funcionava"));
}
