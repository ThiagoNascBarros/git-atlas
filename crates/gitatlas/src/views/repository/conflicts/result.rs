//! The result, that can be written in.

use std::{ops::Range, path::Path, rc::Rc};

use gitatlas_core::vcs::git::Merge;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Styled as _, Subscription, Window,
    component::{
        ActiveTheme as _,
        input::{
            Editor, EditorState, InputEvent, LineDecoration, LineDecorationCollection,
            LineDecorationProvider, RopeExt as _,
        },
    },
    px,
};

use super::{ConflictsView, LINES_ABOVE, Mark, content::language_of};

pub(super) struct ResultPane {
    pub editor: Entity<EditorState>,
    marks: LineDecorationCollection,
    _subscription: Subscription,
}

#[derive(Default)]
struct Marks(Vec<(Range<usize>, Mark)>);

impl Marks {
    fn new(merge: &Merge) -> Self {
        let regions = merge.regions().iter();
        Self(regions.filter_map(|it| Some((it.result.clone(), Mark::of(it)?))).collect())
    }
}

impl LineDecorationProvider for Marks {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let mut found = Vec::new();
        for (lines, mark) in &self.0 {
            let shown = lines.start.max(rows.start)..lines.end.min(rows.end);
            let color = mark.color(cx);
            found.extend(shown.map(|row| LineDecoration::new(row).with_background(color)));
        }
        found
    }
}

impl ResultPane {
    pub fn new(
        path: &Path,
        merge: &Merge,
        window: &mut Window,
        cx: &mut Context<ConflictsView>,
    ) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language_of(path))
                .line_number(true)
                .soft_wrap(false)
                .default_value(merge.text())
        });
        let marks = Rc::new(Marks::new(merge));
        let marks =
            editor.update(cx, |editor, cx| editor.create_line_decorations_collection(marks, cx));
        let subscription = cx.subscribe(&editor, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.after_edit(cx);
            }
        });
        Self { editor, marks, _subscription: subscription }
    }

    pub fn mark(&self, merge: &Merge, cx: &mut App) {
        self.marks.set_provider(Rc::new(Marks::new(merge)), cx);
    }

    /// Puts the cursor on a line, near the top.
    pub fn go_to(&self, line: usize, cx: &mut App) {
        self.editor.update(cx, |editor, cx| {
            let line = line.min(editor.text().lines_len().saturating_sub(1));
            let start = editor.text().line_start_offset(line);
            editor.set_selected_range(start..start, cx);
            let height = editor.line_height().unwrap_or(px(20.));
            let above = line.saturating_sub(LINES_ABOVE);
            editor.set_scroll_offset(gpui_kit::point(px(0.), height * -(above as f32)), cx);
        });
    }

    /// Changes only the part of the text that is different, so that undoing brings it back and the
    /// rest stays where it is.
    pub fn write(&self, text: &str, window: &mut Window, cx: &mut App) {
        let old = self.editor.read(cx).value();
        let same = |(old, new): &(char, char)| old == new;
        let length = |(it, _): (char, char)| it.len_utf8();
        let prefix: usize = old.chars().zip(text.chars()).take_while(same).map(length).sum();
        let (old_rest, new_rest) = (&old[prefix..], &text[prefix..]);
        let ends = old_rest.chars().rev().zip(new_rest.chars().rev());
        let suffix: usize = ends.take_while(same).map(length).sum();
        let range = prefix..old.len() - suffix;
        let new = new_rest[..new_rest.len() - suffix].to_owned();
        if range.is_empty() && new.is_empty() {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(range, cx);
            editor.replace(new, window, cx);
        });
    }

    pub fn render(&self, is_read_only: bool, cx: &App) -> impl IntoElement + use<> {
        Editor::new(&self.editor)
            .h_full()
            .appearance(false)
            .readonly(is_read_only)
            .aria_label("Texto do resultado")
            .text_size(cx.theme().mono_font_size)
    }
}
