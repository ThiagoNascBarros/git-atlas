//! The strip over the panels while there is something to finish.

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div, px,
};

use super::{RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
};

impl RepositoryView {
    pub(super) fn render_operation_bar(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let waiting = self.status.conflicts.len();
        if waiting == 0 && !self.shows_conflicts {
            return None;
        }
        let colors = colors(cx);
        let (icon, color, title, about) = match waiting {
            0 => (AppIcon::Checkmark, colors.success, "Conflitos resolvidos", String::new()),
            _ => {
                let about = count(waiting, "arquivo em conflito", "arquivos em conflito");
                (AppIcon::Warning, colors.conflict, "Conflitos", about)
            }
        };
        let button = match self.shows_conflicts {
            true => Button::new("leave-conflicts")
                .ghost()
                .icon(Icon::new(AppIcon::ArrowLeft))
                .label("Histórico")
                .accessibility_label("Voltar ao histórico")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::LeaveConflicts))),
            false => Button::new("resolve-conflicts")
                .primary()
                .label("Resolver conflitos")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Resolve))),
        };
        let label = format!("{title}: {about}");
        Some(
            h_flex()
                .flex_none()
                .h(ui(46.))
                .px(ui(12.))
                .gap(ui(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(color)
                .bg(colors.panel)
                .child(Icon::new(icon).flex_none().size(ui(16.)).text_color(color))
                .child(
                    h_flex()
                        .id("operation")
                        .role(Role::Status)
                        .aria_label(label.trim_end_matches([':', ' ']).to_owned())
                        .flex_1()
                        .min_w_0()
                        .gap(ui(8.))
                        .child(div().flex_none().font_semibold().child(title))
                        .child(div().truncate().text_color(colors.secondary).child(about))
                        .test_support(),
                )
                .child(button.small()),
        )
    }
}
