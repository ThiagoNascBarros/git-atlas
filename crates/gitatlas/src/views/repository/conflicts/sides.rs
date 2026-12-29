//! The versions side by side, with a box for each conflict and one for each line of it.

use std::ops::Range;

use gitatlas_core::vcs::git::{MergeSide, Picked, Region};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, ScrollEvent,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        scroll::ScrollableElement as _,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::{ConflictsView, Mark, Row, content::Lines, pane_title};
use crate::{
    theme::{colors, ui},
    views::widgets::card,
};

const ROW: f32 = 20.;
/// Where the boxes are, and then the numbers of the lines.
const BOXES: f32 = 28.;
const NUMBERS: f32 = 44.;
/// How wide a letter is, for each unit of the size of the text.
const LETTER: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Current,
    Base,
    Incoming,
}

impl Column {
    fn name(self) -> &'static str {
        match self {
            Self::Current => "Atual",
            Self::Base => "Base",
            Self::Incoming => "Entrada",
        }
    }

    fn side(self) -> Option<MergeSide> {
        match self {
            Self::Current => Some(MergeSide::Current),
            Self::Base => None,
            Self::Incoming => Some(MergeSide::Incoming),
        }
    }

    fn line(self, row: &Row) -> Option<usize> {
        match (*row, self) {
            (Row::Title { .. }, _) => None,
            (Row::Line { current, .. }, Self::Current) => current,
            (Row::Line { base, .. }, Self::Base) => base,
            (Row::Line { incoming, .. }, Self::Incoming) => incoming,
        }
    }
}

impl ConflictsView {
    fn columns(&self) -> Vec<Column> {
        match self.shows_base {
            true => vec![Column::Current, Column::Base, Column::Incoming],
            false => vec![Column::Current, Column::Incoming],
        }
    }

    fn lines(&self, column: Column) -> Option<&Lines> {
        let sides = &self.text()?.sides;
        Some(match column {
            Column::Current => &sides.current,
            Column::Base => &sides.base,
            Column::Incoming => &sides.incoming,
        })
    }

    fn render_heading(&self, column: Column, cx: &mut Context<Self>) -> AnyElement {
        let about = self.open_file().map(|file| match column {
            Column::Current => file.names.current.clone(),
            Column::Base => "o que as duas tinham antes".to_owned(),
            Column::Incoming => file.names.incoming.clone(),
        });
        let about = about.unwrap_or_default();
        let id = SharedString::from(format!("side-{}", column.name()));
        let label = format!("{}: {about}", column.name());
        let is_locked = self.is_read_only;
        let accept = column.side().map(|side| {
            Button::new(SharedString::from(format!("accept-{}", column.name())))
                .ghost()
                .small()
                .label("Aceitar tudo")
                .accessibility_label(format!("Aceitar tudo de {}", column.name()))
                .tooltip("Em todos os conflitos do arquivo")
                .disabled(is_locked)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(window, cx, |merge| merge.pick_all(side));
                }))
        });
        div()
            .id(id)
            .aria_label(label)
            .flex_1()
            .min_w_0()
            .child(pane_title(column.name(), about, cx).children(accept))
            .test_support()
            .into_any_element()
    }

    pub(super) fn render_sides(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let columns = self.columns();
        let border = colors(cx).border;
        let headings: Vec<_> =
            columns.iter().map(|column| self.render_heading(*column, cx)).collect();
        let headings = headings.into_iter().enumerate().map(|(at, heading)| {
            h_flex()
                .flex_1()
                .min_w_0()
                .when(at > 0, |it| it.border_l_1().border_color(border))
                .child(heading)
        });
        let widest = columns.iter().filter_map(|it| self.lines(*it)).map(|it| it.width).max();
        let size = cx.theme().mono_font_size;
        let widest = size * LETTER * (widest.unwrap_or_default() + 2) as f32;
        let rows = self.open.as_ref().map_or(0, |open| open.rows.len());
        let list = uniform_list(
            "conflict-rows",
            rows,
            cx.processor(|this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
        );
        let across = self.across.clone();
        card("conflict-sides", "Versões em conflito", cx)
            .child(h_flex().flex_none().w_full().children(headings))
            .child(
                div()
                    .id("conflict-lines")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .bg(colors(cx).editor)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(size)
                    .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
                        let delta = event.delta.pixel_delta(px(ROW));
                        let moved = if event.modifiers.shift { delta.x + delta.y } else { delta.x };
                        if moved != px(0.) {
                            let mut offset = across.offset();
                            offset.x = (offset.x + moved).clamp(-across.max_offset().x, px(0.));
                            across.set_offset(offset);
                            cx.notify();
                        }
                    }))
                    .child(list.track_scroll(&self.scroll).size_full())
                    .vertical_scrollbar(&self.scroll),
            )
            // As wide as one of the columns, so that its bar goes as far as the lines do.
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(ui(10.))
                    .bg(colors(cx).editor)
                    .child(
                        div()
                            .id("conflict-across")
                            .size_full()
                            .overflow_x_scroll()
                            .track_scroll(&self.across)
                            .child(div().h(px(1.)).w(widest * columns.len() as f32).flex_none()),
                    )
                    .horizontal_scrollbar(&self.across),
            )
    }

    fn render_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(open) = &self.open else { return Vec::new() };
        let rows = &open.rows[range.start.min(open.rows.len())..range.end.min(open.rows.len())];
        let columns = self.columns();
        let mut drawn: Vec<Vec<AnyElement>> = rows.iter().map(|_| Vec::new()).collect();
        for column in columns {
            let Some(lines) = self.lines(column) else { continue };
            let mut shown = rows.iter().filter_map(|row| column.line(row));
            let first = shown.next().unwrap_or_default();
            let last = shown.next_back().unwrap_or(first);
            let theme = cx.theme().highlight_theme.clone();
            let styled = lines.styled(first..last + 1, &*theme);
            let mut styled = styled.into_iter();
            for (row, cells) in rows.iter().zip(&mut drawn) {
                // The lines of a side go one after the other, whatever is between them.
                let line = column.line(row).and_then(|_| styled.next());
                let line = line.map(|(text, colors)| StyledText::new(text).with_highlights(colors));
                cells.push(self.render_cell(column, row, line, cx));
            }
        }
        let rows = drawn.into_iter();
        rows.map(|cells| h_flex().h(ui(ROW)).w_full().children(cells).into_any_element()).collect()
    }

    fn render_cell(
        &self,
        column: Column,
        row: &Row,
        line: Option<StyledText>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let (Row::Title { region: index, .. } | Row::Line { region: index, .. }) = *row;
        let Some(region) = self.merge().and_then(|merge| merge.regions().get(index)) else {
            return div().into_any_element();
        };
        let mark = Mark::of(region);
        let is_conflict = matches!(mark, Some(Mark::Pending | Mark::Solved));
        let is_at = self.open.as_ref().is_some_and(|open| open.at == Some(index));
        let number = column.line(row);
        let is_title = matches!(row, Row::Title { .. });
        // A line that the other side changed is like any other in this one.
        let is_changed = is_conflict
            || match column.side() {
                Some(side) => region.changed_by(side),
                None => false,
            };
        let background = match mark {
            _ if number.is_none() && !is_title => Some(colors.panel),
            Some(mark) if is_changed => Some(mark.color(cx)),
            _ => None,
        };
        let all = self.merge().map_or(0, |merge| merge.conflicts().count());
        let secondary = colors.secondary;
        let offset = self.across.offset().x;
        let content =
            match *row {
                Row::Title { number, .. } => div()
                    .flex_1()
                    .pl(ui(6.))
                    .font_family(cx.theme().font_family.clone())
                    .text_size(ui(12.))
                    .font_semibold()
                    .child(format!("Conflito {number} de {all}"))
                    .into_any_element(),
                Row::Line { .. } => {
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(
                            div()
                                .flex_none()
                                .w(ui(NUMBERS))
                                .pr(ui(12.))
                                .text_right()
                                .text_color(secondary)
                                .children(number.map(|it| (it + 1).to_string())),
                        )
                        .child(div().flex_1().min_w_0().h_full().overflow_hidden().child(
                            div().relative().left(offset).whitespace_nowrap().children(line),
                        ))
                        .into_any_element()
                }
            };
        h_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(column != Column::Current, |it| it.border_l_1().border_color(colors.border))
            .when_some(background, |it, color| it.bg(color))
            .child(
                h_flex()
                    .flex_none()
                    .w(ui(BOXES))
                    .h_full()
                    .justify_center()
                    .border_l_2()
                    .border_color(match is_at && is_conflict {
                        true => colors.conflict,
                        false => gpui_kit::transparent_black(),
                    })
                    .children(self.render_box(column, row, region, cx)),
            )
            .child(content)
            .into_any_element()
    }

    fn render_box(
        &self,
        column: Column,
        row: &Row,
        region: &Region,
        cx: &mut Context<Self>,
    ) -> Option<Checkbox> {
        let (Row::Title { region: index, .. } | Row::Line { region: index, .. }) = *row;
        Mark::of(region).filter(|mark| *mark != Mark::Joined)?;
        let name = column.name();
        let id = |what: &str, at: usize| SharedString::from(format!("{what}-{name}-{at}"));
        let is_locked = self.is_read_only;
        match (*row, column.side()) {
            (Row::Title { number, .. }, Some(side)) => {
                let picked = region.picked(side);
                Some(
                    Checkbox::new(id("side", index))
                        .accessibility_label(format!("{name} no conflito {number}"))
                        .tooltip("Usar o trecho inteiro. Os dois lados entram na ordem dos cliques")
                        .checked(picked == Picked::All)
                        .indeterminate(picked == Picked::Some)
                        .disabled(is_locked)
                        .on_click(cx.listener(move |this, _: &bool, window, cx| {
                            this.change(window, cx, |merge| merge.toggle(index, side));
                        })),
                )
            }
            (Row::Title { number, .. }, None) => Some(
                Checkbox::new(id("side", index))
                    .accessibility_label(format!("Base no conflito {number}"))
                    .tooltip("Deixar como estava antes das duas mudanças")
                    .checked(region.by_hand)
                    .disabled(is_locked || !(region.is_pending() || region.by_hand))
                    .on_click(cx.listener(move |this, _: &bool, window, cx| {
                        this.change(window, cx, |merge| merge.toggle_by_hand(index));
                    })),
            ),
            (Row::Line { .. }, Some(side)) => {
                let line = column.line(row)?;
                Some(
                    Checkbox::new(id("line", line))
                        .accessibility_label(format!("Linha {} de {name}", line + 1))
                        .checked(region.has_line(side, line))
                        .disabled(is_locked)
                        .on_click(cx.listener(move |this, _: &bool, window, cx| {
                            this.change(window, cx, |merge| merge.toggle_line(index, side, line));
                        })),
                )
            }
            (Row::Line { .. }, None) => None,
        }
    }
}
