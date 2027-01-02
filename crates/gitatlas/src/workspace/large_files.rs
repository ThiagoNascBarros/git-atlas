//! What Git LFS takes care of.

use std::cell::Cell;

use gitatlas_core::vcs::git::Large;
use gpui_kit::{
    App, AppContext as _, Context, Entity, ParentElement as _, Window, component::WindowExt as _,
};

use super::{Workspace, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::{
        large_files::{LargeFilesEvent, LargeFilesView},
        repository::WorkKind,
    },
};

impl Workspace {
    pub(super) fn ask_large_files(
        &mut self,
        session: Entity<RepositorySession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let large = session.read(cx).large_files(cx);
        cx.spawn_in(window, async move |this, cx| {
            let large = large.await;
            this.update_in(cx, |this, window, cx| match large {
                Ok(large) => Self::open_large_files(session, large, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_large_files(
        session: Entity<RepositorySession>,
        large: Large,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = session.read(cx).view().clone();
        let form = cx.new(|cx| {
            cx.observe(&view, |form: &mut LargeFilesView, view, cx| {
                form.set_work(view.read(cx).work().cloned(), cx);
            })
            .detach();
            let mut form = LargeFilesView::new(large, window, cx);
            form.set_work(view.read(cx).work().cloned(), cx);
            form
        });
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let then = Self::large_changed(&session, form, cx);
            session.update(cx, |it, cx| match event.clone() {
                LargeFilesEvent::Track(pattern) => it.track_large(pattern, then, cx),
                LargeFilesEvent::Untrack(pattern) => it.untrack_large(pattern, then, cx),
                LargeFilesEvent::Download => it.download_large(then, cx),
                LargeFilesEvent::Upload => it.upload_large(then, cx),
                LargeFilesEvent::Stop => it.stop_waiting(WorkKind::Large, cx),
                // What another dialog asked for came to an end.
                LargeFilesEvent::Look => then(None, cx),
                LargeFilesEvent::Close => window.close_dialog(cx),
            });
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            // Enter is for the field.
            dialog
                .w(ui_px(560., cx))
                .title("Arquivos grandes (Git LFS)")
                .child(form.clone())
                .on_ok(|_, _, _| false)
        });
    }

    /// Shows how it was left, or tells the problem if nobody is looking at the dialog any more.
    fn large_changed(
        session: &Entity<RepositorySession>,
        form: &Entity<LargeFilesView>,
        cx: &mut Context<Self>,
    ) -> impl FnOnce(Option<String>, &mut App) + 'static {
        let (this, form, session) = (cx.weak_entity(), form.downgrade(), session.downgrade());
        move |problem, cx| {
            // Not now: the session is busy with what led here.
            cx.defer(move |cx| {
                if form.upgrade().is_none() {
                    if let Some(problem) = problem {
                        this.update(cx, |it, cx| it.report(problem, cx)).ok();
                    }
                    return;
                }
                let Ok(large) = session.read_with(cx, |it, cx| it.large_files(cx)) else { return };
                cx.spawn(async move |cx| {
                    let large = large.await.ok();
                    form.update(cx, |form, cx| form.ended(problem, large, cx)).ok();
                })
                .detach();
            });
        }
    }
}
