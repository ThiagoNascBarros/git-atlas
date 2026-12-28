//! Start screen (GITATLAS-001).

mod common;

use common::Ui;
use gitatlas::views::start::GitStatus;
use gitatlas_core::vcs::git::Git;

fn status(ui: &mut Ui) -> GitStatus {
    let workspace = ui.workspace.clone();
    ui.with(|_, cx| workspace.read(cx).start().read(cx).git())
}

#[test]
fn opens_and_finds_the_installed_git() {
    let mut ui = Ui::open(Git::default());
    let version = Git::default().version().unwrap();
    assert_eq!(status(&mut ui), GitStatus::Ready(version));
    ui.shot("inicio");
}

#[test]
fn says_when_git_is_missing() {
    let mut ui = Ui::open(Git::new("/nowhere/git"));
    assert_eq!(status(&mut ui), GitStatus::Missing);
    ui.shot("sem-git");
}
