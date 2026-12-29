//! What of the repository the graph has: the user picks the branches and tags.

use gitatlas_core::{config::GraphChange, vcs::git::References};
use gpui_kit::Context;

use super::{RepositorySession, SessionEvent};
use crate::views::repository::seen::Seen;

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
        self.view.update(cx, |view, cx| view.set_references(references, seen, cx));
    }
}
