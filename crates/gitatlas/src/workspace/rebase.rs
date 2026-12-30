//! The question before a rebase, and arranging its commits.

use gitatlas_core::vcs::git::RebasePlan;
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::{WindowExt as _, notification::NotificationType},
};

use super::{
    Workspace,
    branches::close_or,
    session::{ArrangeAt, RepositorySession},
};
use crate::{
    theme::ui_px,
    views::{
        rebase_form::{RebaseForm, RebaseFormEvent},
        repository::menu::Origin,
        widgets::toast,
    },
};

impl Workspace {
    /// Looks at what would happen, and only then asks.
    pub(super) fn ask_rebase(
        session: Entity<RepositorySession>,
        onto: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plan = session.read(cx).rebase_plan(onto.revision.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let plan = plan.await;
            this.update_in(cx, |this, window, cx| match plan {
                Ok(plan) => Self::open_rebase(session, plan, onto, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_rebase(
        session: Entity<RepositorySession>,
        plan: RebasePlan,
        onto: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let branch = plan.branch.as_deref().unwrap_or("HEAD");
        let title = SharedString::from(format!("Rebasear {branch} sobre {}", onto.name));
        let commits = plan.commits.len();
        let form = cx.new(|_| RebaseForm::new(plan, onto.name.clone()));
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            match event {
                RebaseFormEvent::Rebase => {}
                RebaseFormEvent::Close => return window.close_dialog(cx),
                RebaseFormEvent::Arrange => {
                    window.close_dialog(cx);
                    let at = ArrangeAt::Onto(onto.clone());
                    return Self::arrange(session.clone(), at, window, cx);
                }
            }
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            session.update(cx, |it, cx| it.rebase(onto.clone(), commits, then, cx));
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            let submits = form.clone();
            dialog.w(ui_px(560., cx)).title(title.clone()).child(form.clone()).on_ok(
                move |_, _, cx| {
                    submits.update(cx, |form, cx| form.submit(cx));
                    false
                },
            )
        });
    }

    /// Opens the commits of a rebase, to be arranged.
    pub(super) fn arrange(
        session: Entity<RepositorySession>,
        at: ArrangeAt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = session.read(cx).rebase_draft(at.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let draft = draft.await;
            this.update_in(cx, |this, window, cx| match draft {
                Ok(draft) if draft.plan.commits.is_empty() => {
                    let branch = draft.plan.branch.as_deref().unwrap_or("HEAD");
                    let text = format!("{branch} não tem commits para rebasear aqui.");
                    window.push_notification(toast(NotificationType::Info, text), cx);
                }
                Ok(draft) => {
                    let name = match at {
                        ArrangeAt::Onto(onto) => onto.name,
                        ArrangeAt::From(_) => format!("commit {}", draft.base.short_hash()),
                    };
                    session.update(cx, |it, cx| it.show_arrange(draft, name, cx));
                }
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }
}
