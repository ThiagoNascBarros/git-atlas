//! The questions about tags.

use std::cell::Cell;

use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, Window, component::WindowExt as _,
};

use super::{
    Workspace,
    branches::close_or,
    session::{NewTag, RepositorySession},
};
use crate::{
    theme::ui_px,
    views::{
        delete_form::DeleteForm,
        tag_form::{TagForm, TagFormEvent},
    },
};

impl Workspace {
    /// Without a commit, it is for the one that is checked out.
    pub(super) fn ask_tag(
        session: &Entity<RepositorySession>,
        target: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = session.read(cx).view().read(cx);
        let references = view.references().read(cx).references();
        // Before the first commit, there is nothing to mark.
        let Some(target) = target.or_else(|| references.head.clone()) else { return };
        let remote = references.main_remote().map(str::to_owned);
        let commits = view.history().read(cx).commits();
        let title = commits.iter().find(|it| it.hash == target).map(|it| it.subject.as_str());
        let short = target.get(..7).unwrap_or(&target);
        let about = format!("No commit {short} {}", title.unwrap_or_default());
        let form = cx.new(|cx| TagForm::new(about, remote.clone(), window, cx));
        let session = session.clone();
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let TagFormEvent::Create { name, message, send } = event.clone() else {
                return window.close_dialog(cx);
            };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            let remote = remote.clone().filter(|_| send);
            let tag = NewTag { name, target: target.clone(), message, remote };
            session.update(cx, |it, cx| it.create_tag(tag, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            // Enter is for the fields: in the message, it is another line.
            dialog.w(ui_px(440., cx)).title("Nova tag").child(form.clone()).on_ok(|_, _, _| false)
        });
    }

    pub(super) fn ask_delete_tag(
        session: Entity<RepositorySession>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let references = session.read(cx).view().read(cx).references().read(cx).references();
        let remote = references.main_remote().map(str::to_owned);
        let server = remote.as_ref().map(|remote| {
            format!("Excluir também do {remote}, para todos. Isto não dá para desfazer.").into()
        });
        let about = "O commit continua onde está. Você pode desfazer enquanto o GitAtlas guardar \
                     a cópia.";
        let title = format!("Excluir a tag {name}?");
        let form = cx.new(|_| DeleteForm::new(about, server, "Excluir tag"));
        Self::open_question(form, title, window, cx, move |also_there, then, cx| {
            let remote = remote.clone().filter(|_| also_there);
            session.update(cx, |it, cx| it.delete_tag(name.clone(), remote, then, cx));
        });
    }
}
