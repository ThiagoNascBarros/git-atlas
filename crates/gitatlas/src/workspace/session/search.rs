//! The search of commits: it runs in the background and stops when another one starts.

use std::time::Duration;

use gitatlas_core::vcs::git::{Canceller, SearchQuery};
use gpui_kit::{AppContext as _, Context, Entity, Task, Window};

use super::{RepositorySession, report};
use crate::views::repository::search::{SearchEvent, SearchStatus, SearchView};

/// How long to wait for the next letter before searching.
const TYPING: Duration = Duration::from_millis(200);

impl RepositorySession {
    pub(super) fn on_search(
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

    /// The graph may have other commits now.
    pub(super) fn search_again(&mut self, cx: &mut Context<Self>) {
        if self.history.read(cx).has_search() {
            let text = self.search.read(cx).text(cx);
            self.search_for(&text, cx);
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
        let references = self.view.read(cx).references().read(cx).references();
        let filter = self.graph.existing(references);
        let tips = filter.tips(references);
        let head = references.head.clone().filter(|_| filter.has_head(references));
        self.searching = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING).await;
            let canceller = Canceller::default();
            let cancelled = canceller.listener();
            let (sender, receiver) = async_channel::unbounded();
            let search = cx.background_spawn(async move {
                let tell = |found| {
                    sender.try_send(found).ok();
                };
                repository.search(&query, &tips, head.as_deref(), &cancelled, tell)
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

    pub(super) fn update_search_status(&mut self, cx: &mut Context<Self>) {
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
}
