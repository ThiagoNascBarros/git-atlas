//! Git LFS (Atlas-044).

use std::fs;

use gitatlas_core::vcs::git::{
    Git,
    testing::{Sandbox, script},
};

use crate::common::Ui;

const TITLE: &str = "Arquivos grandes (Git LFS)";
const EMPTY: &str = "Nenhum arquivo vai para o Git LFS ainda.";
const RULE: &str = "*.psd filter=lfs diff=lfs merge=lfs -text\n";

/// With `capa.psd` in Git LFS, sent to a server.
fn sent() -> (Sandbox, tempfile::TempDir) {
    let sandbox = Sandbox::new().with_large_files();
    sandbox.commit(".gitattributes", RULE, "Rastreia as imagens");
    sandbox.commit("capa.psd", &"x".repeat(212_000), "Capa");
    let server = sandbox.with_server();
    sandbox.git(&["push", "-q", "--no-verify", "origin", "main"]);
    use_address(&sandbox, &server);
    (sandbox, server)
}

fn use_address(sandbox: &Sandbox, server: &tempfile::TempDir) {
    let address = format!("file://{}", server.path().display());
    sandbox.git(&["remote", "set-url", "origin", &address]);
}

fn ask(ui: &mut Ui) {
    ui.click("Ferramentas");
    ui.click(TITLE);
    ui.wait_until("the dialog", |ui| ui.shows("Concluir"));
}

#[test]
fn chooses_what_goes_to_git_lfs() {
    let (mut ui, sandbox) = Ui::with_repository();
    ask(&mut ui);
    assert!(ui.shows(EMPTY));
    ui.fill("large-pattern", "*.psd");
    ui.press("enter");
    ui.wait_until("the new one", |ui| ui.shows("*.psd, nenhum arquivo"));
    assert_eq!(sandbox.read(".gitattributes"), RULE);
    ui.fill("large-pattern", "*.psd");
    ui.click("Rastrear");
    ui.wait_until("why not", |ui| ui.shows("*.psd já é rastreado pelo Git LFS."));
    ui.fill("large-pattern", "!*.psd");
    ui.press("enter");
    let negated = "!*.psd não serve, porque o Git não aceita \"!\" no começo. Escreva só o que vai \
                   para o Git LFS, como *.psd.";
    ui.wait_until("why not", |ui| ui.shows(negated));
    ui.click("Parar de rastrear *.psd");
    ui.wait_until("none", |ui| ui.shows(EMPTY));
    ui.click("Concluir");
    assert!(!ui.shows("Concluir"));
    ui.press("ctrl-z");
    ui.wait_until("the way back", |_| sandbox.read(".gitattributes") == RULE);
}

#[test]
fn sends_and_brings_the_content() {
    let (sandbox, server) = sent();
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ask(&mut ui);
    assert!(ui.shows("*.psd, 1 arquivo, 212 KB"));
    ui.click("Enviar arquivos grandes");
    ui.wait_until("the end", |ui| ui.shows("O origin tem todos os arquivos grandes de main."));
    assert!(server.path().join("lfs/objects").exists());

    let other = Sandbox::colleague(server.path());
    use_address(&other, &server);
    let mut ui = Ui::new();
    ui.open_folder(other.path());
    ask(&mut ui);
    let missing = "1 arquivo ainda não foi baixado, 212 KB";
    assert!(ui.shows(missing));
    ui.shot("arquivos-grandes");
    ui.click("Baixar arquivos grandes");
    ui.wait_until("the content", |ui| !ui.shows(missing));
    assert_eq!(other.read("capa.psd").len(), 212_000);
    assert!(ui.shows("Os arquivos grandes estão neste computador."));
}

#[test]
fn tells_how_it_is_going_and_stops() {
    let (sandbox, server) = sent();
    let other = Sandbox::colleague(server.path());
    use_address(&other, &server);
    let folder = tempfile::tempdir().unwrap();
    let git = folder.path().join("git-lento");
    script(
        &git,
        "case \"$*\" in *'lfs pull') printf 'Downloading LFS objects:  42%% (2/5), 126 MB | 3 \
         MB/s\\r'; exec sleep 100;; esac\nexec git \"$@\"",
    );
    let mut ui = Ui::open(tempfile::tempdir().unwrap(), Git::new(git), 1440.);
    ui.open_folder(other.path());
    ask(&mut ui);
    ui.click("Baixar arquivos grandes");
    ui.wait_until("how it is going", |ui| ui.shows("Baixando 2 de 5, 126 MB"));
    ui.shot("arquivos-grandes-baixando");
    ui.click("Cancelar");
    ui.wait_until("the end", |ui| !ui.shows("Baixando 2 de 5, 126 MB"));
    assert!(ui.shows("Concluir") && !ui.shows("form-problem"));
    drop(sandbox);
}

#[test]
fn tells_that_the_program_is_missing() {
    let sandbox = Sandbox::new();
    sandbox.commit(".gitattributes", RULE, "Rastreia as imagens");
    let folder = tempfile::tempdir().unwrap();
    let git = folder.path().join("git-sem-lfs");
    script(&git, "case \"$*\" in *' lfs '*) exit 1;; esac\nexec git \"$@\"");
    let mut ui = Ui::open(tempfile::tempdir().unwrap(), Git::new(git), 1440.);
    ui.open_folder(sandbox.path());
    ask(&mut ui);
    let missing = "O Git LFS não está instalado neste computador. Instale o pacote git-lfs para \
                   usar estes arquivos.";
    assert!(ui.shows(missing) && ui.shows("*.psd, nenhum arquivo"));
    ui.shot("arquivos-grandes-sem-programa");
    ui.fill("large-pattern", "*.zip");
    ui.press("enter");
    ui.settle();
    assert_eq!(fs::read_to_string(sandbox.path().join(".gitattributes")).unwrap(), RULE);
}
