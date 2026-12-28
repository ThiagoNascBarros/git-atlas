//! The line at the bottom: where the repository is, and the theme.

use gitatlas_core::config::ThemeChoice;
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Styled as _,
    component::{
        Icon,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div,
};

use super::{RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    theme::{is_dark, ui},
};

impl RepositoryView {
    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (icon, name, other) = match is_dark(cx) {
            true => (AppIcon::Moon, "Escuro", ThemeChoice::Light),
            false => (AppIcon::Sun, "Claro", ThemeChoice::Dark),
        };
        h_flex()
            .flex_none()
            .h(ui(26.))
            .px(ui(12.))
            .gap(ui(16.))
            .text_size(ui(12.))
            .child(div().flex_1())
            .child(
                Button::new("theme")
                    .ghost()
                    .h(ui(20.))
                    .px(ui(6.))
                    .accessibility_label(format!("Tema: {name}"))
                    .tooltip("Trocar entre claro e escuro")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RepositoryEvent::Theme(other));
                    }))
                    .child(h_flex().gap(ui(6.)).child(Icon::new(icon).size(ui(14.))).child(name)),
            )
    }
}
