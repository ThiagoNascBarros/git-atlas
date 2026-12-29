//! Takes what Git and SSH ask to the window, and the answer back to them.
//!
//! What is typed only goes to who asked. While the operation runs, the user and the password of a
//! server are remembered, because Git asks for one at a time and may connect more than once.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use async_channel::{Receiver, Sender};
use gitatlas_core::accounts::{Vault, is_published};
use gitatlas_core::vcs::git::{Askpass, Cancel, Question, Reply, Request};
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::{WindowExt as _, dialog::DialogId},
};

use super::Workspace;
use crate::{
    theme::ui_px,
    views::question::{Answer, QuestionEvent, QuestionView},
};

/// How long a touch on a key takes to be noticed.
const TOUCH: Duration = Duration::from_millis(300);

/// Gives an operation a way to ask the user.
#[derive(Clone)]
pub struct Asker {
    program: Option<PathBuf>,
    vault: Vault,
    sender: Sender<Heard>,
    last: Arc<AtomicU64>,
}

pub(super) enum Heard {
    Asked(Arc<Operation>, Request),
    Over(u64),
}

/// Who asks.
pub(super) struct Operation {
    id: u64,
    /// As in "Para buscar em loja.".
    purpose: SharedString,
    /// Whose configuration says where passwords are kept.
    folder: PathBuf,
    cancel: Cancel,
}

/// Tells that nothing more will be asked.
struct Line {
    operation: Arc<Operation>,
    sender: Sender<Heard>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.sender.try_send(Heard::Over(self.operation.id)).ok();
    }
}

impl Asker {
    pub(super) fn new(program: Option<PathBuf>, vault: Vault) -> (Self, Receiver<Heard>) {
        let (sender, receiver) = async_channel::unbounded();
        (Self { program, vault, sender, last: Arc::default() }, receiver)
    }

    pub(super) fn can_ask(&self) -> bool {
        self.program.is_some()
    }

    /// The executable that takes the questions to the window.
    pub(super) fn program(&self) -> Option<PathBuf> {
        self.program.clone()
    }

    /// For what nobody asked for: only the passwords of keys that are in the vault are answered.
    pub fn quiet_askpass(&self) -> Option<Askpass> {
        let vault = self.vault.clone();
        let answer = move |Request { question, reply }| {
            if let Question::Passphrase { key } = &question
                && let Some(password) = vault.find(Path::new(key))
            {
                reply.send(&password);
            }
        };
        Askpass::start(self.program.clone()?, answer).map(Askpass::quiet).ok()
    }

    /// `None` when there is no way to ask. Refusing to answer cancels the operation.
    pub fn askpass(
        &self,
        purpose: impl Into<SharedString>,
        folder: PathBuf,
        cancel: Cancel,
    ) -> Option<Askpass> {
        let id = self.last.fetch_add(1, Ordering::Relaxed);
        let operation = Arc::new(Operation { id, purpose: purpose.into(), folder, cancel });
        let line = Line { operation, sender: self.sender.clone() };
        let ask = move |request| {
            line.sender.try_send(Heard::Asked(line.operation.clone(), request)).ok();
        };
        Askpass::start(self.program.clone()?, ask).ok()
    }
}

/// What is known of an operation that asked something.
pub(super) struct Asking {
    operation: Arc<Operation>,
    waiting: VecDeque<Request>,
    shown: Option<Shown>,
    /// The last one that was answered: when it comes again, the answer was not right.
    answered: Option<Question>,
    typed: Option<Typed>,
}

struct Shown {
    question: Question,
    reply: Reply,
    /// `None` until it opens.
    dialog: Option<DialogId>,
}

struct Typed {
    url: String,
    answer: Answer,
}

impl Typed {
    /// `None` when it is about something else.
    fn answer(&self, question: &Question) -> Option<&str> {
        match question {
            Question::Username { url } if *url == self.url => Some(&self.answer.username),
            Question::Password { url, username }
                if *url == self.url
                    && username.as_ref().is_none_or(|it| *it == self.answer.username) =>
            {
                Some(&self.answer.secret)
            }
            _ => None,
        }
    }
}

pub(super) type Askings = HashMap<u64, Asking>;

impl Workspace {
    pub(super) fn listen_to_questions(
        heard: Receiver<Heard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(heard) = heard.recv().await {
                let handled = this.update_in(cx, |this, window, cx| match heard {
                    Heard::Asked(operation, request) => {
                        let id = operation.id;
                        let asking = this.askings.entry(id).or_insert_with(|| Asking {
                            operation,
                            waiting: VecDeque::new(),
                            shown: None,
                            answered: None,
                            typed: None,
                        });
                        asking.waiting.push_back(request);
                        this.ask_next(id, window, cx);
                    }
                    Heard::Over(id) => this.stop_asking(id, window, cx),
                });
                if handled.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Answers what it already knows, and shows the first that it does not.
    fn ask_next(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.askings.get_mut(&id) else { return };
        if asking.shown.is_some() {
            return;
        }
        let (question, reply) = loop {
            let Some(Request { question, reply }) = asking.waiting.pop_front() else { return };
            if let Question::Trust { host, fingerprint, .. } = &question
                && is_published(host, fingerprint)
            {
                reply.send("yes");
                continue;
            }
            match asking.typed.as_ref().and_then(|typed| typed.answer(&question)) {
                Some(answer) => reply.send(answer),
                None => break (question, reply),
            }
        };
        let is_again = asking.answered.as_ref() == Some(&question);
        let url = match &question {
            Question::Username { url } | Question::Password { url, .. } => url.clone(),
            _ => String::new(),
        };
        let (git, operation) = (self.git.clone(), asking.operation.clone());
        asking.shown = Some(Shown { question: question.clone(), reply, dialog: None });
        let known = cx.background_spawn({
            let (operation, vault) = (operation.clone(), self.asker.vault.clone());
            let key = match &question {
                // The one in the vault may be the one that was not right.
                Question::Passphrase { key } if !is_again => Some(PathBuf::from(key)),
                _ => None,
            };
            async move {
                let password = key.and_then(|key| vault.find(&key));
                let keeper = git.keeper(&operation.folder, &url);
                (password, keeper.filter(|_| url.starts_with("http")))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let (password, keeper) = known.await;
            this.update_in(cx, |this, window, cx| {
                if let Some(password) = password {
                    let shown = this.close_shown(id, window, cx);
                    if let (Some(shown), Some(asking)) = (shown, this.askings.get_mut(&id)) {
                        shown.reply.send(&password);
                        asking.answered = Some(question);
                    }
                    return this.ask_next(id, window, cx);
                }
                let asking = this.askings.get_mut(&id);
                // It may be over by now.
                let Some(shown) = asking.and_then(|it| it.shown.as_mut()) else { return };
                let is_touch = question == Question::Touch;
                let purpose = operation.purpose.clone();
                let view =
                    cx.new(|cx| QuestionView::new(question, purpose, keeper, is_again, window, cx));
                shown.dialog = Some(Self::open_question_view(id, &view, window, cx));
                if is_touch {
                    Self::wait_for_touch(id, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_question_view(
        id: u64,
        view: &Entity<QuestionView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DialogId {
        cx.subscribe_in(view, window, move |this, _, event, window, cx| {
            this.on_answer(id, event.clone(), window, cx);
        })
        .detach();
        let is_first = std::cell::Cell::new(true);
        let view = view.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                view.update(cx, |view, cx| view.focus(window, cx));
            }
            let refuses = view.clone();
            dialog
                .w(ui_px(480., cx))
                .title(view.read(cx).title())
                .child(view.clone())
                // A click outside must not throw away what was typed.
                .overlay_closable(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    refuses.update(cx, |_, cx| cx.emit(QuestionEvent::Cancel));
                    false
                })
        })
    }

    /// Nobody answers it in the window: it is over once who asked leaves.
    fn wait_for_touch(id: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TOUCH).await;
                let is_waiting = this.update_in(cx, |this, window, cx| {
                    let asking = this.askings.get_mut(&id);
                    let Some(shown) = asking.and_then(|it| it.shown.as_mut()) else { return false };
                    if shown.question != Question::Touch {
                        return false;
                    }
                    let is_gone = shown.reply.is_gone();
                    if is_gone {
                        this.close_shown(id, window, cx);
                        this.ask_next(id, window, cx);
                    }
                    !is_gone
                });
                if !is_waiting.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn on_answer(
        &mut self,
        id: u64,
        event: QuestionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Shown { question, reply, .. }) = self.close_shown(id, window, cx) else { return };
        let Some(asking) = self.askings.get_mut(&id) else { return };
        match event {
            // First, for what comes from it not to look like something that went wrong.
            QuestionEvent::Cancel => {
                asking.operation.cancel.cancel();
                asking.waiting.clear();
            }
            QuestionEvent::UseSsh(place) => {
                asking.operation.cancel.cancel();
                asking.waiting.clear();
                self.enter_account(place, true, window, cx);
                return;
            }
            QuestionEvent::Trust => reply.send("yes"),
            QuestionEvent::Answer(answer) => {
                reply.send(match &question {
                    Question::Username { .. } => &answer.username,
                    _ => &answer.secret,
                });
                if let Question::Username { url } | Question::Password { url, .. } = &question
                    && url.starts_with("http")
                {
                    asking.typed = Some(Typed { url: url.clone(), answer });
                }
                asking.answered = Some(question);
            }
        }
        self.ask_next(id, window, cx);
    }

    fn close_shown(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Shown> {
        let shown = self.askings.get_mut(&id)?.shown.take()?;
        if let Some(dialog) = shown.dialog {
            window.close_dialog_by_id(dialog, cx);
        }
        Some(shown)
    }

    fn stop_asking(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_shown(id, window, cx);
        let Some(Asking { operation, typed, .. }) = self.askings.remove(&id) else { return };
        let Some(Typed { url, answer }) = typed.filter(|typed| !typed.answer.keep) else { return };
        let git = self.git.clone();
        // Git hands every password that worked to who keeps them, without asking.
        cx.background_spawn(async move {
            if git.keeper(&operation.folder, &url).is_some() {
                // Not taking it out means that it was not there.
                git.forget_credential(&operation.folder, &url, &answer.username, &answer.secret)
                    .ok();
            }
        })
        .detach();
    }
}
