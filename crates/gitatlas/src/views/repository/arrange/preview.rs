//! What the branch will be like, on the right.

use std::ops::Range;

use gpui_kit::{
    AnyElement, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{h_flex, scroll::ScrollableElement as _, v_flex},
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::{
    ArrangeView,
    list::{Change, Made},
    rows::strip,
};
use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::{
        forms::note,
        rebase_form::{merges_warning, sent_warning, waiting_changes},
        widgets::card,
    },
};

const ROW: f32 = 56.;
const DOT: f32 = 10.;

impl ArrangeView {
    pub(super) fn render_preview(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let made = self.list.result();
        let number = made.len();
        let rows = uniform_list(
            "arrange-result",
            number + 1,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range.map(|at| this.render_made(made.get(at), at == 0, cx)).collect::<Vec<_>>()
            }),
        );
        let warnings = [merges_warning(self.plan.merges), sent_warning(self.list.sent())];
        let warnings = warnings.into_iter().flatten();
        let warnings: Vec<_> =
            warnings.map(|text| note(AppIcon::Warning, colors.warning, text)).collect();
        let changes = waiting_changes(self.plan.changed);
        let has_notes = !warnings.is_empty() || changes.is_some();
        let notes = has_notes.then(|| {
            v_flex()
                .flex_none()
                .p(ui(12.))
                .gap(ui(10.))
                .border_t_1()
                .border_color(colors.border)
                .children(warnings)
                .children(changes.map(|text| note(AppIcon::Archive, colors.secondary, text)))
        });
        card("arrange-preview", "Como vai ficar", cx)
            .child(strip("Como vai ficar", number, colors))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .bg(colors.editor)
                    .child(rows.track_scroll(&self.preview_scroll).size_full().pt(ui(8.)))
                    .vertical_scrollbar(&self.preview_scroll),
            )
            .children(notes)
    }

    /// A commit that comes out or, after them, the one that they go on top of.
    fn render_made(
        &self,
        made: Option<&Made>,
        is_first: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let item = |at: usize| &self.list.items()[at];
        let short = |at: usize| item(at).replayed.commit.short_hash();
        let (title, about, color) = match made {
            None => (self.base.subject.clone(), self.onto.clone(), colors.accent),
            Some(made) => {
                let item = item(made.at);
                let title = match made.change {
                    Change::Reworded => item.message.title.clone(),
                    _ => item.replayed.commit.subject.clone(),
                };
                let mut about = short(made.at).to_owned();
                match made.joined[..] {
                    [] => {}
                    [one] => about = format!("{about} com {} dentro", short(one)),
                    _ => {
                        let inside = count(made.joined.len(), "commit", "commits");
                        about = format!("{about} com {inside} dentro");
                    }
                }
                let change = match (made.change, made.joined.is_empty()) {
                    (Change::None, _) => ", igual",
                    (Change::Reworded, _) => ", mensagem nova",
                    (Change::Again, true) => ", refeito",
                    (Change::Again, false) => "",
                };
                (title, about + change, colors.info)
            }
        };
        let title = if title.is_empty() { "Sem título".to_owned() } else { title };
        // From the middle of the last dot to the middle of this one, and from it to the next.
        let line = |color: Hsla| div().w(px(2.)).bg(color);
        let above = if is_first { gpui_kit::transparent_black() } else { colors.info };
        let label = format!("{title}: {about}");
        h_flex()
            .id(("made", made.map_or(usize::MAX, |it| it.at)))
            .role(Role::ListItem)
            .aria_label(label)
            .h(ui(ROW))
            .w_full()
            .px(ui(16.))
            .gap(ui(14.))
            .items_stretch()
            .child(
                v_flex()
                    .flex_none()
                    .w(ui(DOT))
                    .items_center()
                    .child(line(above).h(ui(9.)))
                    .child(div().flex_none().size(ui(DOT)).rounded_full().bg(color))
                    .child(line(color).flex_1()),
            )
            .child(
                v_flex().flex_1().min_w_0().pt(ui(4.)).child(div().truncate().child(title)).child(
                    div().truncate().text_size(ui(12.)).text_color(colors.secondary).child(about),
                ),
            )
            .when(made.is_none(), |row| row.pb(ui(8.)))
            .test_support()
            .into_any_element()
    }
}
