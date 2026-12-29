//! What can be done with the repository. A button only shows once it does something.

use gpui_kit::{
    Context, IntoElement, ParentElement as _, Styled as _,
    component::{Disableable as _, h_flex},
    div, px,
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
            .child(
                tool("stash", AppIcon::Archive, "Guardar", !narrow)
                    .disabled(
                        !self.status.has_commits
                            || self.status.changed_files() == 0
                            || self.read_only.is_some(),
                    )
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Stash))),
            )
            .child(
                icon_button("journal", AppIcon::History, "Diário de operações")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Journal))),
            )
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
}
