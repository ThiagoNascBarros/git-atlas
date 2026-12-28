//! Who made each commit, at a glance (Atlas-012).

use gitatlas::views::avatar::{Avatars, initial};
use gitatlas_core::vcs::git::testing::Sandbox;

use crate::common::Ui;

/// SHA-256 of `ana@example.com`, who makes the commits of the tests.
const ANA: &str = "8e43ca37701228e74983efdbd0cff5c16b3b1e5d4e29a7c05626d4d25a018e11";

fn photo(ui: &mut Ui) -> bool {
    ui.with(|_, cx| cx.global::<Avatars>().photo("ana@example.com").is_some())
}

fn people() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.commit("a.txt", "um\n", "Escreve a constituição do projeto");
    for (name, email) in [("Bruno", "bruno@example.com"), ("Thiago", "t@example.com")] {
        sandbox.git(&["config", "user.name", name]);
        sandbox.git(&["config", "user.email", email]);
        sandbox.commit("a.txt", &format!("{name}\n"), &format!("Trabalho de {name}"));
    }
    sandbox
}

#[test]
fn photos_need_permission_and_come_from_the_disk() {
    let sandbox = people();
    let mut ui = Ui::new();
    let folder = ui.dirs.photos_folder();
    std::fs::create_dir_all(&folder).unwrap();
    // Nobody has a photo but Ana, so nothing goes to the network.
    for email in [
        "2dcfeb08714aad9f9651dd6aa245dd07aabdf27d0ae9c84fc867ac29093531a6",
        "51b74fd2262cfabb47de57b2cbf6f0e8be5912a8df687f7ab65476cf0129525b",
    ] {
        std::fs::write(folder.join(email), "").unwrap();
    }
    std::fs::write(folder.join(ANA), include_bytes!("../../assets/icon.png")).unwrap();
    ui.open_folder(sandbox.path());
    ui.click("Commit: Escreve a constituição do projeto");
    assert!(!photo(&mut ui));
    ui.shot("avatares");

    ui.press("ctrl-,");
    ui.click("Fotos dos autores");
    ui.shot("configurações-fotos");
    ui.click("Voltar");
    ui.wait_until("a foto chegar", photo);
    ui.shot("avatares-fotos");

    ui.press("ctrl-,");
    ui.click("Fotos dos autores");
    ui.click("Voltar");
    assert!(!photo(&mut ui));
}

#[test]
fn the_initial_is_the_first_letter_of_the_name() {
    assert_eq!(initial("élida"), "É");
    assert_eq!(initial("  42 [bot]"), "4");
    assert_eq!(initial(""), "?");
}
