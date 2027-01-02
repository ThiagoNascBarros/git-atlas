//! The panels under the toolbar and the sizes that the user gives them.

use gitatlas_core::config::Layout;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Styled as _, Window,
    component::{
        resizable::{ResizablePanel, ResizableState, h_resizable, resizable_panel, v_resizable},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};

use super::{HALF_GAP, RepositoryEvent, RepositoryView};
use crate::{
    theme::{colors, ui, ui_px},
    views::widgets::{card, gap_handle},
};

/// Below this width the references leave room for the rest, and buttons are only icons.
const NARROW: f32 = 1120.;

impl RepositoryView {
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// The sizes another tab left. Every repository shares them.
    pub fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if layout != self.layout {
            let as_tree = layout.files_as_tree;
            if as_tree != self.layout.files_as_tree {
                let of_commit = self.details.read(cx).files().clone();
                let compared = self.comparison.read(cx).files().clone();
                for files in [&self.files, &of_commit, &compared] {
                    files.update(cx, |files, cx| files.set_as_tree(as_tree, cx));
                }
            }
            if layout.diff_split != self.layout.diff_split {
                self.diff.update(cx, |diff, cx| diff.set_split(layout.diff_split, cx));
            }
            self.references.update(cx, |it, cx| it.set_closed(layout.closed_groups, cx));
            self.layout = layout;
            // Forgets the sizes of now, so that the new ones are used.
            self.columns = cx.new(|_| ResizableState::default());
            self.rows = cx.new(|_| ResizableState::default());
            cx.notify();
        }
    }

    /// A choice made in this repository that goes for all of them.
    pub fn change_layout(&mut self, change: impl FnOnce(&mut Layout), cx: &mut Context<Self>) {
        let mut layout = self.layout;
        change(&mut layout);
        self.set_layout(layout, cx);
        cx.emit(RepositoryEvent::Layout(layout));
    }

    pub(super) fn is_narrow(window: &Window, cx: &gpui_kit::App) -> bool {
        window.viewport_size().width < ui_px(NARROW, cx)
    }

    /// Keeps what the last drag left.
    fn resized(&mut self, window: &Window, cx: &mut Context<Self>) {
        let scale = f32::from(ui_px(1., cx));
        let size = |state: &Entity<ResizableState>, index: usize| {
            let size = state.read(cx).sizes().get(index)?;
            Some((f32::from(*size) / scale - HALF_GAP).round())
        };
        let mut layout = self.layout;
        if !Self::is_narrow(window, cx) {
            layout.references = size(&self.columns, 0).unwrap_or(layout.references);
        }
        layout.changes = size(&self.columns, 2).unwrap_or(layout.changes);
        if self.shows_diff {
            layout.diff = size(&self.rows, 1).unwrap_or(layout.diff);
        }
        if layout != self.layout {
            self.layout = layout;
            cx.emit(RepositoryEvent::Layout(layout));
        }
    }

    pub(super) fn render_panels(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let gap = ui(HALF_GAP);
        let narrow = Self::is_narrow(window, cx);
        let this = cx.weak_entity();
        let resized =
            move |_: &Entity<ResizableState>, window: &mut Window, cx: &mut gpui_kit::App| {
                this.update(cx, |this, cx| this.resized(window, cx)).ok();
            };
        let references =
            sized(self.layout.references, Layout::REFERENCES, cx).visible(!narrow).child(
                div()
                    .size_full()
                    .pr(gap)
                    .child(card("references", "Referências", cx).child(self.references.clone())),
            );
        let is_open = self.shows_diff;
        let (graph, seen, bisect) = if self.file.read(cx).subject().is_some() {
            (card("file", "Arquivo", cx).child(self.file.clone()), None, None)
        } else if self.reflog.read(cx).is_open() {
            (card("reflog-card", "Reflog", cx).child(self.reflog.clone()), None, None)
        } else {
            let graph = card("graph", "Histórico", cx).child(self.history.clone());
            (graph, self.render_seen(cx), self.render_bisect(cx))
        };
        let graph = resizable_panel().child(
            v_flex()
                .size_full()
                .gap(ui(HALF_GAP * 2.))
                .when(is_open, |it| it.pb(gap))
                .children(seen)
                .children(bisect)
                .child(div().flex_1().min_h_0().child(graph.bg(colors(cx).editor))),
        );
        let diff = sized(self.layout.diff, Layout::DIFF, cx).child(
            div()
                .size_full()
                .pt(gap)
                .child(card("diff", "Diferenças", cx).child(self.diff.clone())),
        );
        let center = v_resizable("center")
            .with_state(&self.rows)
            .with_handle_appearance(gap_handle())
            .on_resize(resized.clone())
            .child(graph)
            .when(is_open, |it| it.child(diff));
        let center = resizable_panel()
            .child(div().size_full().when(!narrow, |it| it.pl(gap)).pr(gap).child(center));
        let changes = sized(self.layout.changes, Layout::CHANGES, cx)
            .child(div().size_full().pl(gap).child(self.render_side(cx)));
        h_resizable("columns")
            .with_state(&self.columns)
            .with_handle_appearance(gap_handle())
            .on_resize(resized)
            .child(references)
            .child(center)
            .child(changes)
    }
}

/// A panel that keeps the size the user gave it.
fn sized(size: f32, (least, most): (f32, f32), cx: &gpui_kit::App) -> ResizablePanel {
    let outer = |size: f32| -> Pixels { ui_px(size + HALF_GAP, cx) };
    resizable_panel().size(outer(size)).size_range(outer(least)..outer(most)).fixed()
}
