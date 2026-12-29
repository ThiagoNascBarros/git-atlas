//! Looking for news in the servers from time to time, without anyone asking and without asking anyone.

use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
};

use gitatlas_core::{
    config::AutoFetch,
    vcs::git::{Cancel, Changed, GitError, Network},
};
use gpui_kit::{Context, Task};
use jiff::Timestamp;

use super::{RepositorySession, network::Running};

#[derive(Default)]
pub(super) struct AutoFetching {
    every: Option<AutoFetch>,
    running: Option<Running>,
    listening: Option<Task<()>>,
    /// The last one that failed.
    failed: Option<Timestamp>,
    /// The server refused it. Going on could lock the account of the user.
    is_refused: bool,
    /// Held while one of them runs.
    line: Arc<Mutex<()>>,
}

/// Trying again changes nothing: someone has to do something.
fn is_refusal(error: &GitError) -> bool {
    matches!(
        error,
        GitError::AccessDenied
            | GitError::RepositoryMissing
            | GitError::ServerUnknown
            | GitError::ServerChanged
    )
}

impl RepositorySession {
    pub fn set_auto_fetch(&mut self, every: AutoFetch, cx: &mut Context<Self>) {
        if self.auto_fetching.every.replace(every) == Some(every) {
            return;
        }
        self.trust_server_again(cx);
        match every.age() {
            Some(_) => self.fetch_if_due(cx),
            None => self.auto_fetching.running = None,
        }
    }

    /// What the user asks for goes first. What this gives waits, away from the window, for the one
    /// that was stopped to clean up.
    pub(super) fn stop_auto_fetch(&mut self) -> impl FnOnce() + Send + use<> {
        self.auto_fetching.running = None;
        let line = self.auto_fetching.line.clone();
        move || drop(line.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The server took something from the user, so it may also take this.
    pub fn trust_server_again(&mut self, cx: &mut Context<Self>) {
        (self.auto_fetching.is_refused, self.auto_fetching.failed) = (false, None);
        self.view.update(cx, |view, cx| view.set_auto_fetch_problem(None, cx));
    }

    pub(super) fn fetch_if_due(&mut self, cx: &mut Context<Self>) {
        let auto = &self.auto_fetching;
        let Some(age) = auto.every.and_then(AutoFetch::age) else { return };
        let has_failed = auto
            .failed
            .is_some_and(|failed| Timestamp::now().duration_since(failed).unsigned_abs() < age);
        if self.running.is_some() || auto.running.is_some() || auto.is_refused || has_failed {
            return;
        }
        let cancel = Cancel::default();
        let (engine, line) = (self.engine.clone(), auto.line.clone());
        let (sender, receiver) = async_channel::bounded(1);
        // Without anyone to ask, what needs another password fails.
        let askpass = self.asker.quiet_askpass();
        let started = thread::Builder::new().name("auto-fetch".into()).spawn({
            let cancel = cancel.clone();
            move || {
                let mut network = Network::new(cancel, |_| {});
                network.askpass = askpass;
                let done = {
                    let _line = line.lock().unwrap_or_else(PoisonError::into_inner);
                    engine.fetch_quietly(&network, age)
                };
                sender.try_send(done).ok();
            }
        });
        if started.is_err() {
            return;
        }
        self.auto_fetching.running = Some(Running::new(cancel));
        self.auto_fetching.listening = Some(cx.spawn(async move |this, cx| {
            let Ok(done) = receiver.recv().await else { return };
            this.update(cx, |this, cx| this.auto_fetched(done, cx)).ok();
        }));
    }

    fn auto_fetched(&mut self, done: Result<bool, GitError>, cx: &mut Context<Self>) {
        self.auto_fetching.running = None;
        let problem = match done {
            Ok(false) | Err(GitError::Cancelled) => return,
            Ok(true) => {
                self.auto_fetching.failed = None;
                self.refresh(Changed::everything(), cx).detach();
                None
            }
            Err(error) => {
                self.auto_fetching.failed = Some(Timestamp::now());
                self.auto_fetching.is_refused = is_refusal(&error);
                Some(match self.auto_fetching.is_refused {
                    true => format!("A busca automática parou: {error}"),
                    false => format!("A última busca automática falhou: {error}"),
                })
            }
        };
        self.view.update(cx, |view, cx| view.set_auto_fetch_problem(problem, cx));
    }
}
