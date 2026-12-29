//! What changed in the selected file, on the right, with where each piece goes.

use gitatlas_core::vcs::git::{PieceKind, Pieces};
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        ActiveTheme as _, Disableable as _, checkbox::Checkbox, h_flex,
        scroll::ScrollableElement as _,
    },
    div, list,
    prelude::FluentBuilder as _,
};

use super::SplitView;
use crate::{
    theme::{colors, ui},
    views::{
        repository::files::file_name,
        widgets::{card, empty},
    },
};

/// More than this in one line is not something that a person wrote.
const LONGEST: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Row {
    Title(usize),
    Line { piece: usize, line: usize },
}

pub(super) fn rows(pieces: &Pieces) -> Vec<Row> {
    let of = |(piece, it): (usize, &gitatlas_core::vcs::git::Piece)| {
        let lines = (0..it.lines.len()).map(move |line| Row::Line { piece, line });
        std::iter::once(Row::Title(piece)).chain(lines)
    };
    pieces.pieces.iter().enumerate().flat_map(of).collect()
}

impl SplitView {
    pub(super) fn render_pieces(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let card = card("split-pieces", "Trechos do arquivo", cx).bg(colors.editor);
        let Some(file) = self.files.get(self.selected) else {
            return card.child(empty("Este commit não tem arquivos.", cx));
        };
        let path = &file.change.path;
        let folder = path.parent().map(|it| it.display().to_string());
        let title = h_flex()
            .flex_none()
            .h(ui(44.))
            .px(ui(12.))
            .gap(ui(8.))
            .bg(colors.panel)
            .border_b_1()
            .border_color(colors.border)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(file_name(path)))
            .child(div().min_w_0().truncate().text_color(colors.secondary).children(folder));
        let content = match &file.pieces {
            None => div().into_any_element(),
            Some(pieces) if pieces.pieces.is_empty() => {
                empty("Este arquivo só pode ir inteiro para um dos commits.", cx).into_any_element()
            }
            Some(_) => {
                let rows =
                    list(self.list.clone(), cx.processor(|it, at, _, cx| it.render_row(at, cx)));
                div()
                    .relative()
                    .size_full()
                    .child(rows.size_full())
                    .vertical_scrollbar(&self.list)
                    .into_any_element()
            }
        };
        card.child(title).child(div().flex_1().min_h_0().child(content))
    }

    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let file = &self.files[self.selected];
        match (self.rows.get(at), &file.pieces) {
            (Some(Row::Title(piece)), _) => self.render_title(*piece, file.has(*piece), cx),
            (Some(Row::Line { piece, line }), Some(pieces)) => {
                let line = &pieces.pieces[*piece].lines[*line];
                render_line(line.kind, line.number, &line.text, cx)
            }
            _ => div().into_any_element(),
        }
    }

    fn render_title(&self, piece: usize, goes: bool, cx: &mut Context<Self>) -> AnyElement {
        let colors = colors(cx);
        let name = format!("Trecho {}", piece + 1);
        let place = if goes { "vai no commit 1" } else { "vai no commit 2" };
        h_flex()
            .id(("piece", piece))
            .role(Role::Heading)
            .aria_label(format!("{name} {place}"))
            .w_full()
            .h(ui(28.))
            .px(ui(6.))
            .gap(ui(8.))
            .bg(colors.panel)
            .child(
                Checkbox::new(("piece-goes-first", piece))
                    .accessibility_label(format!("{name} no commit 1"))
                    .checked(goes)
                    .disabled(self.is_busy)
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        this.toggle_piece(piece, cx);
                    })),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
            .child(div().text_color(colors.secondary).child(place))
            .test_support()
            .into_any_element()
    }
}

fn render_line(
    kind: PieceKind,
    number: usize,
    text: &str,
    cx: &mut Context<SplitView>,
) -> AnyElement {
    let colors = colors(cx);
    let (sign, color) = match kind {
        PieceKind::Same => ("", None),
        PieceKind::Old => ("-", Some(colors.danger)),
        PieceKind::New => ("+", Some(colors.success)),
    };
    let text: String = text.trim_end_matches('\r').replace('\t', "    ");
    let text = match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    };
    h_flex()
        .w_full()
        .min_h(ui(20.))
        .items_start()
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(cx.theme().mono_font_size)
        .line_height(ui(20.))
        .when_some(color, |row, color| row.bg(color.opacity(0.16)))
        .child(
            div()
                .flex_none()
                .w(ui(52.))
                .text_right()
                .text_color(colors.secondary)
                .child(number.to_string()),
        )
        .child(div().flex_none().w(ui(40.)).pr(ui(8.)).text_right().child(sign))
        .child(div().flex_1().min_w_0().pr(ui(12.)).child(text))
        .into_any_element()
}
