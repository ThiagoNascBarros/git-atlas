//! The history and the blame of a file: what they need is read in the background.

use gitatlas_core::vcs::git::{
    ChangeKind, DiffSource, FileDiff, FileRevision, FileVersion, GitError,
};
use gpui_kit::{AppContext as _, ClipboardItem, Context, Entity, Task, Window};

use super::{RepositorySession, SessionEvent, report};
use crate::views::repository::{
    diff::DiffContent,
    file::{BlameText, FileEvent, FileTab, FileView, LinesOf, Subject, prepare},
};

impl RepositorySession {
    /// Opens the file of a comparison in the place of the graph.
    pub(super) fn look_at_file(
        &mut self,
        source: &DiffSource,
        tab: FileTab,
        cx: &mut Context<Self>,
    ) {
        let change = source.change();
        let is_gone = change.kind == ChangeKind::Deleted;
        let subject = match source {
            DiffSource::Commit { hash, .. } => Subject {
                start: FileVersion::at(hash.clone(), change.path.clone()),
                original: None,
                is_changed: false,
            },
            // There is nothing in the folder to look at.
            _ if is_gone => Subject {
                start: FileVersion::at("HEAD", change.path.clone()),
                original: None,
                is_changed: false,
            },
            _ => {
                // Only the staged change knows about a new name.
                let staged = &self.view.read(cx).status().staged;
                let staged = staged.iter().find(|it| it.path == change.path);
                let original = change.original.clone().or_else(|| staged?.original.clone());
                Subject { start: FileVersion::now(change.path.clone()), original, is_changed: true }
            }
        };
        // A commit that removed the file has no lines of it.
        let is_empty = is_gone && matches!(source, DiffSource::Commit { .. });
        let tab = if is_empty { FileTab::History } else { tab };
        self.close_diff(cx);
        self.file.update(cx, |it, cx| it.open(subject, tab, cx));
    }

    /// Reads it again, if it is about what is in the folder.
    pub(super) fn refresh_file(&mut self, cx: &mut Context<Self>) {
        let Some(subject) = self.file.read(cx).subject() else { return };
        let status = self.view.read(cx).status();
        let mut changed = status.staged.iter().chain(&status.changes).chain(&status.conflicts);
        let is_changed = changed.any(|it| it.path == subject.start.path);
        self.file.update(cx, |it, cx| it.refresh(is_changed, cx));
    }

    pub(super) fn on_file_event(
        &mut self,
        _: &Entity<FileView>,
        event: &FileEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FileEvent::Close => self.close_file(cx),
            FileEvent::ReadBlame(version) => self.read_blame(version.clone(), cx),
            FileEvent::ReadHistory(subject) => self.read_file_history(subject.clone(), cx),
            FileEvent::ReadLines(subject, lines) => {
                self.read_line_history(subject.clone(), lines.clone(), cx);
            }
            FileEvent::Commit(hash) => {
                self.close_diff(cx);
                self.show_commit(hash.clone(), cx);
            }
            FileEvent::Revision(revision) => self.show_revision(revision, cx),
            FileEvent::GoTo(hash) => self.go_to(hash, cx),
            FileEvent::CopyHash(hash) => {
                cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()));
                cx.emit(SessionEvent::Told("Hash copiado".into()));
            }
        }
        // It had the keyboard, and the graph is there now.
        if self.file.read(cx).subject().is_none() {
            self.history.update(cx, |it, cx| it.focus(window, cx));
        }
    }

    fn close_file(&mut self, cx: &mut Context<Self>) {
        self.reading_blame = Task::ready(());
        self.reading_revisions = Task::ready(());
        self.reading_lines = Task::ready(());
        self.file.update(cx, |it, cx| it.close(cx));
        // The panel on the right goes back to what the graph has selected.
        match self.history.read(cx).selected().cloned() {
            Some(selection) => self.show_selection(&selection, cx),
            None => self.close_diff(cx),
        }
    }

    fn read_blame(&mut self, version: FileVersion, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let asked = version.clone();
        let text = cx.background_spawn(async move {
            let version = repository.last_change(version)?;
            let text = prepare(repository.blame(&version)?, &version.path);
            Ok::<_, GitError>((version, text))
        });
        self.reading_blame = cx.spawn(async move |this, cx| {
            let text = text.await;
            this.update(cx, |this, cx| match text {
                Ok((version, text)) => {
                    this.file.update(cx, |it, cx| it.set_blame(version, text, cx));
                }
                Err(error) => {
                    report(&error, cx);
                    this.file.update(cx, |it, cx| it.set_blame(asked, BlameText::unread(), cx));
                }
            })
            .ok();
        });
    }

    fn read_file_history(&mut self, subject: Subject, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let revisions = cx.background_spawn(async move {
            // Without a commit there is no history, and that is not an error.
            if subject.start.commit.is_none() && repository.head()?.is_none() {
                return Ok(Vec::new());
            }
            repository.file_history(subject.start.commit.as_deref(), subject.path_in_history())
        });
        self.reading_revisions = Self::show_revisions(revisions, FileView::set_history, cx);
    }

    fn read_line_history(&mut self, subject: Subject, of: LinesOf, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let revisions = cx.background_spawn(async move {
            let LinesOf { version, lines } = of;
            let original = subject.original.as_deref();
            repository.line_history(version.commit.as_deref(), &version.path, original, lines)
        });
        self.reading_lines = Self::show_revisions(revisions, FileView::set_lines, cx);
    }

    fn show_revisions(
        revisions: Task<Result<Vec<FileRevision>, GitError>>,
        show: fn(&mut FileView, Vec<FileRevision>, &mut Context<FileView>),
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let revisions = revisions.await;
            this.update(cx, |this, cx| {
                let revisions = revisions.unwrap_or_else(|error| {
                    report(&error, cx);
                    Vec::new()
                });
                this.file.update(cx, |it, cx| show(it, revisions, cx));
            })
            .ok();
        })
    }

    /// What the commit is, on the right, and what it did to the file or to the lines, below.
    fn show_revision(&mut self, revision: &FileRevision, cx: &mut Context<Self>) {
        let hash = revision.commit.hash.clone();
        self.show_commit(hash.clone(), cx);
        let source = DiffSource::Commit { hash, change: revision.change.clone() };
        let Some(patch) = revision.patch.clone() else { return self.read_diff(source, cx) };
        let content = cx.background_spawn(async move {
            let content = DiffContent::new(FileDiff::Lines(patch), &source.change().path);
            (source, content)
        });
        self.reading_diff = cx.spawn(async move |this, cx| {
            let (source, content) = content.await;
            this.update(cx, |this, cx| {
                this.diff.update(cx, |it, cx| it.show(source, content, cx));
            })
            .ok();
        });
    }
}
