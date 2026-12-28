//! What was done in a repository, with the exact commands, from the newest to the oldest.

use std::collections::HashSet;

use gitatlas_core::vcs::engine::{Entry, EntryKind};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{ActiveTheme as _, Icon, h_flex, scroll::ScrollableElement as _, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};
use jiff::Timestamp;

use crate::{
    assets::AppIcon,
    text::ago,
    theme::{colors, ui},
    views::widgets::empty,
};

pub struct JournalView {
    /// The newest comes first.
    entries: Vec<Entry>,
    /// The ones that show their commands.
    open: HashSet<u64>,
}

impl JournalView {
    pub fn new(mut entries: Vec<Entry>) -> Self {
        entries.reverse();
        Self { entries, open: HashSet::new() }
    }

    fn toggle(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        cx.notify();
    }

    fn render_entry(&self, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (colors, id) = (colors(cx), entry.id);
        let is_open = self.open.contains(&id);
        let (icon, title) = match entry.kind {
            EntryKind::Do => (AppIcon::Checkmark, entry.label.clone()),
            EntryKind::Undo(_) => (AppIcon::Undo, format!("Desfazer: {}", entry.label)),
            EntryKind::Redo(_) => (AppIcon::Redo, format!("Refazer: {}", entry.label)),
        };
        let (icon, color, result) = match entry.error {
            Some(_) => (AppIcon::Error, colors.danger, "não deu certo"),
            None => (icon, colors.success, "feito"),
        };
        let chevron = if is_open { AppIcon::ChevronDown } else { AppIcon::ChevronRight };
        let row = h_flex()
            .id(("entry", id as usize))
            .role(Role::Button)
            .aria_label(format!("{title}, {result}"))
            .aria_expanded(is_open)
            .tab_index(0)
            .h(ui(34.))
            .px(ui(8.))
            .gap(ui(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|row| row.bg(colors.hover))
            .focus_visible(|row| row.border_1().border_color(colors.focus))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(id, cx)))
            .child(Icon::new(chevron).size(ui(12.)).text_color(colors.secondary))
            .child(Icon::new(icon).size(ui(16.)).text_color(color))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(
                div()
                    .flex_none()
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .child(ago(entry.time, Timestamp::now())),
            )
            .test_support();
        v_flex()
            .w_full()
            .flex_none()
            .child(row)
            .when(is_open, |it| it.child(self.render_commands(entry, cx)))
    }

    fn render_commands(&self, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let error = entry.error.as_ref().map(|error| {
            div().text_color(colors.danger).child(format!("{} ({})", error.text, error.code))
        });
        let commands =
            entry.commands.iter().enumerate().map(|(index, command)| {
                let line = div()
                    .id(("command", index))
                    .aria_label(command.line.clone())
                    .child(command.line.clone())
                    .test_support();
                v_flex().child(line).children(command.input.as_ref().map(|input| {
                    div().pl(ui(16.)).text_color(colors.secondary).child(input.clone())
                }))
            });
        let commands: Vec<_> = commands.collect();
        v_flex()
            .ml(ui(28.))
            .mb(ui(8.))
            .p(ui(10.))
            .gap(ui(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor)
            .text_size(ui(12.))
            .children(error)
            .when(commands.is_empty(), |it| it.child("Nenhum comando chegou a rodar."))
            .child(
                v_flex()
                    .gap(ui(6.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .children(commands),
            )
    }
}

impl Render for JournalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.entries.is_empty() {
            return empty("Nada foi feito por aqui ainda.", cx).into_any_element();
        }
        let entries: Vec<_> =
            self.entries.iter().map(|entry| self.render_entry(entry, cx)).collect();
        div()
            .h(ui(440.))
            .child(v_flex().size_full().pr(ui(8.)).children(entries).overflow_y_scrollbar())
            .into_any_element()
    }
}
