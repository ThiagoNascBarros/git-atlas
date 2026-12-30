//! Makes commits, and knows what to do with the ones that did not come out.

use std::thread;

use gitatlas_core::vcs::{
    engine::NewCommit,
    git::{Cancel, Changed, GitError, HookNews, HookWatcher},
};
use gpui_kit::{AppContext as _, Context, Entity};

use super::{RepositorySession, SessionEvent, report};
use crate::views::repository::commit_box::{CommitBox, CommitEvent};

/// A commit to make, and what to do after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedCommit {
    pub commit: NewCommit,
    /// It goes to the server right after.
    pub send: bool,
}

impl RepositorySession {
    pub(super) fn on_commit_event(
        &mut self,
        commit_box: Entity<CommitBox>,
        event: &CommitEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            CommitEvent::Commit { message, amend, send } => {
                let operation = &self.view.read(cx).status().operation;
                if !amend && operation.as_ref().is_some_and(|it| !it.is_paused) {
                    commit_box.update(cx, CommitBox::started);
                    return self.end_step(message.clone(), cx);
                }
                let commit =
                    NewCommit { message: message.clone(), amend: *amend, ..NewCommit::default() };
                self.commit(AskedCommit { commit, send: *send }, cx);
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
    pub fn commit(&mut self, asked: AskedCommit, cx: &mut Context<Self>) {
        let view = self.view.read(cx);
        let commit_box = view.commit_box().clone();
        let send_to = view.status().branch.clone().filter(|_| asked.send);
        let (sender, receiver) = async_channel::unbounded();
        let cancel = Cancel::default();
        // On a thread of its own, as a hook may take minutes.
        let started = thread::Builder::new().name("commit".into()).spawn({
            let (engine, commit, cancel) =
                (self.engine.clone(), asked.commit.clone(), cancel.clone());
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
                let is_done = matches!(done, Some(Ok(())));
                commit_box.update(cx, |it, cx| it.finished(is_done, cx));
                if let Some(Err(error)) = done {
                    tell(asked, error, cx);
                }
                this.refresh(Changed::everything(), cx).detach();
                if is_done {
                    cx.emit(SessionEvent::CommitSolved);
                    if let Some(branch) = send_to {
                        this.push_when_free(branch, cx);
                    }
                }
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
fn tell(asked: AskedCommit, error: GitError, cx: &mut Context<RepositorySession>) {
    match error {
        // The user asked for it.
        GitError::Cancelled => {}
        GitError::NotSigned { problem, output } => {
            cx.emit(SessionEvent::NotSigned { asked, problem, output });
        }
        GitError::HookRefused { hook, code, output } => {
            cx.emit(SessionEvent::HookRefused { asked, hook, code, output });
        }
        error => cx.emit(SessionEvent::CommitFailed(error.to_string().into())),
    }
}
