//! Git LFS.

use gitatlas_core::vcs::{
    engine::Engine,
    git::{GitError, Large},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, network::Online, operations::done};

impl RepositorySession {
    pub fn large_files(&self, cx: &App) -> Task<Result<Large, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.large_files() })
    }

    /// `then` gets the problem, if there is one.
    pub fn track_large(
        &mut self,
        pattern: String,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text =
            format!("{pattern} vai para o Git LFS. Inclua o .gitattributes no próximo commit.");
        self.change_large(move |engine| engine.track_large(&pattern), text, then, cx);
    }

    pub fn untrack_large(
        &mut self,
        pattern: String,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = format!(
            "{pattern} não é mais rastreado. O conteúdo volta para o Git no próximo commit \
             destes arquivos."
        );
        self.change_large(move |engine| engine.untrack_large(&pattern), text, then, cx);
    }

    fn change_large(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<gitatlas_core::vcs::engine::Entry, GitError>
        + Send
        + 'static,
        text: String,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.perform(
            act,
            move |this, result, cx| match result {
                Ok(entry) => {
                    done(text)(this, Some(entry), cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    pub fn download_large(
        &mut self,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.go_online_and(Online::DownloadLarge, then, cx);
    }

    pub fn upload_large(
        &mut self,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.go_online_and(Online::UploadLarge, then, cx);
    }
}
