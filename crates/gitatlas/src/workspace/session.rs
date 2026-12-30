//! An open repository: reads it in the background and hands the result to its view.

mod auto_fetch;
mod bisect;
mod branches;
mod commit;
mod commits;
mod compare;
mod conflicts;
mod file;
mod flow;
mod graph;
mod halfway;
mod large_files;
mod look;
mod merge;
mod network;
mod operations;
mod reflog;
mod remotes;
mod search;
mod submodules;
mod tags;
mod worktrees;

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gitatlas_core::{
    config::{GraphFilter, Layout},
    vcs::{
        engine::{Engine, Entry},
        git::{
            Cancel, Change, ChangeKind, Changed, DiffSource, GitError, Repository, SigningProblem,
            Status, Watcher,
        },
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task, Window};

use self::{
    auto_fetch::AutoFetching,
    conflicts::Drafts,
    look::{HistoryOf, News, look},
    network::Running,
};
pub use self::{branches::Trip, commit::AskedCommit, flow::Finish, tags::NewTag};
use super::questions::Asker;
use crate::views::repository::{
    RepositoryEvent, RepositoryView, Side,
    comparison::ComparisonView,
    conflicts::ConflictsView,
    details::{DetailsEvent, DetailsView},
    diff::{DiffContent, DiffPanelEvent, DiffView},
    file::{FileTab, FileView},
    files::{FilesView, SectionKind},
    history::{HistoryEvent, HistoryView, Selection},
    references::ReferencesEvent,
    reflog::ReflogView,
    search::SearchView,
};

/// Programs change many files at once: how long to wait for the others.
const SETTLING: Duration = Duration::from_millis(200);
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something the user should know went wrong.
    Problem(SharedString),
    /// This folder is not there any more, and there is nothing to show of it.
    FolderGone(PathBuf),
    /// This folder went away with what the user took back.
    FolderLeft(PathBuf),
    /// The commit was not made. It stays told until one is.
    CommitFailed(SharedString),
    /// What kept the last commit from being made is behind.
    CommitSolved,
    /// Something was done that the user may want to take back, by its place in the journal.
    Done { text: SharedString, entry: u64 },
    /// Something was done, without a way back.
    Told(SharedString),
    /// The user chose something else to see in the graph.
    Graph(GraphFilter),
    /// Something was done and waits for the user.
    Attention(SharedString),
    /// The server has commits that are not here, and did not take the branch.
    Rejected { branch: String, remote: String, commits: usize },
    /// There is no server to talk to.
    NoRemote,
    /// These changes would be lost on the way: someone has to choose.
    InTheWay { trip: Trip, files: Vec<PathBuf> },
    /// Git could not sign the commit, and it was not made.
    NotSigned { asked: AskedCommit, problem: SigningProblem, output: String },
    /// A hook said no to the commit.
    HookRefused { asked: AskedCommit, hook: String, code: i32, output: String },
}

impl SessionEvent {
    /// Offers to take it back only when there is a way.
    fn done(text: String, entry: Option<&Entry>) -> Self {
        let text = text.into();
        match entry.filter(|entry| entry.has_way_back()) {
            Some(entry) => Self::Done { text, entry: entry.id },
            None => Self::Told(text),
        }
    }
}

pub struct RepositorySession {
    /// All that writes goes through it.
    engine: Arc<Engine>,
    asker: Asker,
    repository: Repository,
    view: Entity<RepositoryView>,
    history: Entity<HistoryView>,
    details: Entity<DetailsView>,
    comparison: Entity<ComparisonView>,
    diff: Entity<DiffView>,
    file: Entity<FileView>,
    reflog: Entity<ReflogView>,
    conflicts: Entity<ConflictsView>,
    /// What was solved in part, to be kept as it is made.
    drafts: Drafts,
    search: Entity<SearchView>,
    /// What the user chose to see in the graph, even what does not exist now.
    graph: GraphFilter,
    /// How many times it looked at the repository, and which of them is on screen: a slow look must
    /// not land over a newer one.
    looks: usize,
    shown_status: usize,
    shown_references: usize,
    /// What the references were when they were last read.
    references_state: String,
    /// What the history was last read for.
    history_of: Option<HistoryOf>,
    /// The last refresh failed, and the user knows.
    is_failing: bool,
    watching: Task<()>,
    reading: Task<()>,
    reading_details: Task<()>,
    reading_diff: Task<()>,
    reading_blame: Task<()>,
    reading_revisions: Task<()>,
    /// Apart from the one of the file, that is read again whenever the folder changes.
    reading_lines: Task<()>,
    reading_reflog: Task<()>,
    reading_comparison: Task<()>,
    reading_conflict: Task<()>,
    reading_notes: Task<()>,
    reading_ways_back: Task<()>,
    reading_worktrees: Task<()>,
    reading_submodules: Task<()>,
    /// The one on the panel.
    chosen_submodule: Option<PathBuf>,
    /// Dropping it stops the search.
    searching: Task<()>,
    is_searching: bool,
    /// Stops the commit that is being made.
    committing: Option<Cancel>,
    /// What talks to a server.
    running: Option<Running>,
    /// The form that waits for it to end.
    waiting: Option<Box<network::Then>>,
    listening: Task<()>,
    /// The branch to send when that ends.
    to_push: Option<String>,
    auto_fetching: AutoFetching,
    clock: Task<()>,
}

impl EventEmitter<SessionEvent> for RepositorySession {}

impl RepositorySession {
    pub fn new(
        engine: Engine,
        asker: Asker,
        status: Status,
        layout: Layout,
        graph: GraphFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let repository = engine.repository().clone();
        let view = cx.new(|cx| RepositoryView::new(repository.name(), status, layout, cx));
        cx.subscribe(&view, |this, _, event, cx| this.on_view_event(event, cx)).detach();
        let history = view.read(cx).history().clone();
        let details = view.read(cx).details().clone();
        cx.subscribe(&history, |this, _, event, cx| match event {
            HistoryEvent::Select(selection) => this.show_selection(selection, cx),
            // Who is looking at something else goes on.
            HistoryEvent::Fall(_) if this.is_graph_covered(cx) => {}
            HistoryEvent::Fall(selection) => this.show_selection(selection, cx),
            // For who has the window.
            HistoryEvent::Ask(_) => {}
        })
        .detach();
        cx.subscribe(&details, |this, _, event, cx| match event {
            DetailsEvent::GoTo(hash) => this.go_to(hash, cx),
            DetailsEvent::Stash(action, hash) => this.on_stash(*action, hash.clone(), cx),
            // For who has the window.
            DetailsEvent::Ask(_) => {}
        })
        .detach();
        let comparison = view.read(cx).comparison().clone();
        cx.subscribe(&comparison, |this, _, event, cx| this.on_comparison_event(event, cx))
            .detach();
        let references = view.read(cx).references().clone();
        cx.subscribe(&references, |this, _, event, cx| match event {
            ReferencesEvent::GoTo(hash) => this.go_to(hash, cx),
            ReferencesEvent::Submodule(path) => this.choose_submodule(path, cx),
            // For who has the window.
            ReferencesEvent::Ask(_) | ReferencesEvent::Closed(_) => {}
        })
        .detach();
        for files in Self::file_lists(&view, cx) {
            cx.subscribe(&files, Self::on_files_event).detach();
        }
        let commit_box = view.read(cx).commit_box().clone();
        cx.subscribe(&commit_box, Self::on_commit_event).detach();
        let diff = view.read(cx).diff().clone();
        cx.subscribe(&diff, Self::on_diff_event).detach();
        let file = view.read(cx).file().clone();
        cx.subscribe_in(&file, window, Self::on_file_event).detach();
        let reflog = view.read(cx).reflog().clone();
        cx.subscribe_in(&reflog, window, Self::on_reflog_event).detach();
        let conflicts = view.read(cx).conflicts().clone();
        cx.subscribe(&conflicts, Self::on_conflicts_event).detach();
        cx.subscribe(&view, |this, _, event, cx| match event {
            RepositoryEvent::CloseComparison => this.close_comparison(cx),
            RepositoryEvent::BackToComparison => this.back_to_comparison(cx),
            RepositoryEvent::Resolve => this.resolve(cx),
            RepositoryEvent::LeaveConflicts => this.leave_conflicts(cx),
            RepositoryEvent::Continue => this.continue_operation(cx),
            RepositoryEvent::Skip => this.skip_step(cx),
            // For who has the window.
            _ => {}
        })
        .detach();
        let search = view.read(cx).search().clone();
        cx.subscribe_in(&search, window, Self::on_search).detach();
        let engine = Arc::new(engine);
        let mut this = Self {
            drafts: Drafts::new(engine.clone(), cx),
            engine,
            asker,
            repository,
            view,
            history,
            details,
            comparison,
            diff,
            file,
            reflog,
            conflicts,
            search,
            graph,
            looks: 0,
            shown_status: 0,
            shown_references: 0,
            references_state: String::new(),
            history_of: None,
            is_failing: false,
            watching: Task::ready(()),
            reading: Task::ready(()),
            reading_details: Task::ready(()),
            reading_diff: Task::ready(()),
            reading_blame: Task::ready(()),
            reading_revisions: Task::ready(()),
            reading_lines: Task::ready(()),
            reading_reflog: Task::ready(()),
            reading_comparison: Task::ready(()),
            reading_conflict: Task::ready(()),
            reading_notes: Task::ready(()),
            reading_ways_back: Task::ready(()),
            reading_worktrees: Task::ready(()),
            reading_submodules: Task::ready(()),
            chosen_submodule: None,
            waiting: None,
            searching: Task::ready(()),
            is_searching: false,
            committing: None,
            running: None,
            listening: Task::ready(()),
            to_push: None,
            auto_fetching: AutoFetching::default(),
            clock: Task::ready(()),
        };
        this.start_clock(cx);
        this.watch(window, cx);
        this
    }

    /// What was fetched some time ago was fetched a little longer ago.
    fn start_clock(&mut self, cx: &mut Context<Self>) {
        self.clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MINUTE).await;
                let told = this.update(cx, |this, cx| {
                    this.view.update(cx, |_, cx| cx.notify());
                    this.fetch_if_due(cx);
                });
                if told.is_err() {
                    return;
                }
            }
        });
    }

    pub fn root(&self) -> &std::path::Path {
        self.repository.root()
    }

    pub fn view(&self) -> &Entity<RepositoryView> {
        &self.view
    }

    /// The files with local changes, the files of the commit and the ones of the comparison.
    fn file_lists(view: &Entity<RepositoryView>, cx: &App) -> [Entity<FilesView>; 3] {
        let view = view.read(cx);
        let of_commit = view.details().read(cx).files().clone();
        [view.files().clone(), of_commit, view.comparison().read(cx).files().clone()]
    }

    fn open_file(
        &mut self,
        list: &Entity<FilesView>,
        kind: SectionKind,
        change: &Change,
        cx: &mut Context<Self>,
    ) {
        // There is one file open, so there is one file selected.
        for other in Self::file_lists(&self.view, cx).iter().filter(|it| *it != list) {
            other.update(cx, |it, cx| it.unselect(cx));
        }
        if let Some(source) = self.source_of(kind, change, cx) {
            self.read_diff(source, cx);
        }
    }

    fn source_of(&self, kind: SectionKind, change: &Change, cx: &App) -> Option<DiffSource> {
        let change = change.clone();
        Some(match kind {
            SectionKind::Staged => DiffSource::Staged(change),
            SectionKind::Unstaged | SectionKind::Conflicts => DiffSource::Unstaged(change),
            SectionKind::Compared => {
                let (_, it) = self.comparison.read(cx).ready()?;
                DiffSource::Between { old: it.old.clone(), new: it.new.clone(), change }
            }
            SectionKind::Commit => {
                let details = self.details.read(cx).details()?;
                match &details.new_files {
                    // In the commit that has them, they came as any other.
                    Some(hash) if change.kind == ChangeKind::Untracked => DiffSource::Commit {
                        hash: hash.clone(),
                        change: Change { kind: ChangeKind::Added, ..change },
                    },
                    _ => DiffSource::Commit { hash: details.commit.hash.clone(), change },
                }
            }
        })
    }

    fn read_diff(&mut self, source: DiffSource, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let ignore_spaces = self.diff.read(cx).ignores_spaces();
        let content = cx.background_spawn(async move {
            let diff = repository.file_diff(&source, ignore_spaces)?;
            let content = DiffContent::new(diff, &source.change().path);
            Ok::<_, GitError>((source, content))
        });
        self.reading_diff = cx.spawn(async move |this, cx| {
            let content = content.await;
            this.update(cx, |this, cx| match content {
                Ok((source, content)) => {
                    this.diff.update(cx, |it, cx| it.show(source, content, cx));
                }
                Err(error) => report(&error, cx),
            })
            .ok();
        });
    }

    fn close_diff(&mut self, cx: &mut Context<Self>) {
        self.reading_diff = Task::ready(());
        self.diff.update(cx, |it, cx| it.close(cx));
        for list in Self::file_lists(&self.view, cx) {
            list.update(cx, |it, cx| it.unselect(cx));
        }
    }

    fn on_diff_event(
        &mut self,
        _: Entity<DiffView>,
        event: &DiffPanelEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            DiffPanelEvent::Close => self.close_diff(cx),
            DiffPanelEvent::History(source) => {
                self.look_at_file(source, FileTab::History, cx);
            }
            DiffPanelEvent::Split(split) => self.view.update(cx, |view, cx| {
                view.change_layout(|layout| layout.diff_split = *split, cx);
            }),
            DiffPanelEvent::Apply { source, action, shown, lines } => {
                self.apply_lines(source.clone(), *action, shown.clone(), lines.clone(), cx);
            }
            DiffPanelEvent::IgnoreSpaces(ignore) => {
                let source = self.diff.update(cx, |diff, cx| {
                    diff.set_ignore_spaces(*ignore, cx);
                    diff.source().cloned()
                });
                if let Some(source) = source {
                    self.read_diff(source, cx);
                }
            }
        }
    }

    fn show_selection(&mut self, selection: &Selection, cx: &mut Context<Self>) {
        self.close_diff(cx);
        // They are in the place of the graph, and someone went to a commit there.
        self.file.update(cx, |it, cx| it.close(cx));
        self.reflog.update(cx, |it, cx| it.close(cx));
        self.update_search_status(cx);
        if self.takes_selection(selection, cx) {
            return;
        }
        let hash = match selection {
            Selection::Local => {
                return self.view.update(cx, |it, cx| it.show_side(Side::Changes, cx));
            }
            Selection::Commit(hash) => hash.clone(),
        };
        self.show_commit(hash, cx);
    }

    fn show_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        self.view.update(cx, |it, cx| it.show_side(Side::Commit, cx));
        let repository = self.repository.clone();
        let checks = (repository.clone(), hash.clone());
        let details = cx.background_spawn(async move { repository.commit_details(&hash) });
        // The last one stays on screen until this one arrives.
        self.reading_details = cx.spawn(async move |this, cx| {
            let details = details.await;
            let is_there = this.update(cx, |this, cx| match details {
                Ok(details) => {
                    this.details.update(cx, |it, cx| it.set(Some(details), cx));
                    true
                }
                Err(error) => {
                    report(&error, cx);
                    false
                }
            });
            if !is_there.unwrap_or_default() {
                return;
            }
            let signature = cx.background_spawn(async move {
                let (repository, hash) = checks;
                // Without an answer there is no seal, and the rest of the commit is there.
                repository.signature(&hash).ok().flatten()
            });
            let signature = signature.await;
            this.update(cx, |this, cx| {
                this.details.update(cx, |it, cx| it.set_signature(signature, cx));
            })
            .ok();
        });
    }

    /// Reads the repository, and then again whenever something changes in it.
    fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, receiver) = async_channel::unbounded();
        // Not every change can be seen: there are network folders and limits of the system.
        let back = sender.clone();
        cx.observe_window_activation(window, move |_, window, _| {
            if window.is_window_active() {
                back.try_send(Changed::everything()).ok();
            }
        })
        .detach();
        let repository = self.repository.clone();
        self.watching = cx.spawn(async move |this, cx| {
            // The status is what the tab opened with.
            let first = Changed { references: true, ..Changed::default() };
            let Ok(first) = this.update(cx, |this, cx| this.refresh(first, cx)) else { return };
            first.await;
            let tell = sender.clone();
            let watcher = cx.background_spawn(async move {
                Watcher::new(repository, move |changed| {
                    tell.try_send(changed).ok();
                })
            });
            // Without it, coming back to the window is what is left.
            let watcher = watcher.await.ok().map(Arc::new);
            // What happened until now, nobody saw.
            sender.try_send(Changed::everything()).ok();
            let mut pause = SETTLING;
            while let Ok(mut changed) = receiver.recv().await {
                cx.background_executor().timer(pause).await;
                while let Ok(more) = receiver.try_recv() {
                    changed.join(more);
                }
                // How far the branch is from the server comes with the status.
                changed.files |= changed.references;
                let folders = std::mem::take(&mut changed.new_folders);
                if let Some(watcher) = watcher.clone().filter(|_| !folders.is_empty()) {
                    // Before looking, so that nothing falls between the two.
                    cx.background_spawn(async move { watcher.add(folders).ok() }).await;
                }
                let started = Instant::now();
                let Ok(refresh) = this.update(cx, |this, cx| this.refresh(changed, cx)) else {
                    return;
                };
                refresh.await;
                // In a big repository that does not stop changing, half of the time is for rest.
                pause = SETTLING.max(started.elapsed());
            }
        });
    }

    /// For when it was out of sight. A session that just started is already looking.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.looks > 0 {
            self.refresh(Changed::everything(), cx).detach();
        }
    }

    /// Looks at what may have changed and updates only what did.
    fn refresh(&mut self, changed: Changed, cx: &mut Context<Self>) -> Task<()> {
        // The engine has one thing at a time, and a commit may wait minutes for a hook. There is
        // another look when it ends.
        if self.committing.is_none() {
            self.reading_ways_back = self.read_ways_back(cx);
        }
        if changed.references {
            self.read_worktrees(cx);
        }
        if changed.references || changed.files {
            self.read_submodules(cx);
        }
        self.looks += 1;
        let look_number = self.looks;
        let (repository, known) = (self.repository.clone(), self.references_state.clone());
        let branch = self.view.read(cx).status().branch.clone();
        let news =
            cx.background_spawn(
                async move { look(&repository, &changed, &known, branch.as_deref()) },
            );
        cx.spawn(async move |this, cx| {
            let news = news.await;
            this.update(cx, |this, cx| match news {
                Ok(news) => {
                    this.is_failing = false;
                    this.show_news(look_number, news, cx);
                }
                // Once is enough while the reason is the same, such as a folder that left.
                Err(error) if !std::mem::replace(&mut this.is_failing, true) => report(&error, cx),
                Err(_) => {}
            })
            .ok();
        })
    }

    fn show_news(&mut self, look: usize, news: News, cx: &mut Context<Self>) {
        self.refresh_comparison(news.status.is_some(), news.references.is_some(), cx);
        if let Some(status) = news.status.filter(|_| look > self.shown_status) {
            self.shown_status = look;
            let shown = self.view.read(cx).status();
            if status != *shown {
                if status.operation != shown.operation {
                    self.conflicts.update(cx, |it, _| it.forget_notes());
                }
                self.view.update(cx, |view, cx| view.set_status(status, cx));
            }
            self.refresh_diff(cx);
            self.refresh_file(cx);
            self.refresh_conflicts(cx);
        }
        if let Some((last_fetch, pull)) = news.server {
            self.view.update(cx, |view, cx| view.set_server(last_fetch, pull, cx));
        }
        if let Some((state, references)) = news.references.filter(|_| look > self.shown_references)
        {
            self.shown_references = look;
            self.references_state = state;
            self.set_references(references, cx);
        }
        let files = self.view.read(cx).status().changed_files();
        self.history.update(cx, |it, cx| it.set_local_files(files, cx));
        self.refresh_history(cx);
    }

    /// The open file may have other changes now, or none.
    fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        let status = self.view.read(cx).status();
        let find = |files: &[Change], change: &Change| {
            files.iter().find(|it| it.path == change.path).cloned()
        };
        let source = match self.diff.read(cx).source() {
            None | Some(DiffSource::Commit { .. } | DiffSource::Between { .. }) => return,
            Some(DiffSource::Staged(change)) => {
                find(&status.staged, change).map(DiffSource::Staged)
            }
            Some(DiffSource::Unstaged(change)) => find(&status.changes, change)
                .or_else(|| find(&status.conflicts, change))
                .map(DiffSource::Unstaged),
        };
        match source {
            Some(source) => self.read_diff(source, cx),
            None => self.close_diff(cx),
        }
    }
}

/// For a file that was renamed, both names.
fn paths(files: &[Change]) -> Vec<PathBuf> {
    files.iter().flat_map(|it| it.original.iter().chain([&it.path])).cloned().collect()
}

fn report(error: &GitError, cx: &mut Context<RepositorySession>) {
    cx.emit(match error {
        GitError::FolderGone(folder) => SessionEvent::FolderGone(folder.clone()),
        error => SessionEvent::Problem(error.to_string().into()),
    });
}
