//! Bringing another repository into the project, and taking it out.

use std::{cell::Cell, path::PathBuf};

use gitatlas_core::vcs::git::Leaving;
use gpui_kit::{
    App, AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::WindowExt as _,
};

use super::{Workspace, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::{
        leave_form::{LeaveForm, LeaveFormEvent},
        repository::WorkKind,
        submodule_form::{SubmoduleForm, SubmoduleFormEvent},
    },
};

impl Workspace {
    pub(super) fn ask_submodule(
        &mut self,
        session: &Entity<RepositorySession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let references = session.read(cx).view().read(cx).references().clone();
        let others = references.read(cx).submodules().to_vec();
        let form = cx.new(|cx| SubmoduleForm::new(&others, window, cx));
        let session = session.clone();
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let SubmoduleFormEvent::Add(new) = event.clone() else {
                session.read(cx).stop_waiting(WorkKind::Submodules, cx);
                return window.close_dialog(cx);
            };
            let (form, handle, this) = (form.downgrade(), window.window_handle(), cx.weak_entity());
            let then = move |problem: Option<String>, cx: &mut App| {
                // Bringing it may take long, and the user may be somewhere else by now.
                match (form.upgrade(), problem) {
                    (Some(form), Some(problem)) => {
                        form.update(cx, |form, cx| form.failed(problem, cx));
                    }
                    (Some(_), None) => cx.defer(move |cx| {
                        handle.update(cx, |_, window, cx| window.close_dialog(cx)).ok();
                    }),
                    (None, Some(problem)) => {
                        this.update(cx, |it, cx| it.report(problem, cx)).ok();
                    }
                    (None, None) => {}
                }
            };
            session.update(cx, |it, cx| it.add_submodule(new, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            // Enter is for the form, that only closes once it is done.
            dialog
                .w(ui_px(480., cx))
                .title("Adicionar submódulo")
                .child(form.clone())
                .on_ok(|_, _, _| false)
        });
    }

    /// It can come back, so there is only a question when something in it cannot.
    pub(super) fn ask_remove_submodule(
        &mut self,
        session: Entity<RepositorySession>,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let leaving = session.read(cx).leaving_submodule(path.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let leaving = leaving.await;
            this.update_in(cx, |this, window, cx| match leaving {
                Ok(leaving) if leaving == Leaving::default() => {
                    Self::remove_submodule(&session, None, path, leaving, window, cx);
                }
                Ok(leaving) => Self::open_remove_submodule(session, path, leaving, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_remove_submodule(
        session: Entity<RepositorySession>,
        path: PathBuf,
        leaving: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = format!("Remover {}?", path.display());
        let form = cx.new(|_| LeaveForm::submodule(&path, leaving));
        cx.subscribe_in(&form, window, move |this, form, event, window, cx| match event {
            LeaveFormEvent::Close => window.close_dialog(cx),
            LeaveFormEvent::Open => {
                window.close_dialog(cx);
                let folder = session.read(cx).root().join(&path);
                this.open(folder, window, cx);
            }
            LeaveFormEvent::Remove(known) => {
                Self::remove_submodule(
                    &session,
                    Some(form),
                    path.clone(),
                    known.clone(),
                    window,
                    cx,
                );
            }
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

    /// With the question that led here, if there was one.
    fn remove_submodule(
        session: &Entity<RepositorySession>,
        form: Option<&Entity<LeaveForm>>,
        path: PathBuf,
        known: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (this, form, again) =
            (cx.weak_entity(), form.map(Entity::downgrade), session.downgrade());
        let (handle, there) = (window.window_handle(), path.clone());
        let folder = session.read(cx).root().join(&path);
        let then = move |problem: Option<String>, cx: &mut App| {
            // Not now: the session is busy with what led here.
            cx.defer(move |cx| match (problem, form) {
                (None, form) => {
                    let close = |_, window: &mut Window, cx: &mut App| {
                        if form.is_some() {
                            window.close_dialog(cx);
                        }
                        this.update(cx, |this, cx| this.close_tab_of(&folder, window, cx)).ok();
                    };
                    handle.update(cx, close).ok();
                }
                (Some(problem), None) => {
                    this.update(cx, |this, cx| this.report(problem, cx)).ok();
                }
                (Some(problem), Some(form)) => {
                    // What is there now may not be what the user saw.
                    let now = again.read_with(cx, |it, cx| it.leaving_submodule(there, cx));
                    let Ok(now) = now else { return };
                    cx.spawn(async move |cx| {
                        let now = now.await.ok();
                        form.update(cx, |form, cx| form.failed(problem, now, cx)).ok();
                    })
                    .detach();
                }
            });
        };
        session.update(cx, |it, cx| it.remove_submodule(path, known, then, cx));
    }
}
