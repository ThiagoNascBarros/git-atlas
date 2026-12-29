//! The questions about Git Flow.

use std::cell::Cell;

use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::WindowExt as _,
};

use super::{
    Workspace,
    branches::{close_or, on_server},
    session::{Finish, RepositorySession},
};
use crate::{
    theme::ui_px,
    views::{
        finish_form::{FinishForm, FinishFormEvent},
        flow_names_form::{FlowNamesEvent, FlowNamesForm},
    },
};

impl Workspace {
    /// Looks at what would happen, and only then asks.
    pub(super) fn ask_finish(
        session: Entity<RepositorySession>,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plan = session.read(cx).finish_plan(branch, cx);
        cx.spawn_in(window, async move |this, cx| {
            let plan = plan.await;
            this.update_in(cx, |this, window, cx| {
                let plan = match plan {
                    Ok(plan) => plan,
                    Err(error) => return this.report(error.to_string(), cx),
                };
                let view = session.read(cx).view().read(cx);
                let references = view.references().read(cx).references();
                let there = on_server(references, &plan.branch).map(|(remote, _)| remote);
                let remote = references.main_remote().map(str::to_owned);
                let title = SharedString::from(format!("Concluir {}", plan.branch));
                let form = cx.new(|_| FinishForm::new(plan.clone(), there, remote.clone()));
                cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
                    let FinishFormEvent::Finish { delete, send } = *event else {
                        return window.close_dialog(cx);
                    };
                    let form = form.clone();
                    let then = close_or(window.window_handle(), move |problem, cx| {
                        form.update(cx, |form, cx| form.failed(problem, cx));
                    });
                    let remote = remote.clone().filter(|_| send);
                    let finish = Finish { plan: plan.clone(), delete, remote };
                    session.update(cx, |it, cx| it.finish_flow(finish, then, cx));
                })
                .detach();
                window.open_dialog(cx, move |dialog, _, cx| {
                    let submits = form.clone();
                    dialog.w(ui_px(480., cx)).title(title.clone()).child(form.clone()).on_ok(
                        move |_, _, cx| {
                            submits.update(cx, |form, cx| form.submit(cx));
                            false
                        },
                    )
                });
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn ask_flow_names(
        session: Entity<RepositorySession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = session.read(cx).view().read(cx);
        let flow = view.references().read(cx).references().flow.clone();
        let form = cx.new(|cx| FlowNamesForm::new(flow, window, cx));
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let FlowNamesEvent::Save(flow) = event.clone() else {
                return window.close_dialog(cx);
            };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            session.update(cx, |it, cx| it.set_flow(flow, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            let dialog = dialog.w(ui_px(520., cx)).title("Nomes do Git Flow");
            // Enter is for the form, that only closes once it is done.
            dialog.child(form.clone()).on_ok(|_, _, _| false)
        });
    }
}
