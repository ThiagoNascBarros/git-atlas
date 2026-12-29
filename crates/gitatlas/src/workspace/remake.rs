//! The questions before commits are made again where they are: another message, one commit in place
//! of several, or two in place of one.

use std::cell::Cell;

use gitatlas_core::vcs::git::RemakePlan;
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::WindowExt as _,
};

use super::{Workspace, branches::close_or, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::message_form::{MessageForm, MessageFormEvent},
};

impl Workspace {
    /// For one commit, what it says. For several, what the one that takes their place will say.
    pub(super) fn ask_message(
        session: Entity<RepositorySession>,
        commits: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plan = session.read(cx).remake_plan(commits, cx);
        cx.spawn_in(window, async move |this, cx| {
            let plan = plan.await;
            this.update_in(cx, |this, window, cx| match plan {
                Ok(plan) => Self::open_message(session, plan, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_message(
        session: Entity<RepositorySession>,
        plan: RemakePlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = SharedString::from(match plan.commits.len() {
            1 => "Editar mensagem".to_owned(),
            number => format!("Juntar {number} commits"),
        });
        let form = cx.new(|cx| MessageForm::new(plan.clone(), window, cx));
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let MessageFormEvent::Save(message) = event.clone() else {
                return window.close_dialog(cx);
            };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            session.update(cx, |it, cx| it.remake(&plan, message, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            // Enter is for the form, that only closes once it is done.
            let dialog = dialog.w(ui_px(560., cx)).title(title.clone());
            dialog.child(form.clone()).on_ok(|_, _, _| false)
        });
    }

    /// Opens a commit, to choose what goes to each of two.
    pub(super) fn ask_split(
        session: Entity<RepositorySession>,
        commit: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = session.read(cx).split_draft(commit, cx);
        cx.spawn_in(window, async move |this, cx| {
            let draft = draft.await;
            this.update_in(cx, |this, window, cx| match draft {
                Ok(draft) => session.update(cx, |it, cx| it.show_split(draft, window, cx)),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }
}
