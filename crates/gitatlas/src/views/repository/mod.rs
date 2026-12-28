//! A repository: what can be done, its references, its history and its changes.

pub mod details;
pub mod files;
pub mod history;
mod side;
mod status_bar;
mod toolbar;

use gitatlas_core::{
    config::{Layout, ThemeChoice},
    vcs::git::{GitVersion, Status},
};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Pixels,
    Render, Styled as _, Window,
    component::{
        resizable::{ResizablePanel, ResizableState, h_resizable, resizable_panel, v_resizable},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

pub use self::side::SideTab;
use self::{
    details::DetailsView,
    files::{FilesView, Section, SectionKind},
    history::HistoryView,
};
use super::widgets::{card, empty, gap_handle};
use crate::theme::{colors, ui, ui_px};

/// Below this width the references leave room for the rest, and buttons are only icons.
const NARROW: f32 = 1120.;
/// Half of the gap between two panels: each one has its half.
const HALF_GAP: f32 = 3.;

#[derive(Debug, Clone, PartialEq)]
pub enum RepositoryEvent {
    /// The user changed the size of a panel.
    Layout(Layout),
    Theme(ThemeChoice),
    Settings,
}

pub struct RepositoryView {
    name: String,
    status: Status,
    history: Entity<HistoryView>,
    side: SideTab,
    /// What no commit has yet.
    files: Entity<FilesView>,
    details: Entity<DetailsView>,
    /// The version of a Git that is too old to write with.
    read_only: Option<GitVersion>,
    layout: Layout,
    columns: Entity<ResizableState>,
    rows: Entity<ResizableState>,
}

impl EventEmitter<RepositoryEvent> for RepositoryView {}

impl RepositoryView {
    pub fn new(name: String, status: Status, layout: Layout, cx: &mut Context<Self>) -> Self {
        let as_tree = layout.files_as_tree;
        let mut this = Self {
            name,
            status: Status::default(),
            history: cx.new(HistoryView::new),
            side: SideTab::default(),
            files: cx.new(|cx| FilesView::new(as_tree, cx)),
            details: cx.new(|cx| DetailsView::new(as_tree, cx)),
            read_only: None,
            layout,
            columns: cx.new(|_| ResizableState::default()),
            rows: cx.new(|_| ResizableState::default()),
        };
        this.set_status(status, cx);
        this
    }

    pub fn set_status(&mut self, status: Status, cx: &mut Context<Self>) {
        let sections = [
            (SectionKind::Conflicts, &status.conflicts),
            (SectionKind::Unstaged, &status.changes),
            (SectionKind::Staged, &status.staged),
        ];
        // The two that files move between are always there. A conflict is an exception.
        let sections = sections
            .into_iter()
            .filter(|(kind, files)| *kind != SectionKind::Conflicts || !files.is_empty())
            .map(|(kind, files)| Section { kind, files: files.clone() });
        let sections = sections.collect();
        self.files.update(cx, |files, cx| files.set(sections, cx));
        self.status = status;
        cx.notify();
    }

    pub fn files(&self) -> &Entity<FilesView> {
        &self.files
    }

    pub fn details(&self) -> &Entity<DetailsView> {
        &self.details
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn history(&self) -> &Entity<HistoryView> {
        &self.history
    }

    pub fn set_read_only(&mut self, version: Option<GitVersion>, cx: &mut Context<Self>) {
        self.read_only = version;
        cx.notify();
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// The sizes another tab left. Every repository shares them.
    pub fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if layout != self.layout {
            let as_tree = layout.files_as_tree;
            if as_tree != self.layout.files_as_tree {
                let of_commit = self.details.read(cx).files().clone();
                for files in [&self.files, &of_commit] {
                    files.update(cx, |files, cx| files.set_as_tree(as_tree, cx));
                }
            }
            self.layout = layout;
            // Forgets the sizes of now, so that the new ones are used.
            self.columns = cx.new(|_| ResizableState::default());
            self.rows = cx.new(|_| ResizableState::default());
            cx.notify();
        }
    }

    fn is_narrow(window: &Window, cx: &gpui_kit::App) -> bool {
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
        layout.diff = size(&self.rows, 1).unwrap_or(layout.diff);
        if layout != self.layout {
            self.layout = layout;
            cx.emit(RepositoryEvent::Layout(layout));
        }
    }

    fn render_panels(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let gap = ui(HALF_GAP);
        let narrow = Self::is_narrow(window, cx);
        let this = cx.weak_entity();
        let resized =
            move |_: &Entity<ResizableState>, window: &mut Window, cx: &mut gpui_kit::App| {
                this.update(cx, |this, cx| this.resized(window, cx)).ok();
            };
        let references = sized(self.layout.references, Layout::REFERENCES, cx)
            .visible(!narrow)
            .child(div().size_full().pr(gap).child(
                card("references", "Referências", cx).child(empty("Nenhuma referência", cx)),
            ));
        let graph = resizable_panel().child(div().size_full().pb(gap).child(
            card("graph", "Histórico", cx).bg(colors(cx).editor).child(self.history.clone()),
        ));
        let diff = sized(self.layout.diff, Layout::DIFF, cx).child(
            div().size_full().pt(gap).child(
                card("diff", "Diferenças", cx)
                    .child(empty("Escolha um arquivo para ver o que mudou.", cx)),
            ),
        );
        let center = v_resizable("center")
            .with_state(&self.rows)
            .with_handle_appearance(gap_handle())
            .on_resize(resized.clone())
            .child(graph)
            .child(diff);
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

impl Render for RepositoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = Self::is_narrow(window, cx);
        v_flex()
            .size_full()
            .child(self.render_toolbar(narrow, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(8.))
                    .pt(ui(HALF_GAP * 2.))
                    .child(self.render_panels(window, cx)),
            )
            .child(self.render_status_bar(cx))
    }
}
