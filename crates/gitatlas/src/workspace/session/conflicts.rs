//! Solving the files that Git could not join.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use gitatlas_core::{
    tools::Errand,
    vcs::{
        engine::Engine,
        git::{Changed, ConflictFile, GitError, MergeSide},
    },
};
use gpui_kit::{AppContext as _, Context, Entity, Task};

use super::{RepositorySession, operations::done, report};
use crate::views::repository::conflicts::{ConflictContent, ConflictsEvent, ConflictsView, Note};

/// Writes what was solved until now, one after the other, so that the newest is what stays.
pub(super) struct Drafts {
    sender: async_channel::Sender<(Arc<ConflictFile>, String)>,
    /// The newest of each file: the one on the disk may be of a moment ago.
    newest: HashMap<PathBuf, (Arc<ConflictFile>, String)>,
    _writing: Task<()>,
}

impl Drafts {
    pub fn new(engine: Arc<Engine>, cx: &mut Context<RepositorySession>) -> Self {
        let (sender, receiver) = async_channel::unbounded::<(Arc<ConflictFile>, String)>();
        let writing = cx.background_spawn(async move {
            while let Ok((file, text)) = receiver.recv().await {
                let mut waiting = HashMap::from([(file.path.clone(), (file, text))]);
                while let Ok((file, text)) = receiver.try_recv() {
                    waiting.insert(file.path.clone(), (file, text));
                }
                for (file, text) in waiting.values() {
                    // Without it only the way back after closing is lost.
                    engine.save_merge_draft(file, text).ok();
                }
            }
        });
        Self { sender, newest: HashMap::new(), _writing: writing }
    }

    fn keep(&mut self, file: Arc<ConflictFile>, text: String) {
        self.newest.insert(file.path.clone(), (file.clone(), text.clone()));
        self.sender.try_send((file, text)).ok();
    }

    fn of(&self, path: &Path) -> Option<(Arc<ConflictFile>, String)> {
        self.newest.get(path).cloned()
    }
}

/// What was solved before in this same conflict.
fn draft_of(
    engine: &Engine,
    file: &ConflictFile,
    newest: Option<(Arc<ConflictFile>, String)>,
) -> Option<String> {
    let newest = newest.filter(|(of, _)| **of == *file).map(|(_, text)| text);
    newest.or_else(|| engine.merge_draft(file))
}

impl RepositorySession {
    pub(super) fn on_conflicts_event(
        &mut self,
        _: Entity<ConflictsView>,
        event: &ConflictsEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ConflictsEvent::Open(path) => self.open_conflict(path.clone(), cx),
            ConflictsEvent::Draft(file, text) => self.drafts.keep(file.clone(), text.clone()),
            ConflictsEvent::Solve(file, text) => self.solve(file.clone(), text.clone(), cx),
            ConflictsEvent::TakeSide(path, side) => self.take_side(vec![path.clone()], *side, cx),
            ConflictsEvent::Delete(path) => {
                let text = format!("{} foi apagado.", name(path));
                let files = [path.clone()];
                self.operate_and(move |engine| engine.delete_conflicted(&files), done(text), cx);
            }
            ConflictsEvent::OpenIn(path, tool) => {
                self.open_in(Some(tool.clone()), Some(Errand::Merge(path.clone())), cx);
            }
            // For who has the window.
            ConflictsEvent::Tools => {}
            ConflictsEvent::Leave => self.leave_conflicts(cx),
        }
    }

    /// Goes to the file that was open before, or else to the first one.
    pub(super) fn resolve(&mut self, cx: &mut Context<Self>) {
        let status = self.view.read(cx).status();
        let is_waiting = |path: &PathBuf| status.conflicts.iter().any(|it| it.path == *path);
        let selected = self.conflicts.read(cx).selected().filter(|path| is_waiting(path));
        let first = || status.conflicts.first().map(|it| &it.path);
        if let Some(path) = selected.or_else(first).cloned() {
            self.open_conflict(path, cx);
        }
    }

    pub(super) fn leave_conflicts(&mut self, cx: &mut Context<Self>) {
        self.view.update(cx, |it, cx| it.show_conflicts(false, cx));
    }

    pub(super) fn open_conflict(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.close_diff(cx);
        self.view.update(cx, |it, cx| it.show_conflicts(true, cx));
        self.conflicts.update(cx, |it, cx| it.select(path.clone(), cx));
        let (engine, newest) = (self.engine.clone(), self.drafts.of(&path));
        let content = cx.background_spawn(async move {
            let repository = engine.repository();
            let file = repository.conflict(&path)?;
            let draft = draft_of(&engine, &file, newest);
            let size = |side| repository.side_size(&path, side).ok().flatten();
            Ok::<_, GitError>(ConflictContent::new(file, draft.as_deref(), size))
        });
        self.reading_conflict = cx.spawn(async move |this, cx| {
            let content = content.await;
            this.update(cx, |this, cx| {
                match content {
                    Ok(content) => this.conflicts.update(cx, |it, cx| it.show(content, cx)),
                    // Someone else solved it.
                    Err(GitError::NoConflict(_)) => {
                        this.refresh(Changed::everything(), cx).detach();
                    }
                    Err(error) => report(&error, cx),
                }
                this.read_notes(cx);
            })
            .ok();
        });
    }

    /// How many conflicts the other files have.
    fn read_notes(&mut self, cx: &mut Context<Self>) {
        let unknown = self.conflicts.read(cx).unknown();
        if unknown.is_empty() {
            return;
        }
        let engine = self.engine.clone();
        let files: Vec<_> = unknown
            .into_iter()
            .map(|path| {
                let newest = self.drafts.of(&path);
                (path, newest)
            })
            .collect();
        let notes = cx.background_spawn(async move {
            let note = |(path, newest): (PathBuf, _)| {
                let file = engine.repository().conflict(&path).ok()?;
                let draft = draft_of(&engine, &file, newest);
                Some((path, Note::new(&file, draft.as_deref())))
            };
            files.into_iter().filter_map(note).collect()
        });
        self.reading_notes = cx.spawn(async move |this, cx| {
            let notes = notes.await;
            this.update(cx, |this, cx| {
                this.conflicts.update(cx, |it, cx| it.add_notes(notes, cx));
            })
            .ok();
        });
    }

    /// The file on screen may be solved now, or be another one.
    pub(super) fn refresh_conflicts(&mut self, cx: &mut Context<Self>) {
        if !self.view.read(cx).shows_conflicts() {
            return;
        }
        if self.view.read(cx).status().conflicts.is_empty() {
            return self.conflicts.update(cx, |it, cx| it.close(cx));
        }
        if let Some(next) = self.conflicts.read(cx).next_to_open() {
            return self.open_conflict(next, cx);
        }
        let Some(shown) = self.conflicts.read(cx).open_file().cloned() else { return };
        let repository = self.repository.clone();
        let path = shown.path.clone();
        let now = cx.background_spawn(async move { repository.conflict(&path) });
        cx.spawn(async move |this, cx| {
            let Ok(now) = now.await else { return };
            this.update(cx, |this, cx| {
                let view = this.conflicts.read(cx);
                let is_same = view.open_file().is_some_and(|open| **open == *shown);
                if !is_same || now == *shown {
                    return;
                }
                match view.has_progress() {
                    true => this.conflicts.update(cx, |it, cx| it.set_outdated(cx)),
                    false => this.open_conflict(now.path, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn solve(&mut self, file: Arc<ConflictFile>, text: String, cx: &mut Context<Self>) {
        let done = done(format!("{} foi resolvido.", name(&file.path)));
        self.operate_and(
            move |engine| engine.solve(&file, &text),
            move |this, entry, cx| {
                if entry.is_none() {
                    this.conflicts.update(cx, |it, cx| it.failed(cx));
                }
                done(this, entry, cx);
            },
            cx,
        );
    }

    pub(super) fn take_side(
        &mut self,
        files: Vec<PathBuf>,
        side: MergeSide,
        cx: &mut Context<Self>,
    ) {
        let text = match files.as_slice() {
            [file] => format!("{} foi resolvido.", name(file)),
            files => format!("{} arquivos foram resolvidos.", files.len()),
        };
        self.operate_and(move |engine| engine.take_side(&files, side), done(text), cx);
    }
}

pub(super) fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
