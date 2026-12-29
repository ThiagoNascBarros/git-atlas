//! A repository: what can be done, its references, its history and its changes.

mod bisect;
pub mod commit_box;
pub mod details;
pub mod diff;
pub mod file;
pub mod files;
pub mod history;
mod hook;
pub mod menu;
pub mod references;
pub mod reflog;
mod seal;
pub mod search;
pub mod seen;
mod server;
mod side;
mod status_bar;
pub mod submodule;
mod toolbar;
mod tools;

use gitatlas_core::{
    config::{Layout, ThemeChoice},
    vcs::git::{GitVersion, PullMode, References, Status},
};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Pixels, Render, Styled as _, Window,
    component::{
        resizable::{ResizablePanel, ResizableState, h_resizable, resizable_panel, v_resizable},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use self::{
    commit_box::{CommitBox, CommitEvent},
    details::{DetailsEvent, DetailsView},
    diff::DiffView,
    file::FileView,
    files::{FilesEvent, FilesView, Section, SectionKind},
    history::{HistoryEvent, HistoryView},
    hook::RunningHook,
    menu::{Origin, Request},
    references::{ReferencesEvent, ReferencesView},
    reflog::{ReflogEvent, ReflogView},
    search::SearchView,
    seen::Seen,
    server::Server,
    submodule::{SubmoduleEvent, SubmoduleView},
};
pub use self::{
    server::{Work, WorkKind, server_of},
    side::SideTab,
};
use super::{
    branch_form::{BranchForm, BranchFormEvent},
    widgets::{card, gap_handle},
};
use crate::theme::{colors, ui, ui_px};

/// Below this width the references leave room for the rest, and buttons are only icons.
const NARROW: f32 = 1120.;
/// Half of the gap between two panels: each one has its half.
const HALF_GAP: f32 = 3.;

/// What can be done with something that was put away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StashAction {
    Apply,
    /// And take it out of the list.
    Pop,
    Drop,
}

impl StashAction {
    pub const ALL: [Self; 3] = [Self::Apply, Self::Pop, Self::Drop];

    pub fn name(self) -> &'static str {
        match self {
            Self::Apply => "Aplicar",
            Self::Pop => "Aplicar e tirar da lista",
            Self::Drop => "Descartar",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RepositoryEvent {
    /// The user changed the size of a panel.
    Layout(Layout),
    Theme(ThemeChoice),
    Settings,
    Undo,
    Redo,
    /// Ask what to put away.
    Stash,
    /// Show what was done.
    Journal,
    /// Show where the references have been.
    Reflog,
    EditIgnore,
    /// Show the templates of messages.
    Templates,
    Fetch,
    /// The branch that is checked out.
    Pull,
    PullAll,
    /// What to do from now on when both sides have commits of their own.
    PullMode(PullMode),
    /// The branch that is checked out.
    Push,
    /// Stop what is talking to the server.
    Cancel,
    /// Stop the hook that a commit waits for, and the commit with it.
    StopHook,
    /// Something asked from a menu, for who has the window and the repository.
    Ask(Request),
    /// Make this branch. [`RepositoryView::branch_made`] tells how it went.
    CreateBranch {
        name: String,
        from: Option<String>,
        switch: bool,
    },
}

pub struct RepositoryView {
    name: String,
    status: Status,
    seen: Seen,
    references: Entity<ReferencesView>,
    history: Entity<HistoryView>,
    search: Entity<SearchView>,
    side: SideTab,
    /// What no commit has yet.
    files: Entity<FilesView>,
    commit_box: Entity<CommitBox>,
    details: Entity<DetailsView>,
    submodule: Entity<SubmoduleView>,
    /// There is only a panel for it while a file is open.
    diff: Entity<DiffView>,
    shows_diff: bool,
    /// In the place of the graph, while there is one open.
    file: Entity<FileView>,
    /// There too.
    reflog: Entity<ReflogView>,
    /// While someone writes the name of a new branch.
    branch_form: Option<Entity<BranchForm>>,
    /// What the user did last, in their words, and what they undid last.
    next_undo: Option<String>,
    next_redo: Option<String>,
    /// The version of a Git that is too old to write with.
    read_only: Option<GitVersion>,
    server: Server,
    hook: Option<RunningHook>,
    layout: Layout,
    columns: Entity<ResizableState>,
    rows: Entity<ResizableState>,
}

impl EventEmitter<RepositoryEvent> for RepositoryView {}

impl RepositoryView {
    pub fn new(name: String, status: Status, layout: Layout, cx: &mut Context<Self>) -> Self {
        let as_tree = layout.files_as_tree;
        let diff = cx.new(|cx| DiffView::new(layout.diff_split, cx));
        cx.observe(&diff, |this, diff, cx| {
            let is_open = diff.read(cx).source().is_some();
            if is_open != this.shows_diff {
                this.shows_diff = is_open;
                // The state shares the height between the panels it knows: this is another set.
                this.rows = cx.new(|_| ResizableState::default());
                cx.notify();
            }
        })
        .detach();
        let file = cx.new(FileView::new);
        cx.observe(&file, |_, _, cx| cx.notify()).detach();
        let reflog = cx.new(ReflogView::new);
        cx.observe(&reflog, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&reflog, |_, _, event, cx| {
            if let ReflogEvent::Ask(request) = event {
                cx.emit(RepositoryEvent::Ask(request.clone()));
            }
        })
        .detach();
        let references = cx.new(|cx| ReferencesView::new(layout.closed_groups, cx));
        cx.subscribe(&references, |this, _, event, cx| match event {
            ReferencesEvent::Closed(closed) => {
                this.change_layout(|layout| layout.closed_groups = *closed, cx);
            }
            ReferencesEvent::Ask(request) => {
                cx.emit(RepositoryEvent::Ask(request.clone()));
            }
            ReferencesEvent::GoTo(_) | ReferencesEvent::Submodule(_) => {}
        })
        .detach();
        let history = cx.new(HistoryView::new);
        cx.subscribe(&history, |_, _, event, cx| {
            if let HistoryEvent::Ask(request) = event {
                cx.emit(RepositoryEvent::Ask(request.clone()));
            }
        })
        .detach();
        let files = cx.new(|cx| FilesView::new(as_tree, cx));
        cx.subscribe(&files, |_, _, event, cx| {
            if *event == FilesEvent::EditIgnore {
                cx.emit(RepositoryEvent::EditIgnore);
            }
        })
        .detach();
        let commit_box = cx.new(|_| CommitBox::default());
        cx.subscribe(&commit_box, |_, _, event, cx| {
            if *event == CommitEvent::Templates {
                cx.emit(RepositoryEvent::Templates);
            }
        })
        .detach();
        let details = cx.new(|cx| DetailsView::new(as_tree, cx));
        cx.subscribe(&details, |_, _, event, cx| {
            if let DetailsEvent::Ask(request) = event {
                cx.emit(RepositoryEvent::Ask(request.clone()));
            }
        })
        .detach();
        let submodule = cx.new(|_| SubmoduleView::default());
        cx.subscribe(&submodule, |_, _, SubmoduleEvent(request), cx| {
            cx.emit(RepositoryEvent::Ask(request.clone()));
        })
        .detach();
        let mut this = Self {
            name,
            status: Status::default(),
            seen: Seen::default(),
            references,
            history,
            search: cx.new(|_| SearchView::default()),
            side: SideTab::default(),
            files,
            commit_box,
            details,
            submodule,
            diff,
            shows_diff: false,
            file,
            reflog,
            branch_form: None,
            next_undo: None,
            next_redo: None,
            read_only: None,
            hook: None,
            server: Server::default(),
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
        self.commit_box.update(cx, |it, cx| it.set_status(status.clone(), cx));
        let is_other_search = self.status.bisect != status.bisect;
        self.status = status;
        if is_other_search {
            self.bisect_changed(cx);
        }
        cx.notify();
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Whether there is something to put away.
    pub fn can_put_away(&self) -> bool {
        self.status.has_commits && self.status.changed_files() > 0 && self.read_only.is_none()
    }

    pub fn files(&self) -> &Entity<FilesView> {
        &self.files
    }

    pub fn commit_box(&self) -> &Entity<CommitBox> {
        &self.commit_box
    }

    pub fn details(&self) -> &Entity<DetailsView> {
        &self.details
    }

    pub fn submodule(&self) -> &Entity<SubmoduleView> {
        &self.submodule
    }

    pub fn search(&self) -> &Entity<SearchView> {
        &self.search
    }

    pub fn diff(&self) -> &Entity<DiffView> {
        &self.diff
    }

    pub fn file(&self) -> &Entity<FileView> {
        &self.file
    }

    pub fn reflog(&self) -> &Entity<ReflogView> {
        &self.reflog
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn references(&self) -> &Entity<ReferencesView> {
        &self.references
    }

    /// The branches and tags, and what the graph has of them.
    pub fn set_references(&mut self, references: References, seen: Seen, cx: &mut Context<Self>) {
        self.history.update(cx, |it, cx| {
            it.set_references(&references, seen.clone(), self.status.bisect.as_ref(), cx);
        });
        self.reflog.update(cx, |it, cx| it.set_references(&references, cx));
        self.references.update(cx, |it, cx| it.set(references, seen.clone(), cx));
        self.seen = seen;
        cx.notify();
    }

    pub fn seen(&self) -> &Seen {
        &self.seen
    }

    pub fn history(&self) -> &Entity<HistoryView> {
        &self.history
    }

    pub fn set_read_only(&mut self, version: Option<GitVersion>, cx: &mut Context<Self>) {
        self.read_only = version;
        self.files.update(cx, |files, cx| files.set_read_only(version.is_some(), cx));
        self.diff.update(cx, |diff, cx| diff.set_read_only(version.is_some(), cx));
        self.details.update(cx, |it, cx| it.set_read_only(version.is_some(), cx));
        self.references.update(cx, |it, cx| it.set_read_only(version.is_some(), cx));
        self.submodule.update(cx, |it, cx| it.set_read_only(version.is_some(), cx));
        self.reflog.update(cx, |it, cx| it.set_read_only(version.is_some(), cx));
        self.history.update(cx, |it, cx| it.set_read_only(version.is_some(), cx));
        cx.notify();
    }

    /// Opens the form of a new branch, that comes from here.
    pub fn ask_branch(
        &mut self,
        from: Option<Origin>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let references = self.references.read(cx).references().clone();
        let form = cx.new(|cx| BranchForm::new(&references, from, window, cx));
        cx.subscribe(&form, |this, _, event, cx| match event.clone() {
            BranchFormEvent::Create { name, from, switch } => {
                cx.emit(RepositoryEvent::CreateBranch { name, from, switch });
            }
            BranchFormEvent::Close => {
                this.branch_form = None;
                cx.notify();
            }
        })
        .detach();
        self.branch_form = Some(form);
        cx.notify();
    }

    /// The branch of the form was made, or there is a problem.
    pub fn branch_made(&mut self, problem: Option<String>, cx: &mut Context<Self>) {
        match problem {
            None => self.branch_form = None,
            Some(problem) => {
                if let Some(form) = &self.branch_form {
                    form.update(cx, |form, cx| form.failed(problem, cx));
                }
            }
        }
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

    pub fn set_ways_back(
        &mut self,
        undo: Option<String>,
        redo: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if (&self.next_undo, &self.next_redo) != (&undo, &redo) {
            (self.next_undo, self.next_redo) = (undo, redo);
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

    /// F8 and Shift+F8, as in Olaria.
    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let is_step = keystroke.key == "f8" && !keystroke.modifiers.control;
        if is_step && self.shows_diff {
            self.diff.update(cx, |diff, cx| diff.step(!keystroke.modifiers.shift, cx));
            cx.stop_propagation();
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
        if self.shows_diff {
            layout.diff = size(&self.rows, 1).unwrap_or(layout.diff);
        }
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

impl Render for RepositoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = Self::is_narrow(window, cx);
        v_flex()
            .relative()
            .size_full()
            .on_key_down(cx.listener(Self::on_key))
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
            .children(self.render_hook(cx))
    }
}
