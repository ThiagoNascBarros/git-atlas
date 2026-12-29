//! Going on with what stopped halfway, no matter who started it.

use gitatlas_core::vcs::{
    engine::{Engine, Entry},
    git::{GitError, OperationKind, RebasePlan},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent, report};
use crate::views::repository::menu::Origin;

impl RepositorySession {
    /// The operation that is halfway, and the branch that it is about.
    pub fn halfway(&self, cx: &App) -> Option<(OperationKind, String)> {
        let status = self.view.read(cx).status();
        let operation = status.operation.as_ref()?;
        let branch = operation.branch.clone().or_else(|| status.branch.clone());
        Some((operation.kind, branch.unwrap_or_else(|| "O repositório".to_owned())))
    }

    /// Goes on, with the message that is in the box of the commit.
    pub(super) fn continue_operation(&mut self, cx: &mut Context<Self>) {
        let commit_box = self.view.read(cx).commit_box().clone();
        // While it is paused, the box is for commits of the user.
        if !commit_box.update(cx, |it, cx| it.end_step(cx)) {
            self.step(|engine| engine.continue_operation(None), |_, _, _| {}, cx);
        }
    }

    pub(super) fn end_step(&mut self, message: String, cx: &mut Context<Self>) {
        let commit_box = self.view.read(cx).commit_box().clone();
        self.step(
            move |engine| engine.continue_operation(Some(&message)),
            move |_, is_done, cx| commit_box.update(cx, |it, cx| it.finished(is_done, cx)),
            cx,
        );
    }

    pub(super) fn skip_step(&mut self, cx: &mut Context<Self>) {
        self.step(Engine::skip_step, |_, _, _| {}, cx);
    }

    /// `then` gets the problem, if there is one.
    pub fn abort_operation(
        &mut self,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let name = self.halfway(cx).map_or("", |(kind, _)| kind.name());
        self.set_working(true, cx);
        self.perform(
            Engine::cancel_operation,
            move |this, done, cx| {
                this.set_working(false, cx);
                if done.is_ok() {
                    this.leave_conflicts(cx);
                    cx.emit(SessionEvent::Told(format!("O {name} foi abortado.").into()));
                }
                then(done.err().map(|error| error.to_string()), cx);
            },
            cx,
        );
    }

    fn set_working(&self, is_working: bool, cx: &mut Context<Self>) {
        self.view.update(cx, |it, cx| it.set_working(is_working, cx));
    }

    fn step(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<Entry, GitError> + Send + 'static,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let name = self.halfway(cx).map_or("", |(kind, _)| kind.name());
        self.set_working(true, cx);
        self.perform(
            act,
            move |this, done, cx| {
                this.set_working(false, cx);
                then(this, done.is_ok(), cx);
                match done {
                    Ok(entry) => this.stepped(format!("O {name} foi concluído."), entry, cx),
                    Err(error) => report(&error, cx),
                }
            },
            cx,
        );
    }

    /// What `onto` would do to what is checked out.
    pub fn rebase_plan(&self, onto: String, cx: &App) -> Task<Result<RebasePlan, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.rebase_plan(&onto) })
    }

    /// `then` gets the problem, if there is one.
    pub fn rebase(
        &mut self,
        onto: Origin,
        commits: usize,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = match commits {
            0 => format!("A branch avançou até {}.", onto.name),
            1 => format!("1 commit refeito sobre {}.", onto.name),
            _ => format!("{commits} commits refeitos sobre {}.", onto.name),
        };
        self.perform(
            move |engine| engine.rebase(&onto.revision, &onto.name),
            move |this, done, cx| match done {
                Ok(entry) => {
                    this.stepped(text, entry, cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    /// Something that may stop went on. If it stopped at a conflict, the strip tells.
    fn stepped(&mut self, text: String, entry: Entry, cx: &mut Context<Self>) {
        if let Some(notice) = entry.notice {
            cx.emit(SessionEvent::Problem(notice.into()));
        }
        if entry.is_halfway {
            return;
        }
        self.leave_conflicts(cx);
        let text = text.into();
        cx.emit(match entry.can_undo {
            true => SessionEvent::Done { text, entry: entry.id },
            false => SessionEvent::Told(text),
        });
    }
}
