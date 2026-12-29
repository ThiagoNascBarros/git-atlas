//! Joining a branch with another.

use gitatlas_core::vcs::{
    engine::{Entry, Joining, MergeWay, Place},
    git::{GitError, MergePreview},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent};

fn joined(joining: &Joining) -> String {
    let (from, into) = (joining.from.full_name(), &joining.into);
    match joining.way {
        MergeWay::Commit => format!("{from} foi mesclada em {into}."),
        MergeWay::Squash => format!("{from} virou um commit só em {into}."),
        MergeWay::OnlyForward => format!("{into} avançou até {from}."),
    }
}

/// What may have stopped halfway. `text` is for when it did not.
pub(super) fn told(entry: Entry, text: String, cx: &mut Context<RepositorySession>) {
    match (entry.can_undo, entry.notice) {
        (true, notice) => {
            let text = [Some(text), notice].into_iter().flatten().collect::<Vec<_>>().join(" ");
            cx.emit(SessionEvent::Done { text: text.into(), entry: entry.id });
        }
        (false, Some(notice)) => cx.emit(SessionEvent::Problem(notice.into())),
        // The strip over the panels tells what is left to do.
        (false, None) => {}
    }
}

pub(super) fn why_not(error: &GitError, verb: &str) -> String {
    match error {
        GitError::ChangesInTheWay(_) => {
            format!("{error} Faça um commit, guarde em um stash ou descarte antes de {verb}.")
        }
        error => error.to_string(),
    }
}

impl RepositorySession {
    pub fn merge_preview(
        &self,
        from: &Place,
        into: &str,
        cx: &App,
    ) -> Task<Result<MergePreview, GitError>> {
        let repository = self.repository.clone();
        let (from, into) = (from.reference(), format!("refs/heads/{into}"));
        cx.background_spawn(async move { repository.merge_preview(&into, &from) })
    }

    /// `then` gets the problem, if there is one. Stopping with conflicts is not one.
    pub fn merge(
        &mut self,
        joining: Joining,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = joined(&joining);
        self.perform(
            move |engine| engine.merge(&joining),
            move |_, result, cx| {
                let problem = match result {
                    Ok(entry) => {
                        told(entry, text, cx);
                        None
                    }
                    Err(error) => Some(why_not(&error, "mesclar")),
                };
                then(problem, cx);
            },
            cx,
        );
    }
}
