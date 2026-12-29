//! Showing what is different between two points.

use gitatlas_core::vcs::git::DiffSource;
use gpui_kit::{AppContext as _, Context, Task};

use super::{RepositorySession, report};
use crate::views::repository::{
    Side,
    comparison::{ComparisonEvent, Sides},
    history::Selection,
    menu::Origin,
};

impl RepositorySession {
    pub(super) fn on_comparison_event(&mut self, event: &ComparisonEvent, cx: &mut Context<Self>) {
        match event {
            ComparisonEvent::GoTo(hash) => self.go_to(hash, cx),
            ComparisonEvent::Swap => {
                let sides = self.comparison.read(cx).ready().map(|(sides, _)| sides.clone());
                if let Some(Sides { old, new: Some(new) }) = sides {
                    self.compare(Sides { old: new, new: Some(old) }, cx);
                }
            }
        }
    }

    /// The next commit selected is the other side.
    pub fn compare_with(&mut self, from: Origin, cx: &mut Context<Self>) {
        self.close_diff(cx);
        self.reading_comparison = Task::ready(());
        self.history.update(cx, |it, cx| it.wait_for_other(Some(from.revision.clone()), cx));
        self.comparison.update(cx, |it, cx| it.wait(from, cx));
        self.view.update(cx, |it, cx| it.show_side(Side::Comparison, cx));
    }

    pub fn compare(&mut self, sides: Sides, cx: &mut Context<Self>) {
        self.close_diff(cx);
        self.read_comparison(sides, false, cx);
    }

    fn read_comparison(&mut self, sides: Sides, is_again: bool, cx: &mut Context<Self>) {
        let (repository, asked) = (self.repository.clone(), sides.clone());
        let comparison = cx.background_spawn(async move {
            let new = asked.new.as_ref().map(|new| new.revision.as_str());
            repository.compare(&asked.old.revision, new)
        });
        self.reading_comparison = cx.spawn(async move |this, cx| {
            let comparison = comparison.await;
            this.update(cx, |this, cx| {
                let comparison = match comparison {
                    Ok(comparison) => comparison,
                    // One of the two is gone.
                    Err(_) if is_again => return this.close_comparison(cx),
                    Err(error) => return report(&error, cx),
                };
                let shown = this.comparison.read(cx).ready();
                if is_again && shown.is_some_and(|(_, shown)| *shown == comparison) {
                    return;
                }
                let side = this.view.read(cx).side();
                if !is_again || side == Side::Comparison {
                    let (old, new) = (comparison.old.clone(), comparison.new.clone());
                    this.history.update(cx, |it, cx| it.show_compared(old, new, cx));
                }
                let history = this.history.read(cx);
                let new = comparison.new.as_deref().and_then(|new| history.lane_of(new));
                let lanes = (history.lane_of(&comparison.old), new);
                this.comparison.update(cx, |it, cx| it.set(sides, comparison, lanes, cx));
                if is_again {
                    this.refresh_compared_file(cx);
                } else {
                    this.view.update(cx, |it, cx| it.show_side(Side::Comparison, cx));
                }
            })
            .ok();
        });
    }

    /// The open file may be something else now.
    fn refresh_compared_file(&mut self, cx: &mut Context<Self>) {
        let Some(DiffSource::Between { change, .. }) = self.diff.read(cx).source() else { return };
        let Some((_, comparison)) = self.comparison.read(cx).ready() else { return };
        let change = comparison.files.iter().find(|it| it.path == change.path).cloned();
        let (old, new) = (comparison.old.clone(), comparison.new.clone());
        match change {
            Some(change) => self.read_diff(DiffSource::Between { old, new, change }, cx),
            None => self.close_diff(cx),
        }
    }

    /// Something changed in the repository.
    pub(super) fn refresh_comparison(
        &mut self,
        has_files: bool,
        has_references: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((sides, _)) = self.comparison.read(cx).ready() else { return };
        if has_references || has_files && sides.new.is_none() {
            self.read_comparison(sides.clone(), true, cx);
        }
    }

    /// Whether what was selected is for a comparison, and not to be shown by itself.
    pub(super) fn takes_selection(
        &mut self,
        selection: &Selection,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(old) = self.comparison.read(cx).waiting().cloned() else {
            // Who came from the list of the comparison may want to go back to it.
            let is_listed = match selection {
                Selection::Commit(hash) => self.comparison.read(cx).lists(hash),
                Selection::Local => false,
            };
            if !is_listed {
                self.forget_comparison(cx);
            }
            return false;
        };
        let new = match selection {
            // It would be the same on both sides.
            Selection::Commit(hash) if *hash == old.revision => return true,
            Selection::Commit(hash) => Some(Origin::of_commit(hash)),
            Selection::Local => None,
        };
        self.compare(Sides { old, new }, cx);
        true
    }

    fn forget_comparison(&mut self, cx: &mut Context<Self>) {
        self.reading_comparison = Task::ready(());
        self.history.update(cx, |it, cx| it.wait_for_other(None, cx));
        self.comparison.update(cx, |it, cx| it.clear(cx));
    }

    /// Back to what is selected in the history.
    pub(super) fn close_comparison(&mut self, cx: &mut Context<Self>) {
        self.forget_comparison(cx);
        if self.view.read(cx).side() == Side::Comparison {
            self.history.update(cx, |history, cx| match history.selected().cloned() {
                Some(selection) => history.select(selection, cx),
                None => history.select_first(cx),
            });
        }
    }

    /// From one of its commits.
    pub(super) fn back_to_comparison(&mut self, cx: &mut Context<Self>) {
        let Some((_, comparison)) = self.comparison.read(cx).ready() else { return };
        let (old, new) = (comparison.old.clone(), comparison.new.clone());
        self.close_diff(cx);
        self.history.update(cx, |it, cx| it.show_compared(old, new, cx));
        self.view.update(cx, |it, cx| it.show_side(Side::Comparison, cx));
    }
}
