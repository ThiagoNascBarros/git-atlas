//! Working in another folder at the same time, and leaving it.

use std::{cell::Cell, path::PathBuf};

use gitatlas_core::vcs::git::{Leaving, Worktree};
use gpui_kit::{
    App, AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::WindowExt as _,
};

use super::{Workspace, branches::close_or, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::{
        leave_form::{LeaveForm, LeaveFormEvent},
        worktree_form::{Origin, WorktreeForm, WorktreeFormEvent},
    },
};

impl Workspace {
    /// Asks where. For a branch that already has a folder, there is nothing to ask.
    pub(super) fn ask_worktree(
        &mut self,
        session: &Entity<RepositorySession>,
        branch: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let origin = {
            let session = session.read(cx);
            let references = session.view().read(cx).references().read(cx);
            let worktrees = references.worktrees();
            let there = worktrees.iter().find(|it| branch.is_some() && it.branch == branch);
            if let Some(there) = there.filter(|it| !it.is_missing) {
                let path = there.path.clone();
                return self.open(path, window, cx);
            }
            let local = &references.references().local;
            Origin::new(local, worktrees, branch, session.root(), self.dirs.home.clone())
        };
        let form = cx.new(|cx| WorktreeForm::new(origin, window, cx));
        let (session, this) = (session.clone(), cx.weak_entity());
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let WorktreeFormEvent::Create { new, open } = event.clone() else {
                return window.close_dialog(cx);
            };
            let (form, window) = (form.clone(), window.window_handle());
            let close = close_or(window, move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            let (this, folder) = (this.clone(), new.folder.clone());
            let then = move |problem: Option<String>, cx: &mut App| {
                if open && problem.is_none() {
                    open_later(window, this, folder, cx);
                }
                close(problem, cx);
            };
            session.update(cx, |it, cx| it.add_worktree(new, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.read(cx).focus_handle(cx).focus(window, cx);
            }
            // Enter is for the form, that only closes once it is done.
            dialog
                .w(ui_px(520., cx))
                .title("Trabalhar em outra pasta ao mesmo tempo")
                .child(form.clone())
                .on_ok(|_, _, _| false)
        });
    }

    /// Reads what would be lost, and only then asks.
    pub(super) fn ask_leave(
        &mut self,
        session: Entity<RepositorySession>,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let leaving = session.read(cx).leaving(folder, cx);
        cx.spawn_in(window, async move |this, cx| {
            let leaving = leaving.await;
            this.update_in(cx, |this, window, cx| match leaving {
                Ok((worktree, leaving)) => {
                    this.open_leave(session, &worktree, leaving, window, cx);
                }
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_leave(
        &mut self,
        session: Entity<RepositorySession>,
        worktree: &Worktree,
        leaving: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = format!("Remover {}?", worktree.name());
        let form = cx.new(|_| LeaveForm::worktree(worktree, leaving, &self.dirs.home));
        let folder = worktree.path.clone();
        cx.subscribe_in(&form, window, move |this, form, event, window, cx| match event {
            LeaveFormEvent::Close => window.close_dialog(cx),
            LeaveFormEvent::Open => {
                window.close_dialog(cx);
                this.open(folder.clone(), window, cx);
            }
            LeaveFormEvent::Remove(known) => {
                Self::leave(&session, form, folder.clone(), known.clone(), window, cx);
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

    fn leave(
        session: &Entity<RepositorySession>,
        form: &Entity<LeaveForm>,
        folder: PathBuf,
        known: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (this, form, again) = (cx.weak_entity(), form.downgrade(), session.downgrade());
        let (handle, there) = (window.window_handle(), folder.clone());
        let close = close_or(handle, move |problem, cx| {
            // What is there now may not be what the user saw. Not now: the session is busy.
            cx.defer(move |cx| {
                let Ok(now) = again.read_with(cx, |it, cx| it.leaving(there, cx)) else { return };
                cx.spawn(async move |cx| {
                    let now = now.await.ok().map(|(_, leaving)| leaving);
                    form.update(cx, |form, cx| form.failed(problem, now, cx)).ok();
                })
                .detach();
            });
        });
        let gone = folder.clone();
        let then = move |problem: Option<String>, cx: &mut App| {
            if problem.is_none() {
                cx.defer(move |cx| {
                    let close = |_, window: &mut Window, cx: &mut App| {
                        this.update(cx, |this, cx| this.close_tab_of(&gone, window, cx)).ok();
                    };
                    handle.update(cx, close).ok();
                });
            }
            close(problem, cx);
        };
        session.update(cx, |it, cx| it.remove_worktree(folder, known, then, cx));
    }
}

/// Not now: the window may be busy with what led here.
fn open_later(
    window: gpui_kit::AnyWindowHandle,
    workspace: gpui_kit::WeakEntity<Workspace>,
    folder: PathBuf,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        let open = |_, window: &mut Window, cx: &mut App| {
            workspace.update(cx, |it, cx| it.open(folder, window, cx)).ok();
        };
        window.update(cx, open).ok();
    });
}
