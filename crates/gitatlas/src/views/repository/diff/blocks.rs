//! Only some of the changes: a block of them, or the lines that are selected.

use gitatlas_core::vcs::git::{Block, ChangeKind, DiffSource, LineAction, Lines};
use gpui_kit::{
    AnyElement, App, Context, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, WeakEntity,
    component::{
        Sizable as _,
        button::{Button, ButtonVariants as _},
        diff::{Diff, DiffAnnotation, DiffLinePosition, DiffLineRange, DiffMode, DiffSide},
        h_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{DiffContent, DiffPanelEvent, DiffView};
use crate::theme::{colors, ui};

/// With more than this, going one by one makes no sense, and the buttons would take time to draw.
const MOST_BLOCKS: usize = 1_000;

/// The changed lines of the blocks that a selection covers.
fn selected_lines(blocks: &[Block], range: &DiffLineRange, mode: DiffMode) -> Lines {
    let mut lines = Lines::default();
    let (start, end) = (range.start().min(range.end()), range.start().max(range.end()));
    if range.side() == range.end_side() {
        let chosen = |side: &std::ops::Range<usize>| {
            side.clone().filter(|line| (start..=end).contains(line)).collect::<Vec<_>>()
        };
        for block in blocks {
            let (mine, other) = match range.side() {
                DiffSide::Original => (&block.old, &block.new),
                DiffSide::Modified => (&block.new, &block.old),
            };
            let mine_lines = chosen(mine);
            // Side by side, a line goes with the one it is next to: it takes its place.
            let pairs: Vec<usize> = match mode {
                DiffMode::Split => mine_lines
                    .iter()
                    .map(|line| other.start + line - mine.start)
                    .filter(|line| other.contains(line))
                    .collect(),
                _ => Vec::new(),
            };
            let (old, new) = match range.side() {
                DiffSide::Original => (mine_lines, pairs),
                DiffSide::Modified => (pairs, mine_lines),
            };
            lines.old.extend(old);
            lines.new.extend(new);
        }
        return lines;
    }
    // From one side to the other, in one column: what is between them in the order of the patch,
    // where each block has the lines that left before the ones that came.
    let place = |side: DiffSide, line: usize| {
        let mut shift = 0isize;
        for block in blocks {
            let limit = if side == DiffSide::Original { block.old.start } else { block.new.start };
            if line < limit {
                break;
            }
            match side {
                DiffSide::Original if block.old.contains(&line) => {
                    return (block.new.start, 0, line);
                }
                DiffSide::Modified if block.new.contains(&line) => {
                    return (block.new.start, 1, line);
                }
                _ => shift = block.new.end as isize - block.old.end as isize,
            }
        }
        let line = match side {
            DiffSide::Original => line.saturating_add_signed(shift),
            DiffSide::Modified => line,
        };
        (line, 0, 0)
    };
    let mut ends = [place(range.side(), range.start()), place(range.end_side(), range.end())];
    ends.sort_unstable();
    let is_inside = |place| ends[0] <= place && place <= ends[1];
    for block in blocks {
        let start = block.new.start;
        lines.old.extend(block.old.clone().filter(|line| is_inside((start, 0, *line))));
        lines.new.extend(block.new.clone().filter(|line| is_inside((start, 1, *line))));
    }
    lines
}

impl DiffView {
    /// What can be done with some of the lines on screen. `None` when nothing can.
    fn line_action(&self) -> Option<LineAction> {
        // Without the spaces, the lines on screen are not the ones of the file.
        if self.is_read_only || self.ignore_spaces {
            return None;
        }
        match self.source.as_ref()? {
            DiffSource::Staged(_) => Some(LineAction::Unstage),
            DiffSource::Unstaged(it) if it.kind != ChangeKind::Conflicted => {
                Some(LineAction::Stage)
            }
            _ => None,
        }
    }

    /// All that can be done, starting with the most common.
    fn line_actions(&self) -> Vec<LineAction> {
        match self.line_action() {
            Some(LineAction::Stage) => vec![LineAction::Stage, LineAction::Discard],
            action => action.into_iter().collect(),
        }
    }

    /// Selects lines, as a drag over their numbers does.
    pub fn select_lines(&mut self, range: DiffLineRange, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.set_selected_lines(Some(range), cx));
        cx.notify();
    }

    fn apply(&mut self, action: LineAction, lines: Lines, cx: &mut Context<Self>) {
        if let (Some(source), DiffContent::Lines { patch, .. }) = (&self.source, &self.content) {
            cx.emit(DiffPanelEvent::Apply {
                source: source.clone(),
                action,
                shown: patch.clone(),
                lines,
            });
        }
        self.state.update(cx, |state, cx| state.set_selected_lines(None, cx));
        cx.notify();
    }

    /// "Preparar 2 linhas", while there are lines selected.
    pub(super) fn render_selection(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let actions = self.line_actions();
        let DiffContent::Lines { blocks, .. } = &self.content else { return None };
        let state = self.state.read(cx);
        let range = state.selected_lines()?;
        let lines = selected_lines(blocks, &range, state.mode());
        let count = match range.side() == range.end_side() {
            true if range.side() == DiffSide::Original => lines.old.len(),
            true => lines.new.len(),
            false => lines.old.len() + lines.new.len(),
        };
        let what = match count {
            0 => return None,
            1 => "1 linha".to_owned(),
            count => format!("{count} linhas"),
        };
        // The first is the main one, at the end of the row.
        let buttons = actions.into_iter().enumerate().rev().map(|(index, action)| {
            let (label, lines) = (format!("{} {what}", verb(action)), lines.clone());
            Button::new(("selected-lines", index))
                .when(index == 0, |button| button.primary())
                .small()
                .h(ui(24.))
                .label(label.clone())
                .accessibility_label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.apply(action, lines.clone(), cx)))
        });
        let buttons: Vec<_> = buttons.collect();
        (!buttons.is_empty())
            .then(|| h_flex().flex_none().gap(ui(6.)).children(buttons).into_any_element())
    }

    /// Puts a row with a button above each block.
    pub(super) fn with_buttons(&self, diff: Diff, cx: &mut Context<Self>) -> Diff {
        let actions = self.line_actions();
        if actions.is_empty() {
            return diff;
        }
        let DiffContent::Lines { files, blocks, .. } = &self.content else { return diff };
        let Some(path) = files.first().map(|file| file.path().clone()) else { return diff };
        if blocks.len() > MOST_BLOCKS {
            return diff;
        }
        let annotations = blocks.iter().enumerate().map(|(index, block)| {
            // Below the line before the block, so above it.
            match block.new.start {
                0 | 1 => DiffAnnotation::file(("block", index), path.clone()),
                line => {
                    let place = DiffLinePosition::new(path.clone(), DiffSide::Modified, line - 1);
                    DiffAnnotation::line(("block", index), place)
                }
            }
        });
        let (this, count) = (cx.weak_entity(), blocks.len());
        diff.annotations(annotations.collect::<Vec<_>>()).render_annotation(
            move |annotation, _, cx| {
                let ElementId::NamedInteger(_, index) = annotation.id() else { return div() };
                render_block(*index as usize, count, &actions, &this, cx)
            },
        )
    }
}

fn verb(action: LineAction) -> &'static str {
    match action {
        LineAction::Stage => "Preparar",
        LineAction::Unstage => "Retirar",
        LineAction::Discard => "Descartar",
    }
}

fn render_block(
    index: usize,
    count: usize,
    actions: &[LineAction],
    view: &WeakEntity<DiffView>,
    cx: &App,
) -> gpui_kit::Div {
    let buttons = actions.iter().map(|&action| {
        let (label, view) = (format!("{} trecho", verb(action)), view.clone());
        Button::new(verb(action))
            .xsmall()
            .h(ui(22.))
            .label(label.clone())
            .accessibility_label(format!("{label} {}", index + 1))
            .on_click(move |_, _, cx| {
                view.update(cx, |view, cx| {
                    let DiffContent::Lines { blocks, .. } = &view.content else { return };
                    if let Some(lines) = blocks.get(index).map(Lines::from) {
                        view.apply(action, lines, cx);
                    }
                })
                .ok();
            })
    });
    let title = format!("Trecho {} de {count}", index + 1);
    // The kit leaves more room than a row of small buttons needs.
    div().child(
        h_flex()
            .id(("block-row", index))
            .my(px(-8.))
            .gap(ui(8.))
            .child(div().text_size(ui(12.)).text_color(colors(cx).secondary).child(title))
            .children(buttons),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(old: &[usize], new: &[usize]) -> Lines {
        Lines { old: old.iter().copied().collect(), new: new.iter().copied().collect() }
    }

    /// Line 2 changed, two lines came after the 4th and the 6th left.
    fn blocks() -> Vec<Block> {
        vec![
            Block { old: 2..3, new: 2..3 },
            Block { old: 5..5, new: 5..7 },
            Block { old: 6..7, new: 8..8 },
        ]
    }

    #[test]
    fn a_selection_on_one_side_takes_its_pairs_when_side_by_side() {
        let range = DiffLineRange::new("a", DiffSide::Modified, 5, 1);
        assert_eq!(selected_lines(&blocks(), &range, DiffMode::Split), lines(&[2], &[2, 5]));
        assert_eq!(selected_lines(&blocks(), &range, DiffMode::Unified), lines(&[], &[2, 5]));
        let range = DiffLineRange::new("a", DiffSide::Original, 1, 9);
        assert_eq!(selected_lines(&blocks(), &range, DiffMode::Split), lines(&[2, 6], &[2]));
    }

    #[test]
    fn a_selection_across_sides_follows_the_patch() {
        let across = |start, end| {
            DiffLineRange::new("a", DiffSide::Original, start, end)
                .with_end_side(DiffSide::Modified)
        };
        let unified = DiffMode::Unified;
        assert_eq!(selected_lines(&blocks(), &across(2, 2), unified), lines(&[2], &[2]));
        assert_eq!(selected_lines(&blocks(), &across(2, 5), unified), lines(&[2], &[2, 5]));
        // From line 6 of before, up to line 5 of now.
        assert_eq!(selected_lines(&blocks(), &across(6, 5), unified), lines(&[6], &[5, 6]));
        assert_eq!(selected_lines(&blocks(), &across(3, 4), unified), lines(&[], &[]));
    }
}
