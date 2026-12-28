//! What changed in a file (Atlas-008).

use std::fs;

use gitatlas_core::vcs::git::testing::Sandbox;
use gpui_kit::px;

use crate::common::Ui;

fn text(ui: &mut Ui) -> String {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| repository.read(cx).diff().read(cx).text().to_owned())
}

fn is_split(ui: &mut Ui) -> bool {
    let repository = ui.repository().unwrap();
    ui.with(|_, cx| repository.read(cx).diff().read(cx).is_split(cx))
}

const BEFORE: &str = "impl Graph {\n    fn color(&self, lane: usize) -> Hsla {\n        \
                      self.colors[lane]\n    }\n}\n";
const AFTER: &str = "impl Graph {\n    fn color(&self, lane: usize) -> Hsla {\n        \
                     // Depois da última, volta à primeira.\n        \
                     self.colors[lane % self.colors.len()]\n    }\n}\n";

fn open(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::new();
    ui.open_folder(sandbox.path());
    ui
}

#[test]
fn a_file_opens_its_lines_and_closes() {
    let sandbox = Sandbox::new();
    sandbox.commit("src/theme.rs", BEFORE, "Cores");
    sandbox.commit("src/theme.rs", AFTER, "Repete as cores");
    let mut ui = open(&sandbox);
    assert!(!ui.shows("Diferenças"));
    let graph = ui.bounds("Histórico").size.height;
    ui.click("Modificado theme.rs");
    assert!(ui.shows("Diferenças de theme.rs"));
    assert!(ui.bounds("Histórico").size.height < graph - px(200.));
    assert!(text(&mut ui).contains("+        self.colors[lane % self.colors.len()]"));
    ui.shot("diferenças-em-linha");
    ui.click("Fechar diferenças");
    assert!(!ui.shows("Diferenças"));
    assert_eq!(ui.bounds("Histórico").size.height, graph);
}

#[test]
fn side_by_side_is_remembered() {
    let sandbox = Sandbox::new();
    sandbox.commit("theme.rs", BEFORE, "Cores");
    sandbox.write("theme.rs", AFTER);
    let mut ui = open(&sandbox);
    ui.click("Modificado theme.rs");
    ui.click("Ver lado a lado");
    ui.shot("diferenças-lado-a-lado");
    let mut ui = ui.reopen();
    ui.click("Modificado theme.rs");
    assert!(is_split(&mut ui));
    ui.click("Ver em linha");
    assert!(!is_split(&mut ui));
}

#[test]
fn the_arrows_go_from_file_to_file_of_each_list() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Um");
    sandbox.commit("b.txt", "um\n", "Dois");
    sandbox.write("a.txt", "dois\n");
    sandbox.git(&["add", "."]);
    sandbox.write("a.txt", "três\n");
    sandbox.write("b.txt", "quatro\n");
    let mut ui = open(&sandbox);
    ui.click("Modificado b.txt");
    assert!(text(&mut ui).contains("+quatro"));
    ui.press("up");
    assert!(text(&mut ui).contains("-dois\n+três"));
    ui.press("down down");
    assert!(text(&mut ui).contains("-um\n+dois"));
    // Another selection in the history is another subject.
    ui.click("Commit: Dois");
    assert!(!ui.shows("Diferenças"));
}

#[test]
fn spaces_are_ignored_when_asked() {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Um");
    sandbox.write("a.txt", "  um\n");
    let mut ui = open(&sandbox);
    ui.click("Modificado a.txt");
    assert!(text(&mut ui).contains("+  um"));
    ui.click("Ignorar espaços");
    assert!(ui.shows("Só os espaços mudaram, e eles estão sendo ignorados."));
    ui.click("Mostrar espaços");
    assert!(text(&mut ui).contains("+  um"));
}

#[test]
fn images_and_binaries_have_their_own_way() {
    let sandbox = Sandbox::new();
    let picture = |color: [u8; 3]| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let image = image::RgbImage::from_pixel(120, 80, image::Rgb(color));
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    };
    let write = |name: &str, bytes: &[u8]| fs::write(sandbox.path().join(name), bytes).unwrap();
    write("foto.png", &picture([200, 80, 80]));
    write("dados.bin", &[0; 1500]);
    sandbox.git(&["add", "."]);
    sandbox.git(&["commit", "-qm", "Início"]);
    write("foto.png", &picture([80, 160, 80]));
    write("dados.bin", &[0; 2_500_000]);
    let mut ui = open(&sandbox);
    ui.click("Modificado dados.bin");
    let expected = "Arquivo binário, sem linhas para comparar. Foi de 1,5 KB para 2,5 MB.";
    assert!(ui.shows(expected), "{}", text(&mut ui));
    ui.click("Modificado foto.png");
    assert!(ui.bounds("Diferenças").size.width > px(0.));
    ui.shot("diferenças-imagem");
}
