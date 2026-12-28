//! An open repository: reads it in the background and hands the result to its view.

use std::time::Duration;

use gitatlas_core::{
    config::Layout,
    vcs::git::{
        Canceller, Change, DiffSource, GitError, GraphRow, HistoryPage, HistoryReader, References,
        Repository, SearchQuery, Status,
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task, Window};

use crate::views::repository::{
    RepositoryView, SideTab,
    details::{DetailsEvent, DetailsView},
    diff::{DiffContent, DiffPanelEvent, DiffView},
    files::{FilesEvent, FilesView, SectionKind},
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something the user should know went wrong.
    Problem(SharedString),
}

pub struct RepositorySession {
    repository: Repository,
    view: Entity<RepositoryView>,
    history: Entity<HistoryView>,
    details: Entity<DetailsView>,
    diff: Entity<DiffView>,
    search: Entity<SearchView>,
    reading: Task<()>,
    reading_details: Task<()>,
    reading_diff: Task<()>,
    /// Dropping it stops the search.
    searching: Task<()>,
    is_searching: bool,
}

impl EventEmitter<SessionEvent> for RepositorySession {}

/// What the first screen of the history needs.
struct Start {
    references: References,
    local: Option<(usize, GraphRow)>,
    page: HistoryPage,
    reader: HistoryReader,
}

fn start(repository: Repository, changed: usize) -> Result<Start, GitError> {
    let references = repository.references()?;
    let mut reader = HistoryReader::new(repository, references.head.clone());
    let local = (changed > 0).then(|| (changed, reader.local_changes()));
    let page = reader.next(FIRST_PAGE)?;
    Ok(Start { references, local, page, reader })
}

impl RepositorySession {
    pub fn new(
        repository: Repository,
        status: Status,
        layout: Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let changed = status.changed_files();
        let view = cx.new(|cx| RepositoryView::new(repository.name(), status, layout, cx));
        let history = view.read(cx).history().clone();
        let details = view.read(cx).details().clone();
        cx.subscribe(&history, |this, _, event, cx| match event {
            HistoryEvent::Select(selection) => this.show_selection(selection, cx),
        })
        .detach();
        cx.subscribe(&details, |this, _, event, cx| match event {
            DetailsEvent::GoTo(hash) => this.go_to(hash, cx),
        })
        .detach();
        let references = view.read(cx).references().clone();
        cx.subscribe(&references, |this, _, event, cx| {
            if let ReferencesEvent::GoTo(hash) = event {
                this.go_to(hash, cx);
            }
        })
        .detach();
        for files in Self::file_lists(&view, cx) {
            cx.subscribe(&files, |this, files, event, cx| match event {
                FilesEvent::Open(kind, change) => this.open_file(&files, *kind, change, cx),
            })
            .detach();
        }
        let diff = view.read(cx).diff().clone();
        cx.subscribe(&diff, Self::on_diff_event).detach();
        let search = view.read(cx).search().clone();
        cx.subscribe_in(&search, window, Self::on_search).detach();
        let mut this = Self {
            repository,
            view,
            history,
            details,
            diff,
            search,
            reading: Task::ready(()),
            reading_details: Task::ready(()),
            reading_diff: Task::ready(()),
            searching: Task::ready(()),
            is_searching: false,
        };
        this.read_history(changed, cx);
        this
    }

    pub fn view(&self) -> &Entity<RepositoryView> {
        &self.view
    }

    fn go_to(&mut self, hash: &str, cx: &mut Context<Self>) {
        if !self.history.update(cx, |history, cx| history.go_to(hash, cx)) {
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
        let change = change.clone();
        let source = match kind {
            SectionKind::Staged => DiffSource::Staged(change),
            SectionKind::Unstaged | SectionKind::Conflicts => DiffSource::Unstaged(change),
            SectionKind::Commit => {
                let Some(details) = self.details.read(cx).details() else { return };
                DiffSource::Commit { hash: details.commit.hash.clone(), change }
            }
        };
        self.read_diff(source, cx);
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
        match *event {
            DiffPanelEvent::Close => self.close_diff(cx),
            DiffPanelEvent::Split(split) => self.view.update(cx, |view, cx| {
                view.change_layout(|layout| layout.diff_split = split, cx);
            }),
            DiffPanelEvent::IgnoreSpaces(ignore) => {
                let source = self.diff.update(cx, |diff, cx| {
                    diff.set_ignore_spaces(ignore, cx);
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
        let hash = match selection {
            Selection::Local => {
                return self.view.update(cx, |it, cx| it.show_side(SideTab::Changes, cx));
            }
            Selection::Commit(hash) => hash.clone(),
        };
        self.view.update(cx, |it, cx| it.show_side(SideTab::Commit, cx));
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

    fn read_history(&mut self, changed: usize, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let started = cx.background_spawn(async move { start(repository, changed) });
        self.reading = cx.spawn(async move |this, cx| {
            let Start { references, local, page, mut reader } = match started.await {
                Ok(start) => start,
                Err(error) => return this.update(cx, |_, cx| report(&error, cx)).unwrap_or(()),
            };
            let shown = this.update(cx, |this, cx| {
                let list = this.view.read(cx).references().clone();
                list.update(cx, |it, cx| it.set(references.clone(), cx));
                this.history.update(cx, |it, cx| {
                    it.set(local, page, &references, cx);
                    // What someone opens a repository to see.
                    if it.selected().is_none() {
                        it.select_first(cx);
                    }
                });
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
        });
    }
}

fn report(error: &GitError, cx: &mut Context<RepositorySession>) {
    cx.emit(SessionEvent::Problem(error.to_string().into()));
}
