//! Makes commits, and knows what to do with the ones that did not come out.

use std::thread;

use gitatlas_core::vcs::{
    engine::NewCommit,
    git::{Cancel, Changed, GitError, HookNews, HookWatcher},
};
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
        let (sender, receiver) = async_channel::unbounded();
        let cancel = Cancel::default();
        // On a thread of its own, as a hook may take minutes.
        let started = thread::Builder::new().name("commit".into()).spawn({
            let (engine, commit, cancel) = (self.engine.clone(), commit.clone(), cancel.clone());
            move || {
                let news = sender.clone();
                let tell = move |it| drop(news.try_send(Message::Hook(it)));
                let watcher = HookWatcher { cancel, tell: Box::new(tell) };
                let done = engine.commit_watched(&commit, &watcher).map(|_| ());
                sender.try_send(Message::Ended(done)).ok();
            }
        });
        if let Err(error) = started {
            return report(&error.into(), cx);
        }
        self.committing = Some(cancel);
        commit_box.update(cx, CommitBox::started);
        cx.spawn(async move |this, cx| {
            let mut done = None;
            while let Ok(message) = receiver.recv().await {
                let told = this.update(cx, |this, cx| match message {
                    Message::Hook(news) => this.view.update(cx, |view, cx| match news {
                        HookNews::Started(name) => view.set_hook(Some(name), cx),
                        HookNews::Said(line) => view.hook_said(line, cx),
                        HookNews::Ended => view.set_hook(None, cx),
                    }),
                    Message::Ended(ended) => done = Some(ended),
                });
                if told.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                this.committing = None;
                this.view.update(cx, |view, cx| view.set_hook(None, cx));
                commit_box.update(cx, |it, cx| it.finished(matches!(done, Some(Ok(()))), cx));
                if let Some(Err(error)) = done {
                    tell(commit, error, cx);
                }
                this.refresh(Changed::everything(), cx).detach();
            })
            .ok();
        })
        .detach();
    }

    /// The commit is not made, and its message stays.
    pub(super) fn stop_hook(&self) {
        if let Some(cancel) = &self.committing {
            cancel.cancel();
        }
    }
}

enum Message {
    Hook(HookNews),
    Ended(Result<(), GitError>),
}

/// Why there is no commit, with the ways to go on when there are some.
fn tell(commit: NewCommit, error: GitError, cx: &mut Context<RepositorySession>) {
    match error {
        // The user asked for it.
        GitError::Cancelled => {}
        GitError::NotSigned { problem, output } => {
            cx.emit(SessionEvent::NotSigned { commit, problem, output });
        }
        GitError::HookRefused { hook, code, output } => {
            cx.emit(SessionEvent::HookRefused { commit, hook, code, output });
        }
        error => report(&error, cx),
    }
}
