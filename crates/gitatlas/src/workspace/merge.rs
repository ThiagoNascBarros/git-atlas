//! The question before a branch is joined with another.

use gitatlas_core::vcs::{
    engine::{Joining, Place},
    git::MergePreview,
};
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, Pixels, Point, SharedString, Window,
    component::{WindowExt as _, notification::NotificationType},
};

use super::{Workspace, branches::close_or, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::{
        merge_form::{MergeForm, MergeFormEvent},
        repository::menu::{Menu, dropped},
        widgets::toast,
    },
};

impl Workspace {
    /// Looks at what would happen, and only then asks.
    pub(super) fn ask_merge(
        session: Entity<RepositorySession>,
        from: Place,
        into: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Self::look_at_merge(session, from, into, window, cx, Self::open_merge);
    }

    /// The same, for a branch that was let go over another.
    pub(super) fn ask_dropped(
        session: Entity<RepositorySession>,
        from: Place,
        into: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = move |session: Entity<RepositorySession>,
                         from: Place,
                         into: String,
                         preview: MergePreview,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
            let title = Some(format!("{} sobre {into}", from.full_name()));
            let view = session.read(cx).view().clone();
            let current = view.read(cx).status().branch.as_deref();
            let groups = dropped(&from, &into, current, &preview);
            let menu = Menu { title, groups, at, keys: false };
            view.update(cx, |view, cx| view.open_menu(menu, window, cx));
        };
        Self::look_at_merge(session, from, into, window, cx, open);
    }

    fn look_at_merge(
        session: Entity<RepositorySession>,
        from: Place,
        into: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(
            Entity<RepositorySession>,
            Place,
            String,
            MergePreview,
            &mut Window,
            &mut Context<Self>,
        ) + 'static,
    ) {
        let preview = session.read(cx).merge_preview(&from, &into, cx);
        cx.spawn_in(window, async move |this, cx| {
            let preview = preview.await;
            this.update_in(cx, |this, window, cx| match preview {
                Ok(preview) if preview.incoming == 0 => {
                    let text = format!("{into} já tem todos os commits de {}.", from.full_name());
                    window.push_notification(toast(NotificationType::Info, text), cx);
                }
                Ok(preview) => then(session, from, into, preview, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_merge(
        session: Entity<RepositorySession>,
        from: Place,
        into: String,
        preview: MergePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = session.read(cx).view().read(cx).status().branch.clone();
        let is_elsewhere = current.as_ref() != Some(&into);
        let title = format!("Mesclar {} em {into}", from.full_name());
        let form =
            cx.new(|_| MergeForm::new(from.full_name(), into.clone(), is_elsewhere, preview));
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let MergeFormEvent::Merge(way) = *event else { return window.close_dialog(cx) };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            let joining = Joining { from: from.clone(), into: into.clone(), way };
            session.update(cx, |it, cx| it.merge(joining, then, cx));
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (title, submits) = (SharedString::from(title.clone()), form.clone());
            dialog.w(ui_px(520., cx)).title(title).child(form.clone()).on_ok(move |_, _, cx| {
                submits.update(cx, |form, cx| form.submit(cx));
                false
            })
        });
    }
}
