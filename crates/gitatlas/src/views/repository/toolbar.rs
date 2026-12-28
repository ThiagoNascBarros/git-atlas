//! What can be done with the repository. A button only shows once it does something.

use gpui_kit::{
    Context, IntoElement, ParentElement as _, Styled as _,
    component::{Disableable as _, h_flex},
};

use super::RepositoryView;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::tool,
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
    }
}
