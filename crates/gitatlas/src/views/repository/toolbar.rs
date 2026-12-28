//! What can be done with the repository. A button only shows once it does something.

use gpui_kit::{
    Context, IntoElement, ParentElement as _, Styled as _,
    component::{Disableable as _, h_flex},
    div,
};

use super::{HALF_GAP, RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::{icon_button, tool},
};

impl RepositoryView {
    pub(super) fn render_toolbar(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .flex_none()
            .h(ui(40.))
            .px(ui(18.))
            .gap(ui(4.))
            .bg(colors(cx).panel)
            .child(tool("undo", AppIcon::Undo, "Desfazer", !narrow).disabled(true))
            .child(tool("redo", AppIcon::Redo, "Refazer", !narrow).disabled(true))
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
