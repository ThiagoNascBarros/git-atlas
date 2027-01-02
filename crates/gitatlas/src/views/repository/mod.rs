//! A repository: what can be done, its references, its history and its changes.

pub mod arrange;
mod bisect;
pub mod commit_box;
pub mod comparison;
pub mod conflicts;
pub mod details;
pub mod diff;
mod drag;
pub mod file;
pub mod files;
mod floating;
pub mod history;
mod hook;
pub mod menu;
mod operation_bar;
mod panels;
pub mod references;
pub mod reflog;
mod seal;
pub mod search;
pub mod seen;
mod server;
mod side;
pub mod split;
mod status_bar;
pub mod submodule;
mod toolbar;
mod tools;

use gitatlas_core::{
    config::{Layout, ThemeChoice},
    tools::Toolbox,
    vcs::git::{GitVersion, PullMode, References, Status},
};
use gpui_kit::{
    AnyView, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Styled as _, Window,
    component::{resizable::ResizableState, v_flex},
    div, px,
};

pub use self::server::{Work, WorkKind, server_of};
pub use self::side::Side;
use self::{
    commit_box::{CommitBox, CommitEvent},
    comparison::ComparisonView,
    conflicts::{ConflictsEvent, ConflictsView},
    details::{DetailsEvent, DetailsView},
    diff::DiffView,
    file::FileView,
    files::{FilesEvent, FilesView, Section, SectionKind},
    floating::FloatingMenu,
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
use super::{
    branch_form::{BranchForm, BranchFormEvent},
    flow_form::{FlowForm, FlowFormEvent},
};
use crate::theme::ui;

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
    /// Choose the other programs that GitAtlas opens.
    Tools,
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
    /// Go back to what is selected in the history.
    CloseComparison,
    /// Go back to the comparison, from one of its commits.
    BackToComparison,
    /// Show the files that Git could not join.
    Resolve,
    /// Go back from them to the history.
    LeaveConflicts,
    /// Go on with what stopped halfway.
    Continue,
    /// And leave out the commit where it stopped.
    Skip,
    /// Ask whether to throw it away.
    Abort,
}

pub struct RepositoryView {
    name: String,
    status: Status,
    seen: Seen,
    references: Entity<ReferencesView>,
    history: Entity<HistoryView>,
    search: Entity<SearchView>,
    side: Side,
    /// What no commit has yet.
    files: Entity<FilesView>,
    commit_box: Entity<CommitBox>,
    details: Entity<DetailsView>,
    submodule: Entity<SubmoduleView>,
    comparison: Entity<ComparisonView>,
    /// There is only a panel for it while a file is open.
    diff: Entity<DiffView>,
    shows_diff: bool,
    /// In the place of the graph, while there is one open.
    file: Entity<FileView>,
    /// There too.
    reflog: Entity<ReflogView>,
    /// While someone writes the name of a new branch.
    branch_form: Option<Entity<BranchForm>>,
    /// While someone starts something of Git Flow.
    flow_form: Option<Entity<FlowForm>>,
    /// A menu that no right click opened.
    floating: Option<FloatingMenu>,
    /// In place of everything else, while someone solves them.
    conflicts: Entity<ConflictsView>,
    shows_conflicts: bool,
    /// In place of the panels, while someone arranges the commits of a rebase or divides one.
    over: Option<AnyView>,
    /// It just left, and the list of commits is next.
    gives_keyboard: bool,
    /// The operation that stopped is going on.
    is_working: bool,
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
        let conflicts = cx.new(ConflictsView::new);
        cx.subscribe(&conflicts, |_, _, event, cx| {
            if *event == ConflictsEvent::Tools {
                cx.emit(RepositoryEvent::Tools);
            }
        })
        .detach();
        let mut this = Self {
            name,
            status: Status::default(),
            seen: Seen::default(),
            references,
            history,
            search: cx.new(|_| SearchView::default()),
            side: Side::default(),
            files,
            commit_box,
            details,
            submodule,
            comparison: cx.new(|cx| ComparisonView::new(as_tree, cx)),
            diff,
            shows_diff: false,
            file,
            reflog,
            branch_form: None,
            conflicts,
            flow_form: None,
            floating: None,
            shows_conflicts: false,
            over: None,
            gives_keyboard: false,
            is_working: false,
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
        self.conflicts.update(cx, |it, cx| it.set_status(&status, cx));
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

    /// The other programs of the user.
    pub fn set_tools(&mut self, tools: &Toolbox, cx: &mut Context<Self>) {
        let of_commit = self.details.read(cx).files().clone();
        let compared = self.comparison.read(cx).files().clone();
        for files in [self.files.clone(), of_commit, compared] {
            files.update(cx, |it, cx| it.set_tools(tools.clone(), cx));
        }
        self.conflicts.update(cx, |it, cx| it.set_tools(tools.mergers.clone(), cx));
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

    pub fn comparison(&self) -> &Entity<ComparisonView> {
        &self.comparison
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

    pub fn conflicts(&self) -> &Entity<ConflictsView> {
        &self.conflicts
    }

    pub fn shows_conflicts(&self) -> bool {
        self.shows_conflicts
    }

    pub fn show_conflicts(&mut self, shows: bool, cx: &mut Context<Self>) {
        self.shows_conflicts = shows;
        cx.notify();
    }

    /// Shows this in place of the panels, or brings them back.
    pub fn show_over(&mut self, over: Option<AnyView>, cx: &mut Context<Self>) {
        self.gives_keyboard = over.is_none();
        self.over = over;
        cx.notify();
    }

    pub fn set_working(&mut self, is_working: bool, cx: &mut Context<Self>) {
        self.is_working = is_working;
        cx.notify();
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
        self.conflicts.update(cx, |it, cx| it.set_read_only(version.is_some(), cx));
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
            None => {
                self.branch_form = None;
                // The one that was missing is there now, so what comes next is to start.
                let is_done = |form: &Entity<FlowForm>| form.update(cx, |form, cx| form.done(cx));
                if self.flow_form.as_ref().is_some_and(is_done) {
                    self.flow_form = None;
                }
            }
            Some(problem) => {
                if let Some(form) = &self.branch_form {
                    form.update(cx, |form, cx| form.failed(problem.clone(), cx));
                }
                if let Some(form) = &self.flow_form {
                    form.update(cx, |form, cx| form.failed(problem, cx));
                }
            }
        }
        cx.notify();
    }

    fn ask_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let references = self.references.clone();
        let form = cx.new(|cx| FlowForm::new(references, window, cx));
        cx.subscribe(&form, |this, _, event, cx| {
            let create = |name, from, switch| {
                let from = Some(from);
                RepositoryEvent::CreateBranch { name, from, switch }
            };
            match event.clone() {
                FlowFormEvent::Start { name, from } => return cx.emit(create(name, from, true)),
                FlowFormEvent::MakeDevelop { name, from } => {
                    return cx.emit(create(name, from, false));
                }
                FlowFormEvent::Finish(branch) => {
                    cx.emit(RepositoryEvent::Ask(Request::Finish(branch)));
                }
                FlowFormEvent::Names => cx.emit(RepositoryEvent::Ask(Request::FlowNames)),
                FlowFormEvent::Close => {}
            }
            this.flow_form = None;
            cx.notify();
        })
        .detach();
        self.flow_form = Some(form);
        cx.notify();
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

    /// F8 and Shift+F8, as in Olaria.
    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let is_step = keystroke.key == "f8" && !keystroke.modifiers.control;
        if is_step && self.shows_diff && !self.shows_conflicts {
            self.diff.update(cx, |diff, cx| diff.step(!keystroke.modifiers.shift, cx));
            cx.stop_propagation();
        }
    }
}

impl Render for RepositoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.gives_keyboard) && !self.shows_conflicts {
            self.history.update(cx, |it, cx| it.focus(window, cx));
        }
        let content = match &self.over {
            _ if self.shows_conflicts => self.conflicts.clone().into_any_element(),
            Some(over) => over.clone().into_any_element(),
            None => self.render_panels(window, cx).into_any_element(),
        };
        v_flex()
            .relative()
            .size_full()
            .on_key_down(cx.listener(Self::on_key))
            .child(self.render_toolbar(window, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .px(px(8.))
                    .pt(ui(HALF_GAP * 2.))
                    .gap(ui(HALF_GAP * 2.))
                    .children(self.render_operation_bar(cx))
                    .child(div().flex_1().min_h_0().child(content)),
            )
            .child(self.render_status_bar(cx))
            .children(self.render_hook(cx))
            .children(self.floating.as_ref().map(FloatingMenu::render))
    }
}
