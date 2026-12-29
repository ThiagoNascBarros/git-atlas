//! Makes commits, and knows what to do with the ones that did not come out.

use gitatlas_core::vcs::{engine::NewCommit, git::GitError};
use gpui_kit::{AppContext as _, Context, Entity};

use super::{RepositorySession, SessionEvent, report};
use crate::views::repository::commit_box::{CommitBox, CommitEvent};

impl RepositorySession {
    pub(super) fn on_commit_event(
        &mut self,
        commit_box: Entity<CommitBox>,
        event: &CommitEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            CommitEvent::Commit { message, amend } => {
                let commit =
                    NewCommit { message: message.clone(), amend: *amend, ..NewCommit::default() };
                self.commit(commit, cx);
            }
            // For who has the window.
            CommitEvent::Templates => {}
            CommitEvent::ReadLast => {
                let repository = self.repository.clone();
                let last = cx.background_spawn(async move { repository.last_message() });
                cx.spawn(async move |_, cx| {
                    if let Ok(last) = last.await {
                        commit_box.update(cx, |it, cx| it.set_last(&last, cx));
                    }
                })
                .detach();
            }
        }
    }

    /// The message stays in the fields until there is a commit with it.
    pub fn commit(&mut self, commit: NewCommit, cx: &mut Context<Self>) {
        let commit_box = self.view.read(cx).commit_box().clone();
        commit_box.update(cx, CommitBox::started);
        let same = commit.clone();
        self.perform(
            move |engine| engine.commit_with(&commit),
            move |_, done, cx| {
                commit_box.update(cx, |it, cx| it.finished(done.is_ok(), cx));
                match done {
                    Ok(_) => {}
                    Err(GitError::NotSigned { problem, output }) => {
                        cx.emit(SessionEvent::NotSigned { commit: same, problem, output });
                    }
                    Err(error) => report(&error, cx),
                }
            },
            cx,
        );
    }
}
