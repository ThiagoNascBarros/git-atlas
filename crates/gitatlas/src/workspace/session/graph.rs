//! What of the repository the graph has: the user picks the branches and tags.

use gitatlas_core::{
    config::GraphChange,
    vcs::git::{HistoryReader, References},
};
use gpui_kit::{App, AppContext as _, Context};

use super::{RepositorySession, SessionEvent, look::HistoryOf, report};
use crate::views::repository::{history::Selection, seen::Seen};

/// Enough for the first screen, so that it shows at once.
const FIRST_PAGE: usize = 1_000;
/// What comes after it, without anyone having to scroll.
const NEXT_PAGE: usize = 50_000;

impl RepositorySession {
    pub fn change_graph(&mut self, change: GraphChange, cx: &mut Context<Self>) {
        let before = self.graph.clone();
        self.graph.change(change);
        if self.graph == before {
            return;
        }
        cx.emit(SessionEvent::Graph(self.graph.clone()));
        let references = self.view.read(cx).references().read(cx).references().clone();
        self.set_references(references, cx);
        self.refresh_history(cx);
        self.search_again(cx);
    }

    /// Shows them with the signs of what the graph has.
    pub(super) fn set_references(&mut self, references: References, cx: &mut Context<Self>) {
        let seen = Seen::new(&self.graph, &references);
        let has_server = !references.remotes.is_empty();
        self.view.update(cx, |view, cx| {
            view.commit_box().update(cx, |it, cx| it.set_has_server(has_server, cx));
            view.set_references(references, seen, cx);
        });
    }

    /// There is a file or a list in its place.
    pub fn is_graph_covered(&self, cx: &App) -> bool {
        self.file.read(cx).subject().is_some() || self.reflog.read(cx).is_open()
    }

    pub(super) fn go_to(&mut self, hash: &str, cx: &mut Context<Self>) {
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

    /// Selects a commit even if the graph does not have it, or not yet.
    pub(super) fn show_in_graph(&mut self, hash: String, cx: &mut Context<Self>) {
        self.history.update(cx, |history, cx| {
            if !history.go_to(&hash, cx) {
                history.select(Selection::Commit(hash), cx);
            }
        });
    }

    /// Reads the list of commits again, if it is not the same.
    pub(super) fn refresh_history(&mut self, cx: &mut Context<Self>) {
        let view = self.view.read(cx);
        let files = view.status().changed_files();
        let references = view.references().read(cx).references();
        let history_of = HistoryOf::new(references, &self.graph, files > 0);
        if self.history_of.as_ref() != Some(&history_of) {
            self.history_of = Some(history_of.clone());
            self.read_history(history_of, cx);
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
