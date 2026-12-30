//! What changes the repository: each thing runs in the background, through the engine.

use std::{path::PathBuf, thread};

use gitatlas_core::{
    tools::Errand,
    vcs::{
        engine::{Direction, Engine, Entry},
        git::{Change, Changed, DiffSource, GitError, LineAction, Lines, Person},
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, Task};

use super::{RepositorySession, SessionEvent, paths, report};
use crate::views::repository::{
    StashAction,
    commit_box::{CommitBox, CommitEvent},
    files::{FilesEvent, FilesView},
};

impl RepositorySession {
    /// Changes the repository and shows how it was left.
    fn operate(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<Entry, GitError> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.operate_and(act, |_, _, _| {}, cx);
    }

    /// The same, and then tells what was done, if it worked.
    pub(super) fn operate_and(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<Entry, GitError> + Send + 'static,
        then: impl FnOnce(&mut Self, Option<Entry>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.perform(
            act,
            |this, done, cx| {
                if let Err(error) = &done {
                    report(error, cx);
                }
                then(this, done.ok(), cx);
            },
            cx,
        );
    }

    /// The same, for who also wants to know what went wrong.
    pub(super) fn perform<T: Send + 'static>(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<T, GitError> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<T, GitError>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let engine = self.engine.clone();
        Self::finish(cx.background_spawn(async move { act(&engine) }), then, cx);
    }

    /// The same, on a thread of its own: it may wait for minutes, for a server or for the user.
    pub(super) fn perform_online<T: Send + 'static>(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<T, GitError> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<T, GitError>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let wait = self.stop_auto_fetch();
        let (engine, (sender, receiver)) = (self.engine.clone(), async_channel::bounded(1));
        let started = thread::Builder::new().name("network".into()).spawn(move || {
            wait();
            sender.try_send(act(&engine)).ok();
        });
        let done = async move {
            started?;
            receiver.recv().await.unwrap_or(Err(GitError::Cancelled))
        };
        let then = |this: &mut Self, done: Result<T, GitError>, cx: &mut Context<Self>| {
            if done.is_ok() {
                this.trust_server_again(cx);
            }
            then(this, done, cx);
        };
        Self::finish(done, then, cx);
    }

    fn finish<T: 'static>(
        done: impl Future<Output = Result<T, GitError>> + 'static,
        then: impl FnOnce(&mut Self, Result<T, GitError>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |this, cx| {
                then(this, done, cx);
                // The watcher would also tell, but later.
                this.refresh(Changed::everything(), cx).detach();
            })
            .ok();
        })
        .detach();
    }

    pub fn stage_all(&mut self, cx: &mut Context<Self>) {
        let files = self.view.read(cx).status().changes.clone();
        if !files.is_empty() {
            self.stage(&files, cx);
        }
    }

    pub fn discard_all(&mut self, cx: &mut Context<Self>) {
        let files = self.view.read(cx).status().changes.clone();
        if !files.is_empty() {
            self.discard(files, cx);
        }
    }

    pub(super) fn on_files_event(
        &mut self,
        list: Entity<FilesView>,
        event: &FilesEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            FilesEvent::Open(kind, change) => self.open_file(&list, *kind, change, cx),
            FilesEvent::Stage(files) => self.stage(files, cx),
            FilesEvent::Unstage(files) => self.unstage(files, cx),
            FilesEvent::Discard(files) => self.discard(files.clone(), cx),
            FilesEvent::Ignore(what) => {
                let what = what.clone();
                let text = "O .gitignore foi atualizado.".to_owned();
                self.operate_and(move |engine| engine.ignore(&what), done(text), cx);
            }
            FilesEvent::Untrack(files) => {
                let files: Vec<_> = files.iter().map(|it| it.path.clone()).collect();
                let text = "O Git deixou de rastrear, e o que está na pasta ficou.".to_owned();
                self.operate_and(move |engine| engine.untrack(&files), done(text), cx);
            }
            FilesEvent::Resolve(path) => self.open_conflict(path.clone(), cx),
            FilesEvent::TakeSide(files, side) => {
                self.take_side(files.iter().map(|it| it.path.clone()).collect(), *side, cx);
            }
            FilesEvent::Merge(path) => {
                let tool = self.tools.merge.clone();
                self.open_in(tool, Some(Errand::Merge(path.clone())), cx);
            }
            FilesEvent::Compare(kind, change) => {
                let source = self.source_of(*kind, change.clone(), cx);
                self.open_in(self.tools.compare.clone(), source.map(Errand::Compare), cx);
            }
            FilesEvent::Edit(path) => {
                let tool = self.tools.editor.clone();
                self.open_in(tool, Some(Errand::Edit(path.clone())), cx);
            }
            // For who has the window.
            FilesEvent::EditIgnore => {}
        }
    }

    pub fn ignore_file(&self, cx: &App) -> Task<Result<String, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.ignore_file() })
    }

    /// Whether it was saved. `shown` is what it had when the user started.
    pub fn save_ignore_file(
        &mut self,
        shown: String,
        text: String,
        then: impl FnOnce(bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.operate_and(
            move |engine| engine.save_ignore_file(&shown, &text),
            move |this, entry, cx| {
                then(entry.is_some(), cx);
                done("O .gitignore foi salvo.".to_owned())(this, entry, cx);
            },
            cx,
        );
    }

    fn stage(&mut self, files: &[Change], cx: &mut Context<Self>) {
        let paths = paths(files);
        self.operate(move |engine| engine.stage(&paths), cx);
    }

    fn unstage(&mut self, files: &[Change], cx: &mut Context<Self>) {
        let paths = paths(files);
        self.operate(move |engine| engine.unstage(&paths), cx);
    }

    /// Without asking, as it can come back.
    fn discard(&mut self, files: Vec<Change>, cx: &mut Context<Self>) {
        let text = match files.as_slice() {
            [file] => format!("{} foi descartado.", file_name(file)),
            files => format!("{} arquivos foram descartados.", files.len()),
        };
        self.operate_and(move |engine| engine.discard(&files), done(text), cx);
    }

    pub(super) fn apply_lines(
        &mut self,
        source: DiffSource,
        action: LineAction,
        shown: String,
        lines: Lines,
        cx: &mut Context<Self>,
    ) {
        let text = format!("Parte de {} foi descartada.", file_name(source.change()));
        let act = move |engine: &Engine| engine.apply_lines(&source, action, &shown, &lines);
        match action {
            LineAction::Discard => self.operate_and(act, done(text), cx),
            _ => self.operate(act, cx),
        }
    }

    /// The local files that are selected, with both names of the ones that were renamed.
    pub fn selected_files(&self, cx: &App) -> Vec<PathBuf> {
        let files = self.view.read(cx).files().read(cx).selected_files();
        files.map(|(_, files)| paths(&files)).unwrap_or_default()
    }

    /// `chosen` is only for those files.
    pub fn stash(
        &mut self,
        message: String,
        new_files: bool,
        chosen: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        let text = "As alterações foram guardadas.".to_owned();
        let act = move |engine: &Engine| engine.stash(&message, new_files, chosen.as_deref());
        self.operate_and(act, done(text), cx);
    }

    pub fn on_stash(&mut self, action: StashAction, hash: String, cx: &mut Context<Self>) {
        let remove = match action {
            StashAction::Drop => {
                let text = "O stash foi descartado.".to_owned();
                let act = move |engine: &Engine| engine.drop_stash(&hash);
                return self.operate_and(act, done(text), cx);
            }
            StashAction::Apply => false,
            StashAction::Pop => true,
        };
        let repository = self.repository.clone();
        self.operate_and(
            move |engine| engine.apply_stash(&hash, remove),
            move |_, done, cx| {
                if done.is_none() {
                    return;
                }
                let status = cx.background_spawn(async move { repository.status() });
                cx.spawn(async move |this, cx| {
                    if status.await.is_ok_and(|status| !status.conflicts.is_empty()) {
                        let text =
                            "Há conflitos com o que está nos arquivos. O stash continua na lista.";
                        this.update(cx, |_, cx| cx.emit(SessionEvent::Problem(text.into()))).ok();
                    }
                })
                .detach();
            },
            cx,
        );
    }

    /// Takes back this operation, if it was the last one.
    pub fn undo_entry(&mut self, id: u64, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let next = cx.background_spawn(async move { engine.next_undo() });
        cx.spawn(async move |this, cx| {
            let next = next.await;
            this.update(cx, |this, cx| match next {
                Ok(Some(next)) if next.id == id => this.go(Direction::Back, cx),
                Ok(_) => cx.emit(SessionEvent::Problem(
                    "Já houve outra operação depois desta. Desfaça a mais nova antes.".into(),
                )),
                Err(error) => report(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Undoes or redoes.
    pub fn go(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let done = cx.background_spawn(async move {
            match direction {
                Direction::Back => engine.undo(),
                Direction::Forward => engine.redo(),
            }
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |this, cx| {
                match done {
                    Err(error) => report(&error, cx),
                    Ok(entry) => {
                        let notice = entry.and_then(|entry| entry.notice);
                        notice.into_iter().for_each(|it| {
                            cx.emit(SessionEvent::Attention(it.into()));
                        });
                    }
                }
                this.refresh(Changed::everything(), cx).detach();
            })
            .ok();
        })
        .detach();
    }

    /// Everything that was done, starting with the oldest.
    pub fn journal(&self, cx: &App) -> Task<Result<Vec<Entry>, GitError>> {
        let engine = self.engine.clone();
        cx.background_spawn(async move { engine.entries() })
    }

    /// Reads what can be undone and redone now.
    pub(super) fn read_ways_back(&self, cx: &mut Context<Self>) -> Task<()> {
        let (engine, view) = (self.engine.clone(), self.view.clone());
        let ways = cx.background_spawn(async move {
            // Without a journal there is no way back. What is wrong with it shows when writing.
            let label = |next: Result<Option<Entry>, _>| Some(next.ok()??.label);
            (label(engine.next_undo()), label(engine.next_redo()))
        });
        cx.spawn(async move |_, cx| {
            let (undo, redo) = ways.await;
            view.update(cx, |view, cx| view.set_ways_back(undo, redo, cx));
        })
    }

    pub(super) fn on_commit_event(
        &mut self,
        commit_box: Entity<CommitBox>,
        event: &CommitEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            CommitEvent::Commit { message, amend, send } => {
                let (message, amend) = (message.clone(), *amend);
                let status = self.view.read(cx).status();
                let operation = &status.operation;
                if !amend && operation.as_ref().is_some_and(|it| !it.is_paused) {
                    return self.end_step(message, cx);
                }
                let send_to = status.branch.clone().filter(|_| *send);
                self.perform(
                    move |engine| engine.commit(&message, amend),
                    move |this, done, cx| {
                        cx.emit(match &done {
                            Ok(_) => SessionEvent::CommitSolved,
                            Err(error) => SessionEvent::CommitFailed(error.to_string().into()),
                        });
                        commit_box.update(cx, |it, cx| it.finished(done.is_ok(), cx));
                        if let Some(branch) = send_to.filter(|_| done.is_ok()) {
                            this.push_when_free(branch, cx);
                        }
                    },
                    cx,
                );
            }
            // For who has the window.
            CommitEvent::Templates => {}
            CommitEvent::ReadLast => {
                let repository = self.repository.clone();
                let last = cx.background_spawn(async move { repository.last_message() });
                cx.spawn(async move |_, cx| {
                    if let Ok(last) = last.await {
                        commit_box.update(cx, |it, cx| it.set_last(&last, cx));
                    }
                })
                .detach();
            }
        }
    }

    /// The configuration may have changed since the last time.
    pub(super) fn read_git_template(&self, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let commit_box = self.view.read(cx).commit_box().clone();
        let template = cx.background_spawn(async move { repository.commit_template() });
        cx.spawn(async move |_, cx| {
            let template = template.await;
            commit_box.update(cx, |it, cx| it.set_git_template(template, cx));
        })
        .detach();
    }

    /// Who made the last commits may help with the next one, except who is making it.
    pub(super) fn show_people(&mut self, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let people = self.history.read(cx).people();
        let commit_box = self.view.read(cx).commit_box().clone();
        let me = cx.background_spawn(async move { repository.identity() });
        cx.spawn(async move |_, cx| {
            let me = me.await;
            let is_other = |person: &Person| me.as_ref().is_none_or(|me| me.email != person.email);
            let people = people.into_iter().filter(is_other).collect();
            commit_box.update(cx, |it, cx| it.set_people(people, cx));
        })
        .detach();
    }
}

fn file_name(change: &Change) -> String {
    let name = change.path.file_name().unwrap_or(change.path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Says that it was done, with a way back.
pub(super) fn done(
    text: String,
) -> impl FnOnce(&mut RepositorySession, Option<Entry>, &mut Context<RepositorySession>) {
    move |_, entry, cx| {
        if let Some(entry) = entry {
            cx.emit(SessionEvent::Done { text: text.into(), entry: entry.id });
        }
    }
}
