//! The start screen: recent repositories and opening another one.

use std::path::{Path, PathBuf};

use gitatlas_core::{
    config::RecentStore,
    vcs::git::{Git, GitError, GitVersion, Repository, Status},
};
use gpui_kit::{AppContext as _, Context, Entity, PathPromptOptions, SharedString, Window};
use jiff::Timestamp;

use super::{Screen, Workspace};
use crate::views::{
    repository::RepositoryView,
    start::{Situation, StartEvent, StartView},
};

/// What was read of a repository to show it.
struct Opened {
    repository: Repository,
    status: Status,
}

fn open(git: &Git, path: &Path) -> Result<Opened, String> {
    let name = path.display();
    if !path.exists() {
        return Err(format!("{name} não existe."));
    }
    // A file inside a repository also says which one it is.
    let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    match Repository::find(git, folder) {
        Ok(Some(repository)) => match repository.status() {
            Ok(status) => Ok(Opened { repository, status }),
            Err(error) => Err(error.to_string()),
        },
        Ok(None) => Err(format!("{name} não é um repositório Git.")),
        Err(error) => Err(error.to_string()),
    }
}

/// Only a problem when there is no Git to work with.
fn problem_with(version: &Result<GitVersion, GitError>) -> Option<SharedString> {
    match version {
        Ok(_) => None,
        Err(GitError::NotFound) => {
            Some("Git não encontrado: instale o Git para usar o GitAtlas".into())
        }
        Err(_) => Some("O Git instalado não respondeu como esperado".into()),
    }
}

impl Workspace {
    pub(super) fn on_start(
        &mut self,
        _: &Entity<StartView>,
        event: &StartEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.clone() {
            StartEvent::OpenFolder => self.choose_folder(window, cx),
            StartEvent::Open(path) => self.open(path, window, cx),
            StartEvent::SetPinned(path, pinned) => {
                self.change_recents(move |recents| recents.set_pinned(&path, pinned), cx);
            }
            StartEvent::Remove(path) => {
                self.change_recents(move |recents| recents.remove(&path), cx);
            }
        }
    }

    pub(super) fn check_git(&mut self, cx: &mut Context<Self>) {
        let git = self.git.clone();
        let version = cx.background_spawn(async move { git.version() });
        cx.spawn(async move |this, cx| {
            let version = version.await;
            this.update(cx, |this, cx| {
                let problem = problem_with(&version);
                this.start.update(cx, |start, cx| start.set_problem(problem, cx));
                this.git_version = version.ok();
                this.update_read_only(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Abrir repositório".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let paths = match paths.await {
                Ok(Ok(paths)) => paths,
                Ok(Err(error)) => {
                    let problem = format!("Não foi possível escolher uma pasta: {error}");
                    this.update(cx, |this, cx| this.report(problem, cx)).ok();
                    return;
                }
                Err(_) => return,
            };
            if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                this.update_in(cx, |this, window, cx| this.open(path, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Opens the repository a folder is in.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let git = self.git.clone();
        let opened = cx.background_spawn(async move { open(&git, &path) });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            this.update_in(cx, |this, window, cx| match opened {
                Ok(opened) => this.show_opened(opened, window, cx),
                Err(problem) => this.report(problem, cx),
            })
            .ok();
        });
    }

    fn show_opened(&mut self, opened: Opened, window: &mut Window, cx: &mut Context<Self>) {
        let Opened { repository, status } = opened;
        let root = repository.root().to_path_buf();
        let view = cx.new(|cx| RepositoryView::new(repository, status, self.layout, cx));
        self.watching = Some(cx.subscribe_in(&view, window, Self::on_repository));
        self.screen = Screen::Repository(view);
        self.update_read_only(cx);
        self.change_recents(move |recents| recents.touch(&root, Timestamp::now()), cx);
        cx.notify();
    }

    fn change_recents(
        &mut self,
        change: impl FnOnce(&RecentStore) -> std::io::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let recents = self.recents.clone();
        self.save(move || change(&recents), cx);
        self.read_recents(cx);
    }

    /// Reads the list once the pending writes are done, and then how each repository is.
    pub(super) fn read_recents(&mut self, cx: &mut Context<Self>) {
        let (recents, git) = (self.recents.clone(), self.git.clone());
        let list = self.after_saving(move || recents.list().unwrap_or_default(), cx);
        self.reading_recents = cx.spawn(async move |this, cx| {
            let entries = list.await;
            let paths: Vec<_> = entries.iter().map(|entry| entry.path.clone()).collect();
            let Ok(start) = this.read_with(cx, |this, _| this.start.clone()) else { return };
            start.update(cx, |start, cx| start.set_entries(entries, cx));
            // One at a time: the list may have dozens, and none of them is urgent.
            for path in paths {
                let (git, folder) = (git.clone(), path.clone());
                let situation = cx.background_spawn(async move {
                    match open(&git, &folder) {
                        Ok(opened) => Situation::of(&opened.status),
                        Err(_) => Situation::missing(),
                    }
                });
                let situation = situation.await;
                start.update(cx, |start, cx| start.set_situation(&path, situation, cx));
            }
        });
    }
}
