//! The messages to start from, that each repository has in the folder of the app.

use std::cell::Cell;

use gitatlas_core::config::Templates;
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, Window, component::WindowExt as _,
};

use super::Workspace;
use crate::{
    theme::ui_px,
    views::{
        repository::RepositoryView,
        templates_form::{TemplatesChanged, TemplatesForm},
    },
};

impl Workspace {
    pub(super) fn read_templates(
        &mut self,
        view: &Entity<RepositoryView>,
        root: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        let file = self.dirs.templates_file(root);
        let commit_box = view.read(cx).commit_box().clone();
        // The tab may have been closed and opened again with one still to save.
        let templates = self.after_saving(move || Templates::load(&file), cx);
        cx.spawn(async move |this, cx| match templates.await {
            Ok(templates) => commit_box.update(cx, |it, cx| it.set_templates(templates, cx)),
            Err(error) => {
                let problem = format!("Não foi possível ler os modelos de mensagem: {error}");
                this.update(cx, |this, cx| this.report(problem, cx)).ok();
            }
        })
        .detach();
    }

    pub(super) fn show_templates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else { return };
        let view = session.read(cx).view().read(cx);
        let commit_box = view.commit_box().clone();
        let file = self.dirs.templates_file(session.read(cx).root());
        let (message, templates) = {
            let commit_box = commit_box.read(cx);
            (commit_box.message(cx), commit_box.templates().clone())
        };
        let form = cx.new(|cx| TemplatesForm::new(message, templates, window, cx));
        cx.subscribe(&form, move |this, _, TemplatesChanged(templates), cx| {
            commit_box.update(cx, |it, cx| it.set_templates(templates.clone(), cx));
            let (file, templates) = (file.clone(), templates.clone());
            this.save(move || templates.save(&file), cx);
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            // Enter keeps the template, and there may be more to do here.
            let dialog = dialog.on_ok(|_, _, _| false);
            dialog.w(ui_px(520., cx)).title("Modelos de mensagem").child(form.clone())
        });
    }
}
