//! Making commits again, undoing them with others, and taking the branch back.

use gitatlas_core::vcs::{
    engine::{Engine, Entry, Reset, ResetPreview},
    git::GitError,
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{
    RepositorySession, SessionEvent,
    merge::{told, why_not},
};

impl RepositorySession {
    /// The branch that is checked out, as the messages call it.
    fn here(&self, cx: &App) -> String {
        let branch = self.view.read(cx).status().branch.clone();
        branch.unwrap_or_else(|| "A versão atual".to_owned())
    }

    /// Makes them again on what is checked out. The newest comes first.
    pub fn apply(&mut self, mut commits: Vec<String>, cx: &mut Context<Self>) {
        commits.reverse();
        let text = match commits.len() {
            1 => format!("Commit aplicado em {}.", self.here(cx)),
            _ => format!("Commits aplicados em {}.", self.here(cx)),
        };
        self.copy(text, "aplicar", move |engine| engine.cherry_pick(&commits), cx);
    }

    /// Undoes them with other commits. The newest comes first.
    pub fn revert(&mut self, commits: Vec<String>, cx: &mut Context<Self>) {
        let text = match commits.len() {
            1 => "Commit revertido.",
            _ => "Commits revertidos.",
        };
        self.copy(text.to_owned(), "reverter", move |engine| engine.revert(&commits), cx);
    }

    fn copy(
        &mut self,
        text: String,
        verb: &'static str,
        act: impl FnOnce(&Engine) -> Result<Entry, GitError> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let done = move |_: &mut Self, result, cx: &mut Context<Self>| match result {
            Ok(entry) => told(entry, text, cx),
            Err(error) => cx.emit(SessionEvent::Problem(why_not(&error, verb).into())),
        };
        self.perform(act, done, cx);
    }

    pub fn reset_preview(&self, target: String, cx: &App) -> Task<Result<ResetPreview, GitError>> {
        let engine = self.engine.clone();
        cx.background_spawn(async move { engine.reset_preview(&target) })
    }

    /// `then` gets the problem, if there is one.
    pub fn reset(
        &mut self,
        target: String,
        how: Reset,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let short = target.get(..7).unwrap_or(&target);
        let text = format!("{} voltou até {short}.", self.here(cx));
        self.perform(
            move |engine| engine.reset(&target, how),
            move |_, result, cx| match result {
                Ok(entry) => {
                    told(entry, text, cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }
}
