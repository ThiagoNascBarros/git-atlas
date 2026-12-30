//! Asking before taking commits out of a server.

use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, Window, component::WindowExt as _,
};

use super::{Workspace, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::force_push::{ForcePushEvent, ForcePushView},
};

impl Workspace {
    pub(super) fn ask_force_push(
        &mut self,
        session: Entity<RepositorySession>,
        branch: String,
        remote: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lost = session.read(cx).only_on_server(branch.clone(), cx);
        let there = format!("{remote}/{branch}");
        cx.spawn_in(window, async move |this, cx| {
            let lost = lost.await;
            this.update_in(cx, |this, window, cx| {
                let lost = match lost {
                    Ok(lost) => lost,
                    Err(error) => return this.report(error.to_string(), cx),
                };
                let (tip, title) = (lost.tip.clone(), format!("Forçar o envio de {branch}?"));
                let view = cx.new(|_| ForcePushView::new(branch.clone(), there, lost));
                cx.subscribe_in(&view, window, move |_, _, event, window, cx| {
                    if *event == ForcePushEvent::Force {
                        let (branch, tip) = (branch.clone(), tip.clone());
                        session.update(cx, |it, cx| it.force_push(branch, tip, cx));
                    }
                    window.close_dialog(cx);
                })
                .detach();
                window.open_dialog(cx, move |dialog, _, cx| {
                    dialog.w(ui_px(480., cx)).title(title.clone()).child(view.clone())
                });
            })
            .ok();
        })
        .detach();
    }
}
