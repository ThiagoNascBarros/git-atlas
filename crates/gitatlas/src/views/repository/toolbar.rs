//! What can be done with the repository. A button only shows once it does something.

use gpui_kit::{
    Anchor, Context, IntoElement, ParentElement as _, Styled as _,
    component::{Disableable as _, h_flex, popover::Popover},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{HALF_GAP, RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::{changing_tool, icon_button, tool},
};

impl RepositoryView {
    pub(super) fn render_toolbar(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let about = |verb: &str, next: &Option<String>| match next {
            Some(label) => format!("{verb}: {label}"),
            None => format!("Nada para {}", verb.to_lowercase()),
        };
        let undo = about("Desfazer", &self.next_undo);
        let redo = about("Refazer", &self.next_redo);
        let border = colors(cx).border;
        let separator = || div().flex_none().mx(ui(4.)).w(px(1.)).h(ui(18.)).bg(border);
        h_flex()
            .flex_none()
            .h(ui(40.))
            .px(ui(18.))
            .gap(ui(4.))
            .bg(colors(cx).panel)
            .child(
                changing_tool("undo", AppIcon::Undo, "Desfazer", undo, "Ctrl+Z", !narrow)
                    .disabled(self.next_undo.is_none())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Undo))),
            )
            .child(
                changing_tool("redo", AppIcon::Redo, "Refazer", redo, "Ctrl+Shift+Z", !narrow)
                    .disabled(self.next_redo.is_none())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Redo))),
            )
            .child(separator())
            .child(self.render_server_tools(narrow, cx))
            .child(separator())
            .child(self.render_branch(narrow, cx))
            .child(
                tool("stash", AppIcon::Archive, "Guardar", !narrow)
                    .disabled(!self.can_put_away())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Stash))),
            )
            .child(
                icon_button("journal", AppIcon::History, "Diário de operações")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Journal))),
            )
            .child(separator())
            .child(self.render_tools(narrow, cx))
            .child(div().flex_1())
            .child(
                h_flex()
                    .flex_none()
                    // The same place and width as the panel under it.
                    .w(ui(self.layout.changes.clamp(300., 420.)))
                    .pl(ui(HALF_GAP))
                    .child(self.search.clone()),
            )
            .child(
                icon_button("settings", AppIcon::Settings, "Configurações")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Settings))),
            )
    }

    /// The button and, while it is open, the form of a new branch.
    fn render_branch(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        Popover::new("new-branch")
            .anchor(Anchor::TopLeft)
            .open(self.branch_form.is_some())
            // A click in the list of origins, that opens over it, is not a click outside.
            .overlay_closable(false)
            .on_open_change(move |open, window, cx| {
                this.update(cx, |this, cx| match open {
                    true => {
                        this.ask_branch(None, window, cx);
                        // It opened before there was a form. The other ways in leave the
                        // focus to it, so that it knows where to give it back.
                        if let Some(form) = &this.branch_form {
                            form.read(cx).focus_handle(cx).focus(window, cx);
                        }
                    }
                    false => {
                        this.branch_form = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .trigger(
                tool("branch", AppIcon::Branch, "Branch", !narrow)
                    .disabled(self.read_only.is_some()),
            )
            .when_some(self.branch_form.clone(), |popover, form| {
                popover
                    .track_focus(&form.read(cx).focus_handle(cx))
                    .child(div().w(ui(320.)).p(ui(4.)).child(form))
            })
    }
}
