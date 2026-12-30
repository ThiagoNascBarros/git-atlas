//! An open repository: reads it in the background and hands the result to its view.

mod auto_fetch;
mod branches;
mod commits;
mod compare;
mod conflicts;
mod flow;
mod halfway;
mod look;
mod merge;
mod network;
mod operations;
mod rebase;
mod remake;
mod remotes;
mod tags;
mod tools;

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gitatlas_core::{
    config::Layout,
    tools::Toolbox,
    vcs::{
        engine::Engine,
        git::{
            Canceller, Change, ChangeKind, Changed, DiffSource, GitError, HistoryReader,
            Repository, SearchQuery, Status, Watcher,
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
pub use self::{branches::Trip, flow::Finish, rebase::ArrangeAt, tags::NewTag};
use super::questions::Asker;
use crate::views::repository::{
    RepositoryEvent, RepositoryView, Side,
    comparison::ComparisonView,
    conflicts::ConflictsView,
    details::{DetailsEvent, DetailsView},
    diff::{DiffContent, DiffPanelEvent, DiffView},
    files::{FilesView, SectionKind},
    history::{HistoryEvent, HistoryView, Selection},
    references::ReferencesEvent,
    search::{SearchEvent, SearchStatus, SearchView},
};

/// Enough for the first screen, so that it shows at once.
const FIRST_PAGE: usize = 1_000;
/// What comes after it, without anyone having to scroll.
const NEXT_PAGE: usize = 50_000;
/// How long to wait for the next letter before searching.
const TYPING: Duration = Duration::from_millis(200);
/// Programs change many files at once: how long to wait for the others.
const SETTLING: Duration = Duration::from_millis(200);
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something the user should know went wrong.
    Problem(SharedString),
    /// The commit was not made. It stays told until one is.
    CommitFailed(SharedString),
    /// What kept the last commit from being made is behind.
    CommitSolved,
    /// Something was done that the user may want to take back, by its place in the journal.
    Done { text: SharedString, entry: u64 },
    /// Something was done, without a way back.
    Told(SharedString),
    /// Something was done and waits for the user.
    Attention(SharedString),
    /// What came from the server stopped halfway. It stays told until the operation ends.
    Halfway(SharedString),
    /// There is no operation halfway any more, here or in the terminal.
    OperationEnded,
    /// The server has commits that are not here, and did not take the branch.
    Rejected { branch: String, remote: String, commits: usize },
    /// There is no server to talk to.
    NoRemote,
    /// These changes would be lost on the way: someone has to choose.
    InTheWay { trip: Trip, files: Vec<PathBuf> },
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
    conflicts: Entity<ConflictsView>,
    /// What was solved in part, to be kept as it is made.
    drafts: Drafts,
    search: Entity<SearchView>,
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
    reading_comparison: Task<()>,
    reading_conflict: Task<()>,
    reading_notes: Task<()>,
    reading_ways_back: Task<()>,
    /// The other programs of the user.
    tools: Toolbox,
    reading_tools: Task<()>,
    /// Dropping it stops the search.
    searching: Task<()>,
    is_searching: bool,
    /// What talks to a server.
    running: Option<Running>,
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
            // For who has the window.
            HistoryEvent::Ask(_) => {}
        })
        .detach();
        cx.subscribe(&details, |this, _, event, cx| match event {
            DetailsEvent::GoTo(hash) => this.go_to(hash, cx),
            DetailsEvent::Stash(action, hash) => this.on_stash(*action, hash.clone(), cx),
        })
        .detach();
        let comparison = view.read(cx).comparison().clone();
        cx.subscribe(&comparison, |this, _, event, cx| this.on_comparison_event(event, cx))
            .detach();
        let references = view.read(cx).references().clone();
        cx.subscribe(&references, |this, _, event, cx| match event {
            ReferencesEvent::GoTo(hash) => this.go_to(hash, cx),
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
            conflicts,
            search,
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
            reading_comparison: Task::ready(()),
            reading_conflict: Task::ready(()),
            reading_notes: Task::ready(()),
            reading_ways_back: Task::ready(()),
            tools: Toolbox::default(),
            reading_tools: Task::ready(()),
            searching: Task::ready(()),
            is_searching: false,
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

    fn go_to(&mut self, hash: &str, cx: &mut Context<Self>) {
        if !self.history.update(cx, |history, cx| history.go_to(hash, cx)) {
            cx.emit(SessionEvent::Problem("O histórico não tem este commit.".into()));
        }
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
        if let Some(source) = self.source_of(kind, change.clone(), cx) {
            self.read_diff(source, cx);
        }
    }

    /// Where the versions of a file of these are.
    fn source_of(&self, kind: SectionKind, change: Change, cx: &App) -> Option<DiffSource> {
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
        self.view.update(cx, |it, cx| it.show_side(Side::Commit, cx));
        let repository = self.repository.clone();
        let details = cx.background_spawn(async move { repository.commit_details(&hash) });
        // The last one stays on screen until this one arrives.
        self.reading_details = cx.spawn(async move |this, cx| {
            let details = details.await;
            this.update(cx, |this, cx| match details {
                Ok(details) => this.details.update(cx, |it, cx| it.set(Some(details), cx)),
                Err(error) => report(&error, cx),
            })
            .ok();
        });
    }

    fn on_search(
        &mut self,
        _: &Entity<SearchView>,
        event: &SearchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SearchEvent::Changed(text) => self.search_for(text, cx),
            SearchEvent::Step(next) => {
                self.history.update(cx, |history, cx| history.step_found(*next, cx));
            }
            SearchEvent::Leave => self.history.update(cx, |it, cx| it.focus(window, cx)),
        }
    }

    fn search_for(&mut self, text: &str, cx: &mut Context<Self>) {
        // The one that was running stops here.
        self.searching = Task::ready(());
        let query = match SearchQuery::parse(text) {
            Ok(query) => Some(query).filter(|query| !query.is_empty()),
            Err(problem) => {
                self.history.update(cx, |it, cx| it.set_search(None, cx));
                let problem = Some(problem.to_string().into());
                let status = SearchStatus { problem, ..SearchStatus::default() };
                return self.search.update(cx, |it, cx| it.set_status(Some(status), cx));
            }
        };
        self.history.update(cx, |it, cx| it.set_search(query.clone(), cx));
        let Some(query) = query else {
            return self.search.update(cx, |it, cx| it.set_status(None, cx));
        };
        self.is_searching = true;
        self.update_search_status(cx);
        let repository = self.repository.clone();
        let head = self.view.read(cx).references().read(cx).references().head.clone();
        self.searching = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING).await;
            let canceller = Canceller::default();
            let cancelled = canceller.listener();
            let (sender, receiver) = async_channel::unbounded();
            let search = cx.background_spawn(async move {
                let tell = |found| {
                    sender.try_send(found).ok();
                };
                repository.search(&query, head.as_deref(), &cancelled, tell)
            });
            while let Ok(found) = receiver.recv().await {
                let added = this.update(cx, |this, cx| {
                    this.history.update(cx, |it, cx| it.add_found(found, cx));
                    this.update_search_status(cx);
                });
                if added.is_err() {
                    return;
                }
            }
            let result = search.await;
            this.update(cx, |this, cx| {
                this.is_searching = false;
                this.update_search_status(cx);
                if let Err(error) = result {
                    report(&error, cx);
                }
            })
            .ok();
            drop(canceller);
        });
    }

    fn update_search_status(&mut self, cx: &mut Context<Self>) {
        let history = self.history.read(cx);
        if !history.has_search() {
            return;
        }
        let status = SearchStatus {
            is_searching: self.is_searching,
            found: history.found().len(),
            current: history.current_found().map(|index| index + 1),
            problem: None,
        };
        self.search.update(cx, |it, cx| it.set_status(Some(status), cx));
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

    /// Looks at what may have changed and updates only what did.
    fn refresh(&mut self, changed: Changed, cx: &mut Context<Self>) -> Task<()> {
        self.reading_ways_back = self.read_ways_back(cx);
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
                let has_ended = shown.operation.is_some() && status.operation.is_none();
                if status.operation != shown.operation {
                    self.conflicts.update(cx, |it, _| it.forget_notes());
                }
                if has_ended {
                    cx.emit(SessionEvent::OperationEnded);
                }
                self.view.update(cx, |view, cx| view.set_status(status, cx));
            }
            self.refresh_diff(cx);
            self.refresh_conflicts(cx);
        }
        if let Some((last_fetch, pull)) = news.server {
            self.view.update(cx, |view, cx| view.set_server(last_fetch, pull, cx));
        }
        let list = self.view.read(cx).references().clone();
        if let Some((state, references)) = news.references.filter(|_| look > self.shown_references)
        {
            self.shown_references = look;
            self.references_state = state;
            self.history.update(cx, |it, cx| it.set_references(&references, cx));
            let commit_box = self.view.read(cx).commit_box().clone();
            let has_server = !references.remotes.is_empty();
            commit_box.update(cx, |it, cx| it.set_has_server(has_server, cx));
            list.update(cx, |it, cx| it.set(references, cx));
        }
        let files = self.view.read(cx).status().changed_files();
        self.history.update(cx, |it, cx| it.set_local_files(files, cx));
        let history_of = HistoryOf::new(list.read(cx).references(), files > 0);
        if self.history_of.as_ref() != Some(&history_of) {
            self.history_of = Some(history_of.clone());
            self.read_history(history_of, cx);
        }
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

    /// The list on screen stays until the first page of the new one arrives.
    fn read_history(&mut self, history_of: HistoryOf, cx: &mut Context<Self>) {
        let mut reader =
            HistoryReader::new(self.repository.clone(), history_of.head, history_of.stashes);
        // The commits in sight are in the first page, or else the list would jump.
        let first = self.history.read(cx).top_row() + FIRST_PAGE;
        let start = cx.background_spawn(async move {
            let local = history_of.has_local_changes.then(|| reader.local_changes());
            reader.next(first).map(|page| (local, page, reader))
        });
        self.reading = cx.spawn(async move |this, cx| {
            let (local, page, mut reader) = match start.await {
                Ok(start) => start,
                Err(error) => return this.update(cx, |_, cx| report(&error, cx)).unwrap_or(()),
            };
            let shown = this.update(cx, |this, cx| {
                let files = this.view.read(cx).status().changed_files();
                this.history.update(cx, |it, cx| {
                    it.set(local.map(|row| (files, row)), page, cx);
                    let is_gone = match it.selected() {
                        // What someone opens a repository to see.
                        None => true,
                        Some(Selection::Local) => !it.has_local_changes(),
                        // It may be in the next pages.
                        Some(Selection::Commit(_)) => false,
                    };
                    if is_gone {
                        it.select_first(cx);
                    }
                });
                this.show_people(cx);
                this.read_git_template(cx);
            });
            if shown.is_err() {
                return;
            }
            while !reader.is_complete() {
                let next = cx.background_spawn(async move {
                    let page = reader.next(NEXT_PAGE);
                    (reader, page)
                });
                let (read, page) = next.await;
                reader = read;
                let added = this.update(cx, |this, cx| match page {
                    Ok(page) => {
                        this.history.update(cx, |it, cx| it.add_page(page, cx));
                        true
                    }
                    Err(error) => {
                        report(&error, cx);
                        false
                    }
                });
                if !added.unwrap_or(false) {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                this.history.update(cx, |it, cx| {
                    if it.selected().is_some() && !it.has_selected() {
                        it.select_first(cx);
                    }
                });
            })
            .ok();
        });
    }
}

/// For a file that was renamed, both names.
fn paths(files: &[Change]) -> Vec<PathBuf> {
    files.iter().flat_map(|it| it.original.iter().chain([&it.path])).cloned().collect()
}

fn report(error: &GitError, cx: &mut Context<RepositorySession>) {
    cx.emit(SessionEvent::Problem(error.to_string().into()));
}
