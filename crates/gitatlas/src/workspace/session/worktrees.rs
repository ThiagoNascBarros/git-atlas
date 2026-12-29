//! The other folders of the repository.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::{
    engine::{Engine, Entry, NewWorktree},
    git::{GitError, Leaving, Worktree},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent};

impl RepositorySession {
    /// Apart from the rest, since each folder is read whole. A problem is one that the rest also
    /// has, and tells.
    pub fn read_worktrees(&mut self, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let all = cx.background_spawn(async move { repository.worktrees_with_changes() });
        self.reading_worktrees = cx.spawn(async move |this, cx| {
            let Ok(all) = all.await else { return };
            this.update(cx, |this, cx| {
                let references = this.view.read(cx).references().clone();
                references.update(cx, |it, cx| it.set_worktrees(all, cx));
            })
            .ok();
        });
    }

    /// The folder, and what nobody would find any more without it.
    pub fn leaving(
        &self,
        folder: PathBuf,
        cx: &App,
    ) -> Task<Result<(Worktree, Leaving), GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move {
            let mut all = repository.worktrees()?.into_iter();
            let worktree = all.find(|it| it.path == folder);
            let worktree = worktree.ok_or(GitError::WorktreeGone(folder))?;
            let leaving = repository.leaving(&worktree)?;
            Ok((worktree, leaving))
        })
    }

    /// `then` gets the problem, if there is one.
    pub fn add_worktree(
        &mut self,
        new: NewWorktree,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = format!("{} está aberta em {}.", new.branch, name_of(&new.folder));
        self.change_worktrees(move |engine| engine.add_worktree(&new), text, then, cx);
    }

    pub fn remove_worktree(
        &mut self,
        folder: PathBuf,
        known: Leaving,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = format!("A worktree {} foi removida.", name_of(&folder));
        let act = move |engine: &Engine| engine.remove_worktree(&folder, &known);
        self.change_worktrees(act, text, then, cx);
    }

    /// Only what brought a new branch has a way back.
    fn change_worktrees(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<Entry, GitError> + Send + 'static,
        text: String,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.perform(
            act,
            move |_, result, cx| match result {
                Ok(entry) => {
                    let text = text.into();
                    cx.emit(match entry.has_way_back() {
                        true => SessionEvent::Done { text, entry: entry.id },
                        false => SessionEvent::Told(text),
                    });
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }
}

fn name_of(folder: &Path) -> String {
    folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned()
}
