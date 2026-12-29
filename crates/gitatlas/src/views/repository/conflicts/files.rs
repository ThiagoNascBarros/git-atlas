//! The list of files: the ones that wait and the ones that Git joined.

use std::ops::Range;

use gitatlas_core::vcs::git::Change;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        ActiveTheme as _, StyledExt as _, h_flex, scroll::ScrollableElement as _, tooltip::Tooltip,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::{ConflictsEvent, ConflictsView};
use crate::{
    theme::{colors, ui},
    views::{
        repository::files::{file_name, kind_color, kind_name},
        widgets::card,
    },
};

const ROW: f32 = 28.;

enum FileRow {
    Title(&'static str, usize),
    Waiting(usize),
    Other(usize),
}

impl ConflictsView {
    fn file_rows(&self) -> impl Iterator<Item = FileRow> + use<> {
        let (waiting, others) = (self.conflicted.len(), self.others.len());
        let joined = (others > 0).then_some(FileRow::Title("Sem conflito", others));
        [FileRow::Title("Em conflito", waiting)]
            .into_iter()
            .chain((0..waiting).map(FileRow::Waiting))
            .chain(joined)
            .chain((0..others).map(FileRow::Other))
    }

    pub(super) fn render_files(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = uniform_list(
            "conflict-files",
            self.file_rows().count(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                let rows: Vec<_> = this.file_rows().skip(range.start).take(range.len()).collect();
                rows.into_iter().map(|row| this.render_file_row(row, cx)).collect::<Vec<_>>()
            }),
        );
        card("conflicted-files", "Arquivos do conflito", cx).py(ui(6.)).child(
            div()
                .relative()
                .size_full()
                .child(list.track_scroll(&self.files_scroll).size_full())
                .vertical_scrollbar(&self.files_scroll),
        )
    }

    fn render_file_row(&self, row: FileRow, cx: &mut Context<Self>) -> AnyElement {
        let row = match row {
            FileRow::Title(title, count) => h_flex()
                .h(ui(ROW))
                .px(ui(6.))
                .text_size(ui(12.))
                .font_semibold()
                .text_color(colors(cx).secondary)
                .child(div().flex_1().child(title))
                .child(div().font_weight(gpui_kit::FontWeight::NORMAL).child(count.to_string()))
                .into_any_element(),
            FileRow::Waiting(index) => self.render_waiting(index, cx),
            FileRow::Other(index) => {
                let change = &self.others[index];
                let label = format!("Sem conflito: {}", file_name(&change.path));
                self.file_row(("joined", index), change, cx)
                    .aria_label(label)
                    .test_support()
                    .into_any_element()
            }
        };
        div().w_full().px(ui(6.)).child(row).into_any_element()
    }

    fn file_row(
        &self,
        id: (&'static str, usize),
        change: &Change,
        cx: &Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let full = change.path.display().to_string();
        h_flex()
            .id(id)
            .role(Role::Row)
            .h(ui(ROW))
            .w_full()
            .px(ui(6.))
            .gap(ui(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
            .child(
                div()
                    .flex_none()
                    .w(ui(12.))
                    .text_center()
                    .text_size(ui(11.))
                    .font_semibold()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(kind_color(change.kind, cx))
                    .child(change.kind.letter()),
            )
            .child(div().flex_1().min_w_0().truncate().child(file_name(&change.path)))
    }

    fn render_waiting(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let change = &self.conflicted[index];
        let colors = colors(cx);
        let path = change.path.clone();
        let is_selected = self.selected.as_ref() == Some(&path);
        let note = self.notes.get(&path).map(|note| note.text());
        let mut label = format!("{} {}", kind_name(change.kind), file_name(&path));
        if let Some(note) = &note {
            label = format!("{label}: {note}");
        }
        self.file_row(("conflicted", index), change, cx)
            .aria_label(label)
            .aria_selected(is_selected)
            .tab_index(0)
            .cursor_pointer()
            .focus_visible(|it| it.border_color(colors.focus))
            .when(is_selected, |row| row.bg(colors.selected))
            .when(!is_selected, |row| row.hover(|row| row.bg(colors.hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.selected.as_ref() != Some(&path) {
                    cx.emit(ConflictsEvent::Open(path.clone()));
                }
            }))
            .children(note.map(|note| {
                div()
                    .flex_none()
                    .text_size(ui(12.))
                    .text_color(if is_selected { colors.text } else { colors.secondary })
                    .child(note)
            }))
            .test_support()
            .into_any_element()
    }
}
