//! The commits on the left, that can be dragged, and what to do with each one.

use gpui_kit::{
    AnyElement, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, h_flex,
        input::{Input, Textarea},
        scroll::ScrollableElement as _,
        v_flex,
    },
    div, list,
    prelude::FluentBuilder as _,
    px,
};

use super::{ArrangeView, list::Action};
use crate::{
    assets::AppIcon,
    theme::{Colors, colors, ui},
    views::widgets::{card, keys},
};

const ROW: f32 = 44.;

/// The keys, each group with what it does.
const KEYS: [(&[&[&str]], &str); 7] = [
    (&[&["↑"], &["↓"]], "escolher"),
    (&[&["Alt", "↑"]], "subir"),
    (&[&["Alt", "↓"]], "descer"),
    (&[&["M"]], "manter"),
    (&[&["R"]], "reescrever"),
    (&[&["J"]], "juntar"),
    (&[&["Del"]], "descartar"),
];

/// A commit in the hand of the user. It is also what follows the pointer.
#[derive(Clone)]
struct Dragged {
    at: usize,
    title: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        h_flex()
            .h(ui(32.))
            .max_w(ui(420.))
            .px(ui(12.))
            .rounded(px(6.))
            .border_1()
            .border_color(colors.accent)
            .bg(colors.raised)
            .text_size(ui(13.))
            .text_color(colors.text)
            .child(div().truncate().child(self.title.clone()))
    }
}

/// The strip over a panel, with how many there are below it.
pub(super) fn strip(
    title: &'static str,
    number: usize,
    colors: &Colors,
) -> impl IntoElement + use<> {
    h_flex()
        .flex_none()
        .h(ui(ROW))
        .px(ui(12.))
        .border_b_1()
        .border_color(colors.border)
        .text_size(ui(12.))
        .text_color(colors.secondary)
        .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(number.to_string())
}

impl ArrangeView {
    pub(super) fn render_commits(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let rows =
            list(self.rows.clone(), cx.processor(|this, at: usize, _, cx| this.render_row(at, cx)));
        let hints = KEYS.iter().map(|(groups, name)| {
            h_flex()
                .flex_none()
                .gap(ui(6.))
                .children(groups.iter().map(|names| keys(names, colors.secondary)))
                .child(*name)
        });
        card("arrange-commits", "Commits do rebase", cx)
            .child(strip(
                "Commits, do mais novo para o mais antigo",
                self.list.items().len(),
                colors,
            ))
            .child(
                div()
                    .id("arrange-rows")
                    .role(Role::List)
                    .aria_label("Commits, do mais novo para o mais antigo")
                    .track_focus(&self.focus_handle)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows.size_full())
                    .vertical_scrollbar(&self.rows),
            )
            .child(
                h_flex()
                    .flex_none()
                    .flex_wrap()
                    .px(ui(12.))
                    .py(ui(10.))
                    .gap_x(ui(16.))
                    .gap_y(ui(6.))
                    .border_t_1()
                    .border_color(colors.border)
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .children(hints),
            )
    }

    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.list.items().get(at) else { return div().into_any_element() };
        let colors = colors(cx);
        let (action, is_selected) = (item.action, at == self.selected);
        let title = SharedString::from(item.message.title.clone());
        let label = format!("{}: {}", item.replayed.commit.subject, action.name());
        let fields = self.fields.get(item.hash()).filter(|_| action == Action::Reword);
        let is_missing = item.message.title.is_empty();
        let about = match fields {
            Some(fields) => v_flex()
                .flex_1()
                .min_w_0()
                .gap(ui(6.))
                .child(
                    Input::new(&fields.title)
                        .aria_label("Título novo")
                        .bg(colors.editor)
                        .when(is_missing, |it| it.border_color(colors.danger)),
                )
                .child(Textarea::new(&fields.body).aria_label("Descrição nova").bg(colors.editor)),
            None => v_flex().flex_1().min_w_0().child(
                div()
                    .truncate()
                    .when(action == Action::Drop, |it| {
                        it.line_through().text_color(colors.secondary)
                    })
                    .child(title.clone()),
            ),
        };
        let sent = item.replayed.is_sent.then(|| {
            div()
                .id("sent")
                .aria_label("Já enviado")
                .flex_none()
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new("Já enviado").build(window, cx)
                })
                .child(Icon::new(AppIcon::Globe).size(ui(14.)).text_color(colors.secondary))
        });
        let accent = colors.accent;
        h_flex()
            .id(("arrange-commit", at))
            .role(Role::ListItem)
            .aria_label(label)
            .aria_selected(is_selected)
            .w_full()
            .min_h(ui(ROW))
            .px(ui(12.))
            .py(ui(6.))
            .gap(ui(12.))
            .border_b_1()
            .border_color(colors.border)
            .when(is_selected, |row| row.bg(colors.selected))
            .when(!is_selected, |row| row.hover(|row| row.bg(colors.hover)))
            .child(
                Icon::new(AppIcon::ArrowUpDown)
                    .flex_none()
                    .size(ui(16.))
                    .text_color(colors.secondary),
            )
            .child(about)
            .children(sent)
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .child(item.replayed.commit.short_hash().to_owned()),
            )
            .child(self.render_actions(at, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !this.is_writing(window, cx) {
                    this.focus_handle.focus(window, cx);
                }
                this.select(at, cx);
            }))
            // Dragging inside of a message selects its text.
            .when(fields.is_none() && !self.is_busy, |row| {
                row.cursor_grab()
                    .on_drag(Dragged { at, title }, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            })
            // A line on the side where the commit would go.
            .drag_over::<Dragged>(move |row, dragged, _, _| match dragged.at.cmp(&at) {
                std::cmp::Ordering::Less => row.border_b_2().border_color(accent),
                std::cmp::Ordering::Equal => row,
                std::cmp::Ordering::Greater => row.border_t_2().border_color(accent),
            })
            .on_drop(cx.listener(move |this, dragged: &Dragged, window, cx| {
                this.focus_handle.focus(window, cx);
                this.take(dragged.at, at, cx);
            }))
            .test_support()
            .into_any_element()
    }

    /// What to do with a commit, one of them chosen.
    fn render_actions(&self, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let item = &self.list.items()[at];
        let subject = &item.replayed.commit.subject;
        let chosen = item.action;
        let can_join = self.list.can_join(at);
        let options: Vec<_> = Action::ALL
            .into_iter()
            .map(|action| {
                let is_chosen = action == chosen;
                let is_off = self.is_busy || action == Action::Join && !can_join;
                div()
                    .id(action.name())
                    .role(Role::RadioButton)
                    .aria_label(format!("{} {subject}", action.name()))
                    .aria_selected(is_chosen)
                    .px(ui(9.))
                    .py(ui(2.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .map(|it| match (is_chosen, is_off) {
                        (true, _) => it.bg(colors.selected).text_color(colors.text),
                        (_, true) => it.text_color(colors.faint),
                        _ => it.text_color(colors.secondary).hover(|it| it.text_color(colors.text)),
                    })
                    .when(!is_off, |it| {
                        it.tab_index(0)
                            .cursor_pointer()
                            .focus_visible(|it| it.border_color(colors.focus))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.set(at, action, window, cx);
                            }))
                    })
                    .child(action.name())
                    .test_support()
            })
            .collect();
        h_flex()
            .id("actions")
            .role(Role::RadioGroup)
            .aria_label(format!("O que fazer com {subject}"))
            .flex_none()
            .p(px(1.))
            .rounded(px(6.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor)
            .text_size(ui(13.))
            .children(options)
    }
}
