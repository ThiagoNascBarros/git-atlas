//! Where the references have been: what the view asks for is read in the background.

use gpui_kit::{AppContext as _, Context, Entity, Task, Window};

use super::{RepositorySession, report};
use crate::views::repository::reflog::{ReflogEvent, ReflogView};

impl RepositorySession {
    pub(super) fn open_reflog(&mut self, cx: &mut Context<Self>) {
        self.close_diff(cx);
        self.file.update(cx, |it, cx| it.close(cx));
        self.reflog.update(cx, |it, cx| it.open(cx));
    }

    pub(super) fn on_reflog_event(
        &mut self,
        _: &Entity<ReflogView>,
        event: &ReflogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ReflogEvent::Close => {
                self.reading_reflog = Task::ready(());
                self.reflog.update(cx, |it, cx| it.close(cx));
                self.back_to_graph(cx);
                // It had the keyboard.
                self.history.update(cx, |it, cx| it.focus(window, cx));
            }
            ReflogEvent::Read(reference) => self.read_reflog(reference.clone(), cx),
            ReflogEvent::Chosen => {
                let hash = self.reflog.read(cx).chosen().map(|entry| entry.hash.clone());
                if let Some(hash) = hash {
                    self.close_diff(cx);
                    self.show_commit(hash, cx);
                    self.tell_if_lost(cx);
                }
            }
            // For who has the window.
            ReflogEvent::Ask(_) => {}
        }
    }

    /// The panel on the right goes back to what the graph has selected.
    pub(super) fn back_to_graph(&mut self, cx: &mut Context<Self>) {
        match self.history.read(cx).selected().cloned() {
            Some(selection) => self.show_selection(&selection, cx),
            None => self.close_diff(cx),
        }
    }

    fn read_reflog(&mut self, reference: String, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let entries = cx.background_spawn(async move { repository.reflog(&reference) });
        self.reading_reflog = cx.spawn(async move |this, cx| {
            let entries = entries.await;
            this.update(cx, |this, cx| {
                let entries = entries.unwrap_or_else(|error| {
                    report(&error, cx);
                    Vec::new()
                });
                this.reflog.update(cx, |it, cx| it.set(entries, cx));
                this.tell_if_lost(cx);
            })
            .ok();
        });
    }

    /// The commit on the right may be one that only the reflog has.
    fn tell_if_lost(&mut self, cx: &mut Context<Self>) {
        let lost = self.reflog.read(cx).chosen().filter(|entry| entry.is_lost);
        let lost = lost.map(|entry| entry.hash.clone());
        self.details.update(cx, |it, cx| it.set_lost(lost, cx));
    }
}
