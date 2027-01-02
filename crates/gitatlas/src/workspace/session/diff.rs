//! The file that is open under the history: what changed in it.

use gitatlas_core::vcs::git::{Change, ChangeKind, DiffSource, GitError};
use gpui_kit::{App, AppContext as _, Context, Entity, Task};

use super::{RepositorySession, report};
use crate::views::repository::{
    diff::{DiffContent, DiffPanelEvent, DiffView},
    file::FileTab,
    files::{FilesView, SectionKind},
};

impl RepositorySession {
    pub(super) fn open_file(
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
    pub(super) fn source_of(
        &self,
        kind: SectionKind,
        change: Change,
        cx: &App,
    ) -> Option<DiffSource> {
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

    pub(super) fn read_diff(&mut self, source: DiffSource, cx: &mut Context<Self>) {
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

    pub(super) fn close_diff(&mut self, cx: &mut Context<Self>) {
        self.reading_diff = Task::ready(());
        self.diff.update(cx, |it, cx| it.close(cx));
        for list in Self::file_lists(&self.view, cx) {
            list.update(cx, |it, cx| it.unselect(cx));
        }
    }

    pub(super) fn on_diff_event(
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
}
