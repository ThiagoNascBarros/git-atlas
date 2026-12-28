//! What changes the repository: each thing runs in the background, through the engine.

use gitatlas_core::vcs::{
    engine::{Engine, Entry},
    git::{Change, Changed, DiffSource, GitError, LineAction, Lines, Person},
};
use gpui_kit::{AppContext as _, Context, Entity};

use super::{RepositorySession, SessionEvent, paths, report};
use crate::views::repository::commit_box::{CommitBox, CommitEvent};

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
    fn operate_and(
        &mut self,
        act: impl FnOnce(&Engine) -> Result<Entry, GitError> + Send + 'static,
        then: impl FnOnce(&mut Self, Option<Entry>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let engine = self.engine.clone();
        let done = cx.background_spawn(async move { act(&engine) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |this, cx| {
                if let Err(error) = &done {
                    report(error, cx);
                }
                then(this, done.ok(), cx);
                // The watcher would also tell, but later.
                this.refresh(Changed::everything(), cx).detach();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn stage(&mut self, files: &[Change], cx: &mut Context<Self>) {
        let paths = paths(files);
        self.operate(move |engine| engine.stage(&paths), cx);
    }

    pub(super) fn unstage(&mut self, files: &[Change], cx: &mut Context<Self>) {
        let paths = paths(files);
        self.operate(move |engine| engine.unstage(&paths), cx);
    }

    /// Without asking, as it can come back.
    pub(super) fn discard(&mut self, files: Vec<Change>, cx: &mut Context<Self>) {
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

    /// Takes back this operation, if it was the last one.
    pub fn undo_entry(&mut self, id: u64, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let next = cx.background_spawn(async move { engine.next_undo() });
        cx.spawn(async move |this, cx| {
            let next = next.await;
            this.update(cx, |this, cx| match next {
                Ok(Some(next)) if next.id == id => this.undo(cx),
                Ok(_) => cx.emit(SessionEvent::Problem(
                    "Já houve outra operação depois desta. Desfaça a mais nova antes.".into(),
                )),
                Err(error) => report(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let done = cx.background_spawn(async move { engine.undo() });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |this, cx| {
                if let Err(error) = done {
                    report(&error, cx);
                }
                this.refresh(Changed::everything(), cx).detach();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn on_commit_event(
        &mut self,
        commit_box: Entity<CommitBox>,
        event: &CommitEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            CommitEvent::Commit { message, amend } => {
                let (message, amend) = (message.clone(), *amend);
                self.operate_and(
                    move |engine| engine.commit(&message, amend),
                    move |_, done, cx| {
                        commit_box.update(cx, |it, cx| it.finished(done.is_some(), cx));
                    },
                    cx,
                );
            }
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
fn done(
    text: String,
) -> impl FnOnce(&mut RepositorySession, Option<Entry>, &mut Context<RepositorySession>) {
    move |_, entry, cx| {
        if let Some(entry) = entry {
            cx.emit(SessionEvent::Done { text: text.into(), entry: entry.id });
        }
    }
}
