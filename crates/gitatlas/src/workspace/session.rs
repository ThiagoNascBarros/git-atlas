//! An open repository: reads it in the background and hands the result to its view.

use gitatlas_core::{
    config::Layout,
    vcs::git::{GitError, GraphRow, HistoryPage, HistoryReader, References, Repository, Status},
};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, SharedString, Task};

use crate::views::repository::{RepositoryView, history::HistoryView};

/// Enough for the first screen, so that it shows at once.
const FIRST_PAGE: usize = 1_000;
/// What comes after it, without anyone having to scroll.
const NEXT_PAGE: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something the user should know went wrong.
    Problem(SharedString),
}

pub struct RepositorySession {
    repository: Repository,
    view: Entity<RepositoryView>,
    history: Entity<HistoryView>,
    reading: Task<()>,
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
        cx: &mut Context<Self>,
    ) -> Self {
        let changed = status.changed_files();
        let view = cx.new(|cx| RepositoryView::new(repository.name(), status, layout, cx));
        let history = view.read(cx).history().clone();
        let mut this = Self { repository, view, history, reading: Task::ready(()) };
        this.read_history(changed, cx);
        this
    }

    pub fn view(&self) -> &Entity<RepositoryView> {
        &self.view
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
                this.history.update(cx, |it, cx| it.set(local, page, &references, cx));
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
