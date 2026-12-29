//! Joining a branch with another.

use gitatlas_core::vcs::{
    engine::{Joining, MergeWay, Place},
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
                    // The strip over the panels tells what is left to do.
                    Ok(entry) if !entry.can_undo => {
                        let notice = entry.notice.map(|it| SessionEvent::Problem(it.into()));
                        notice.into_iter().for_each(|it| cx.emit(it));
                        None
                    }
                    Ok(entry) => {
                        cx.emit(SessionEvent::Done { text: text.into(), entry: entry.id });
                        None
                    }
                    Err(error @ GitError::ChangesInTheWay(_)) => Some(format!(
                        "{error} Faça um commit, guarde em um stash ou descarte antes de mesclar."
                    )),
                    Err(error) => Some(error.to_string()),
                };
                then(problem, cx);
            },
            cx,
        );
    }
}
