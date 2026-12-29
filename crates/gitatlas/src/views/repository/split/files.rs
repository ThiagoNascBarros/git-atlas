//! The two commits on the left, each one with its title and its files.

use std::ops::Range;

use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        ActiveTheme as _, Disableable as _, checkbox::Checkbox, h_flex, input::Input,
        scroll::ScrollableElement as _, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::SplitView;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::{
        forms::note,
        message_form::push_warning,
        repository::files::{file_name, kind_color, kind_name},
        widgets::card,
    },
};

const ROW: f32 = 28.;

impl SplitView {
    /// All the files, to choose the ones that go here.
    pub(super) fn render_first(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows = uniform_list(
            "split-first",
            self.files.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|at| this.render_file(at, true, cx)).collect::<Vec<_>>()
            }),
        );
        let list = div()
            .id("split-files")
            .role(Role::List)
            .aria_label("Arquivos do commit 1")
            .track_focus(&self.focus_handle)
            .relative()
            .flex_1()
            .min_h_0()
            .child(rows.track_scroll(&self.scrolls[0]).size_full().px(ui(6.)))
            .vertical_scrollbar(&self.scrolls[0]);
        let is_none = self.files.iter().all(|it| it.is_none());
        let hint = is_none.then_some("Marque pelo menos um arquivo ou trecho para este commit.");
        self.render_commit(0, hint, list.into_any_element(), cx)
    }

    /// What was not chosen for the first one.
    pub(super) fn render_second(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let left = self.files.iter().enumerate().filter(|(_, it)| !it.is_all());
        let left: Vec<_> = left.map(|(at, _)| at).collect();
        let hint = match () {
            _ if left.is_empty() => Some("Não sobrou nada para este commit."),
            _ if !self.body.is_empty() => Some("A descrição de agora fica neste commit."),
            _ => None,
        };
        let rows = uniform_list(
            "split-second",
            left.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let rows = left[range].iter();
                rows.map(|at| this.render_file(*at, false, cx)).collect::<Vec<_>>()
            }),
        );
        let list = div()
            .id("split-left")
            .role(Role::List)
            .aria_label("Arquivos do commit 2")
            .relative()
            .flex_1()
            .min_h_0()
            .child(rows.track_scroll(&self.scrolls[1]).size_full().px(ui(6.)))
            .vertical_scrollbar(&self.scrolls[1]);
        let warning = push_warning(self.plan.sent, 1 + self.plan.after).map(|text| {
            div().flex_none().p(ui(12.)).border_t_1().border_color(colors(cx).border).child(note(
                AppIcon::Warning,
                colors(cx).warning,
                text,
            ))
        });
        self.render_commit(1, hint, list.into_any_element(), cx).children(warning)
    }

    fn render_commit(
        &self,
        at: usize,
        hint: Option<&'static str>,
        list: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + gpui_kit::ParentElement + use<> {
        let colors = colors(cx);
        let (id, name, field, title) = match at {
            0 => ("split-one", "Commit 1", "split-title-1", "Título do commit 1"),
            _ => ("split-two", "Commit 2", "split-title-2", "Título do commit 2"),
        };
        card(id, name, cx)
            .child(
                v_flex()
                    .flex_none()
                    .p(ui(12.))
                    .gap(ui(8.))
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(
                        Input::new(&self.titles[at])
                            .id(field)
                            .aria_label(title)
                            .disabled(self.is_busy)
                            .bg(colors.editor)
                            .text_size(ui(14.))
                            .text_color(colors.text),
                    )
                    .children(
                        hint.map(|hint| div().id(hint).aria_label(hint).child(hint).test_support()),
                    ),
            )
            .child(list)
    }

    fn render_file(&self, at: usize, is_first: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(file) = self.files.get(at) else { return div().h(ui(ROW)).into_any_element() };
        let colors = colors(cx);
        let change = &file.change;
        let name = file_name(&change.path);
        let folder = change.path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let number = if is_first { 1 } else { 2 };
        let is_selected = at == self.selected;
        let check = is_first.then(|| {
            Checkbox::new(("goes-first", at))
                .accessibility_label(format!("{name} vai no commit 1"))
                .checked(file.is_all())
                .indeterminate(!file.is_all() && !file.is_none())
                .disabled(self.is_busy)
                .on_click(cx.listener(move |this, _: &bool, _, cx| this.toggle_file(at, cx)))
        });
        h_flex()
            .id((if is_first { "first" } else { "second" }, at))
            .role(Role::ListItem)
            .aria_label(format!("{} {name} no commit {number}", kind_name(change.kind)))
            .aria_selected(is_selected)
            .h(ui(ROW))
            .w_full()
            .px(ui(6.))
            .gap(ui(6.))
            .rounded(px(6.))
            .when(is_selected, |row| row.bg(colors.selected))
            .when(!is_selected, |row| row.hover(|row| row.bg(colors.hover)))
            .children(check)
            .child(
                div()
                    .flex_none()
                    .w(ui(12.))
                    .text_center()
                    .text_size(ui(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(kind_color(change.kind, cx))
                    .child(change.kind.letter()),
            )
            .child(div().flex_none().max_w_full().truncate().child(name))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.secondary)
                    .children(folder.map(|it| it.display().to_string())),
            )
            .children(file.count(is_first).map(|text| {
                div().flex_none().text_size(ui(12.)).text_color(colors.secondary).child(text)
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.select(at, cx);
            }))
            .test_support()
            .into_any_element()
    }
}
