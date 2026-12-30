//! The window with the servers of a repository.

use std::cell::Cell;

use gitatlas_core::vcs::git::{Remote, without_password};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, ParentElement as _, SharedString, WeakEntity,
    Window,
    component::{WindowExt as _, notification::NotificationType},
};

use super::{Workspace, branches::close_or, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::{
        remotes::{RemoteForm, RemoteFormEvent, RemotesEvent, RemotesView},
        widgets::toast,
    },
};

impl Workspace {
    /// With `add`, already asking for a new one.
    pub(super) fn show_remotes(
        &mut self,
        session: Entity<RepositorySession>,
        add: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remotes = session.read(cx).remotes(cx);
        cx.spawn_in(window, async move |this, cx| {
            let remotes = remotes.await;
            this.update_in(cx, |this, window, cx| match remotes {
                Ok((remotes, forgets)) => {
                    let view = Self::open_remotes(&session, remotes, forgets, window, cx);
                    if add {
                        Self::ask_remote(&session, &view, None, window, cx);
                    }
                }
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_remotes(
        session: &Entity<RepositorySession>,
        remotes: Vec<Remote>,
        forgets: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<RemotesView> {
        let repository = session.read(cx).view().clone();
        let view = cx.new(|cx| {
            // What was undone, or changed by another program, shows here too.
            let watching = cx.observe(&repository, {
                let session = session.downgrade();
                move |_, _, cx| read(&session, cx)
            });
            RemotesView::new(remotes, forgets, watching)
        });
        let session = session.clone();
        cx.subscribe_in(&view, window, move |_, view, event, window, cx| match event.clone() {
            RemotesEvent::Add => Self::ask_remote(&session, view, None, window, cx),
            RemotesEvent::Edit(remote) => {
                Self::ask_remote(&session, view, Some(remote), window, cx);
            }
            RemotesEvent::Remove(name) => session.update(cx, |it, cx| it.remove_remote(name, cx)),
            RemotesEvent::Test(name) => {
                let (view, tested) = (view.downgrade(), name.clone());
                let then = move |problem, cx: &mut gpui_kit::App| {
                    view.update(cx, |view, cx| view.answered(&tested, problem, cx)).ok();
                };
                session.update(cx, |it, cx| it.test_remote(name, then, cx));
            }
            RemotesEvent::Forget(forget) => {
                session.update(cx, |it, cx| it.forget_what_left(forget, cx));
            }
            RemotesEvent::Close => window.close_dialog(cx),
        })
        .detach();
        let shown = view.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog.w(ui_px(680., cx)).title("Remotos").child(shown.clone())
        });
        view
    }

    /// Asks for a new one or, with `remote`, for what changes in it.
    fn ask_remote(
        session: &Entity<RepositorySession>,
        view: &Entity<RemotesView>,
        remote: Option<Remote>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = remote.as_ref().map(|it| it.name.clone());
        let title = match &current {
            Some(name) => format!("Alterar {name}"),
            None => "Adicionar remoto".to_owned(),
        };
        let is_first_remote = view.read(cx).remotes().is_empty();
        let remote = remote.unwrap_or_else(|| Remote {
            name: if is_first_remote { "origin".to_owned() } else { String::new() },
            ..Remote::default()
        });
        let is_new = current.is_none();
        let form = cx.new(|cx| RemoteForm::new(remote, is_new, window, cx));
        let session = session.clone();
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let RemoteFormEvent::Save(remote) = event.clone() else {
                return window.close_dialog(cx);
            };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            session.update(cx, |it, cx| it.save_remote(current.clone(), remote, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            let title = SharedString::from(title.clone());
            // Enter is for the form, that only closes once it is done.
            dialog.w(ui_px(480., cx)).title(title).child(form.clone()).on_ok(|_, _, _| false)
        });
    }

    pub(super) fn copy_address(
        session: &Entity<RepositorySession>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let address = session.update(cx, |it, cx| it.address_of(name, cx));
        cx.spawn_in(window, async move |this, cx| {
            let Some(address) = address.await else { return };
            this.update_in(cx, |_, window, cx| {
                // It is to be pasted in a chat or in another program.
                cx.write_to_clipboard(ClipboardItem::new_string(without_password(&address)));
                let told = toast(NotificationType::Success, "Endereço copiado");
                window.push_notification(told, cx);
            })
            .ok();
        })
        .detach();
    }
}

fn read(session: &WeakEntity<RepositorySession>, cx: &mut Context<RemotesView>) {
    let Some(session) = session.upgrade() else { return };
    let remotes = session.read(cx).remotes(cx);
    cx.spawn(async move |this, cx| {
        if let Ok((remotes, forgets)) = remotes.await {
            this.update(cx, |view, cx| view.set(remotes, forgets, cx)).ok();
        }
    })
    .detach();
}
