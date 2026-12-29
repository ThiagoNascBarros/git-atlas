//! An open repository: reads it in the background and hands the result to its view.

mod branches;
mod commit;
mod file;
mod graph;
mod operations;
mod search;

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gitatlas_core::{
    config::{GraphFilter, Layout},
    vcs::{
        engine::{Engine, NewCommit},
        git::{
            Change, ChangeKind, Changed, DiffSource, GitError, HistoryReader, References,
            Repository, SigningProblem, Stash, Status, Tips, Watcher,
        },
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task, Window};

pub use self::branches::Trip;
use crate::views::repository::{
    RepositoryView, SideTab,
    details::{DetailsEvent, DetailsView},
    diff::{DiffContent, DiffPanelEvent, DiffView},
    file::{FileTab, FileView},
    files::{FilesView, SectionKind},
    history::{HistoryEvent, HistoryView, Selection},
    references::ReferencesEvent,
    search::SearchView,
};

/// Enough for the first screen, so that it shows at once.
const FIRST_PAGE: usize = 1_000;
/// What comes after it, without anyone having to scroll.
const NEXT_PAGE: usize = 50_000;
/// Programs change many files at once: how long to wait for the others.
const SETTLING: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something the user should know went wrong.
    Problem(SharedString),
    /// Something was done that the user may want to take back, by its place in the journal.
    Done { text: SharedString, entry: u64 },
    /// The same, when there is no way back.
    Told(SharedString),
    /// The user chose something else to see in the graph.
    Graph(GraphFilter),
    /// These changes would be lost on the way: someone has to choose.
    InTheWay { trip: Trip, files: Vec<PathBuf> },
    /// Git could not sign the commit, and it was not made.
    NotSigned { commit: NewCommit, problem: SigningProblem, output: String },
}

pub struct RepositorySession {
    /// All that writes goes through it.
    engine: Arc<Engine>,
    repository: Repository,
    view: Entity<RepositoryView>,
    history: Entity<HistoryView>,
    details: Entity<DetailsView>,
    diff: Entity<DiffView>,
    file: Entity<FileView>,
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
    reading_ways_back: Task<()>,
    /// Dropping it stops the search.
    searching: Task<()>,
    is_searching: bool,
}

impl EventEmitter<SessionEvent> for RepositorySession {}

/// What the list of commits depends on. While it is the same, so is the list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HistoryOf {
    head: Option<String>,
    tips: Tips,
    /// Where the tips are now.
    commits: BTreeSet<String>,
    has_local_changes: bool,
    stashes: Vec<Stash>,
}

impl HistoryOf {
    fn new(references: &References, filter: &GraphFilter, has_local_changes: bool) -> Self {
        let filter = filter.existing(references);
        let local = references.local.iter().map(|branch| &branch.hash);
        let remote = references.remote.iter().map(|branch| &branch.hash);
        let commits = local.chain(remote).chain(references.tags.iter().map(|tag| &tag.hash));
        // Without what is checked out, there is nowhere to put its changes.
        let has_head = filter.has_head(references);
        Self {
            head: references.head.clone().filter(|_| has_head),
            tips: filter.tips(references),
            commits: commits.cloned().collect(),
            has_local_changes: has_local_changes && has_head,
            stashes: if filter.has_stashes() { references.stashes.clone() } else { Vec::new() },
        }
    }
}

/// What changed since the last look.
#[derive(Default)]
struct News {
    status: Option<Status>,
    references: Option<(String, References)>,
}

fn look(repository: &Repository, changed: &Changed, known: &str) -> Result<News, GitError> {
    let mut news = News::default();
    if changed.files {
        news.status = Some(repository.status()?);
    }
    if changed.references {
        // Before the references: if they change in between, the next look sees it.
        let state = repository.references_state()?;
        if state != known {
            news.references = Some((state, repository.references()?));
        }
    }
    Ok(news)
}

impl RepositorySession {
    pub fn new(
        engine: Engine,
        status: Status,
        layout: Layout,
        graph: GraphFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let repository = engine.repository().clone();
        let view = cx.new(|cx| RepositoryView::new(repository.name(), status, layout, cx));
        let history = view.read(cx).history().clone();
        let details = view.read(cx).details().clone();
        cx.subscribe(&history, |this, _, event, cx| match event {
            HistoryEvent::Select(selection) => this.show_selection(selection, cx),
            // Who is looking at a file goes on.
            HistoryEvent::Fall(_) if this.file.read(cx).subject().is_some() => {}
            HistoryEvent::Fall(selection) => this.show_selection(selection, cx),
            // For who has the window.
            HistoryEvent::Ask(_) => {}
        })
        .detach();
        cx.subscribe(&details, |this, _, event, cx| match event {
            DetailsEvent::GoTo(hash) => this.go_to(hash, cx),
            DetailsEvent::Stash(action, hash) => this.on_stash(*action, hash.clone(), cx),
        })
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
        let file = view.read(cx).file().clone();
        cx.subscribe_in(&file, window, Self::on_file_event).detach();
        let search = view.read(cx).search().clone();
        cx.subscribe_in(&search, window, Self::on_search).detach();
        let mut this = Self {
            engine: Arc::new(engine),
            repository,
            view,
            history,
            details,
            diff,
            file,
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
            reading_ways_back: Task::ready(()),
            searching: Task::ready(()),
            is_searching: false,
        };
        this.watch(window, cx);
        this
    }

    pub fn root(&self) -> &std::path::Path {
        self.repository.root()
    }

    pub fn view(&self) -> &Entity<RepositoryView> {
        &self.view
    }

    fn go_to(&mut self, hash: &str, cx: &mut Context<Self>) {
        if self.history.update(cx, |history, cx| history.go_to(hash, cx)) {
            return;
        }
        if self.view.read(cx).seen().filter.is_active() {
            // The graph does not have it because the user asked, but it still can be seen.
            let selection = Selection::Commit(hash.to_owned());
            self.history.update(cx, |history, cx| history.select(selection, cx));
        } else {
            cx.emit(SessionEvent::Problem("O histórico não tem este commit.".into()));
        }
    }

    /// The files with local changes and the files of the commit.
    fn file_lists(view: &Entity<RepositoryView>, cx: &App) -> [Entity<FilesView>; 2] {
        let view = view.read(cx);
        [view.files().clone(), view.details().read(cx).files().clone()]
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
        // It is in the place of the graph, and someone went to a commit there.
        self.file.update(cx, |it, cx| it.close(cx));
        self.update_search_status(cx);
        let hash = match selection {
            Selection::Local => {
                return self.view.update(cx, |it, cx| it.show_side(SideTab::Changes, cx));
            }
            Selection::Commit(hash) => hash.clone(),
        };
        self.show_commit(hash, cx);
    }

    fn show_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        self.view.update(cx, |it, cx| it.show_side(SideTab::Commit, cx));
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

    /// Looks at what may have changed and updates only what did.
    fn refresh(&mut self, changed: Changed, cx: &mut Context<Self>) -> Task<()> {
        self.reading_ways_back = self.read_ways_back(cx);
        self.looks += 1;
        let look_number = self.looks;
        let (repository, known) = (self.repository.clone(), self.references_state.clone());
        let news = cx.background_spawn(async move { look(&repository, &changed, &known) });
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
        if let Some(status) = news.status.filter(|_| look > self.shown_status) {
            self.shown_status = look;
            if status != *self.view.read(cx).status() {
                self.view.update(cx, |view, cx| view.set_status(status, cx));
            }
            self.refresh_diff(cx);
            self.refresh_file(cx);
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

    /// Reads the list of commits again, if it is not the same.
    fn refresh_history(&mut self, cx: &mut Context<Self>) {
        let view = self.view.read(cx);
        let files = view.status().changed_files();
        let references = view.references().read(cx).references();
        let history_of = HistoryOf::new(references, &self.graph, files > 0);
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
            None | Some(DiffSource::Commit { .. }) => return,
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
            HistoryReader::new(self.repository.clone(), history_of.head, history_of.stashes)
                .starting_at(history_of.tips);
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
