//! The message of the next commit and the button that makes it.

mod menus;
mod view;

use gitatlas_core::{
    config::Templates,
    vcs::git::{Message, OperationKind, Person, Status, split_type},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Window,
    component::input::{InputEvent, InputState, TextareaState},
};

/// Longer titles are cut in many places, such as the list of commits of GitHub.
const TITLE: usize = 72;
/// Enough for any explanation, and far from what servers refuse.
const BODY: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitEvent {
    Commit {
        message: String,
        /// In place of the last commit.
        amend: bool,
        /// Send the branch once the commit is made.
        send: bool,
    },
    /// The message of the last commit is needed, to be corrected.
    ReadLast,
    /// Show the templates of the repository.
    Templates,
}

struct Fields {
    title: Entity<InputState>,
    body: Entity<TextareaState>,
}

#[derive(Default)]
pub struct CommitBox {
    /// Made when they are first needed, because they need the window.
    fields: Option<Fields>,
    /// Goes in front of what is in the field of the title, such as `feat(graph)!: `.
    kind: String,
    /// To write in the fields as soon as there is a window.
    pending: Option<Message>,
    status: Status,
    amend: bool,
    /// What was put in the fields to be corrected.
    last: Option<Message>,
    /// Who can be a co-author, starting with who made the newest commits.
    people: Vec<Person>,
    coauthors: Vec<Person>,
    is_committing: bool,
    /// There is a server to send to.
    has_server: bool,
    /// The `commit.template`.
    git_template: Option<Message>,
    templates: Templates,
    /// The template that was put in the empty fields.
    applied: Option<Message>,
    /// The keyboard goes to the title as soon as there is a window.
    wants_focus: bool,
}

impl EventEmitter<CommitEvent> for CommitBox {}

impl CommitBox {
    pub fn set_status(&mut self, status: Status, cx: &mut Context<Self>) {
        let suggested = |status: &Status| status.operation.as_ref()?.message.clone();
        let (before, now) = (suggested(&self.status), suggested(&status));
        self.status = status;
        if self.is_halfway() && self.amend {
            self.set_amend(false, cx);
        }
        // Git already has the message of a merge, and of each step of a rebase.
        let is_old = before.as_ref().is_some_and(|it| {
            let suggested = trimmed(&Message::parse(it));
            suggested == self.message(cx)
        });
        if before != now && (is_old || self.is_untouched(cx)) {
            match now {
                Some(message) => self.fill(Message::parse(&message), cx),
                None if is_old => self.start_over(cx),
                None => {}
            }
        }
        cx.notify();
    }

    pub fn set_has_server(&mut self, has_server: bool, cx: &mut Context<Self>) {
        self.has_server = has_server;
        cx.notify();
    }

    pub fn set_people(&mut self, people: Vec<Person>, cx: &mut Context<Self>) {
        self.people = people;
        cx.notify();
    }

    /// Every message starts with it, as in the editor that Git opens.
    pub fn set_git_template(&mut self, template: Option<Message>, cx: &mut Context<Self>) {
        if template != self.git_template {
            let can_fill = !self.amend && self.is_untouched(cx);
            self.git_template = template;
            if can_fill {
                self.start_over(cx);
            }
            cx.notify();
        }
    }

    pub fn templates(&self) -> &Templates {
        &self.templates
    }

    pub fn set_templates(&mut self, templates: Templates, cx: &mut Context<Self>) {
        self.templates = templates;
        cx.notify();
    }

    /// Nobody wrote anything: at most, there is a template.
    fn is_untouched(&self, cx: &App) -> bool {
        let message = self.message(cx);
        message.is_empty() || self.applied.as_ref().is_some_and(|it| trimmed(it) == message)
    }

    /// Its commit is the end of a merge, or of a step of a rebase.
    fn is_halfway(&self) -> bool {
        self.status.operation.as_ref().is_some_and(|it| !it.is_paused)
    }

    /// Goes on with the operation, if its commit is made here.
    pub fn end_step(&mut self, cx: &mut Context<Self>) -> bool {
        let can_end = self.is_halfway() && self.can_commit(cx);
        if can_end {
            self.commit(false, cx);
        }
        can_end
    }

    /// The fields for a new message.
    fn start_over(&mut self, cx: &mut Context<Self>) {
        self.applied = self.git_template.clone();
        self.fill(self.git_template.clone().unwrap_or_default(), cx);
    }

    /// What is written, without the co-authors.
    pub fn message(&self, cx: &App) -> Message {
        if let Some(pending) = &self.pending {
            return trimmed(pending);
        }
        let Some(fields) = &self.fields else { return Message::default() };
        trimmed(&Message {
            title: format!("{}{}", self.kind, fields.title.read(cx).value()),
            body: fields.body.read(cx).value().to_string(),
        })
    }

    pub fn fill(&mut self, message: Message, cx: &mut Context<Self>) {
        self.pending = Some(message);
        cx.notify();
    }

    /// The message of the last commit, that [`CommitEvent::ReadLast`] asked for.
    pub fn set_last(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.amend && self.is_untouched(cx) {
            let last = Message::parse(text);
            self.last = Some(last.clone());
            self.fill(last, cx);
        }
    }

    /// Someone asked for the commit, here or in the question about the last one that failed.
    pub fn started(&mut self, cx: &mut Context<Self>) {
        self.is_committing = true;
        cx.notify();
    }

    /// The commit was made, or it was not and the message is still needed.
    pub fn finished(&mut self, is_done: bool, cx: &mut Context<Self>) {
        self.is_committing = false;
        if is_done {
            self.amend = false;
            self.last = None;
            self.coauthors.clear();
            // The next step may suggest the same.
            self.status.operation = None;
            self.start_over(cx);
        }
        cx.notify();
    }

    fn set_amend(&mut self, amend: bool, cx: &mut Context<Self>) {
        self.amend = amend;
        let message = self.message(cx);
        if amend && self.is_untouched(cx) {
            cx.emit(CommitEvent::ReadLast);
        } else if !amend && self.last.take().is_some_and(|last| last == message) {
            // It was only there to be corrected.
            self.start_over(cx);
        }
        cx.notify();
    }

    /// Git refuses a message that is only its template.
    fn is_only_template(&self, cx: &App) -> bool {
        self.git_template.as_ref().is_some_and(|it| trimmed(it) == self.message(cx))
    }

    fn can_commit(&self, cx: &App) -> bool {
        let status = &self.status;
        let message = self.message(cx);
        self.has_what()
            && status.conflicts.is_empty()
            && !self.is_committing
            && !split_type(&message.title).1.is_empty()
            && self.excess(&message) == (0, 0)
            && !self.is_only_template(cx)
    }

    /// There is something for a commit to be made of.
    fn has_what(&self) -> bool {
        self.amend || self.is_halfway() || !self.status.staged.is_empty()
    }

    /// The commit to correct is on the server, which would refuse another one in its place.
    fn corrects_sent(&self) -> bool {
        self.amend && self.status.upstream.is_some() && self.status.ahead == 0
    }

    /// The commit can go to the server right after it is made.
    fn can_send(&self) -> bool {
        self.has_server
            && self.status.branch.is_some()
            && !self.is_halfway()
            && !self.corrects_sent()
    }

    /// How many letters the title and the description have over their limits.
    fn excess(&self, message: &Message) -> (usize, usize) {
        let suggested = self.status.operation.as_ref().and_then(|it| it.message.as_deref());
        let given = suggested.map(Message::parse).into_iter().chain(self.last.clone());
        let over = |text: &str, limit: usize, was: fn(&Message) -> &String| {
            // What Git wrote, or a commit already has, does not stop anyone.
            let is_given = given.clone().any(|it| was(&it) == text);
            if is_given { 0 } else { text.chars().count().saturating_sub(limit) }
        };
        (over(&message.title, TITLE, |it| &it.title), over(&message.body, BODY, |it| &it.body))
    }

    /// Ends the title where it still fits, and the description goes on from there.
    fn move_excess(&mut self, cx: &mut Context<Self>) {
        let Message { title, body } = self.message(cx);
        let (title, rest) = split_long(&title);
        let body = if body.is_empty() { rest } else { format!("{rest}\n\n{body}") };
        self.wants_focus = true;
        self.fill(Message { title, body }, cx);
    }

    fn commit(&mut self, send: bool, cx: &mut Context<Self>) {
        if self.can_commit(cx) && (!send || self.can_send()) {
            let message = self.message(cx).with_coauthors(&self.coauthors);
            cx.emit(CommitEvent::Commit { message, amend: self.amend, send });
        }
    }

    /// Makes the fields and writes what was waiting for them.
    fn fields(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &Fields {
        let pending = self.pending.take();
        let fields = self.fields.get_or_insert_with(|| {
            let title =
                cx.new(|cx| InputState::new(window, cx).placeholder("O que mudou, em uma frase"));
            let body = cx.new(|cx| {
                TextareaState::new(window, cx).auto_grow(3, 8).placeholder("Por que mudou")
            });
            cx.subscribe_in(&title, window, {
                let body = body.clone();
                move |_, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { secondary: false, .. } => {
                        body.update(cx, |body, cx| body.focus(window, cx));
                    }
                    // The count beside it.
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }
            })
            .detach();
            cx.subscribe(&body, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            Fields { title, body }
        });
        if let Some(Message { title, body }) = pending {
            let (kind, title) = split_type(&title);
            self.kind = kind;
            let title = title.to_owned();
            fields.title.update(cx, |it, cx| it.set_value(title, window, cx));
            fields.body.update(cx, |it, cx| it.set_value(body, window, cx));
        }
        if std::mem::take(&mut self.wants_focus) {
            fields.title.update(cx, |it, cx| it.focus(window, cx));
        }
        fields
    }

    /// What the button does, with everything that goes in.
    fn label(&self) -> String {
        let staged = match self.status.staged.len() {
            0 => None,
            1 => Some("1 arquivo".to_owned()),
            count => Some(format!("{count} arquivos")),
        };
        if self.is_committing {
            return "Confirmando...".into();
        }
        if let Some(operation) = self.status.operation.as_ref().filter(|it| !it.is_paused) {
            let name = operation.kind.name();
            return match operation.kind {
                OperationKind::Merge => format!("Concluir {name}"),
                _ => format!("Continuar {name}"),
            };
        }
        match (self.amend, staged) {
            (true, Some(staged)) => format!("Corrigir com {staged}"),
            (true, None) => "Corrigir só a mensagem".into(),
            (false, Some(staged)) => format!("Confirmar {staged}"),
            (false, None) => "Confirmar".into(),
        }
    }

    /// What is missing, when the fields do not tell it.
    fn missing(&self, cx: &App) -> Option<&'static str> {
        if !self.status.conflicts.is_empty() {
            Some("Resolva os conflitos antes de confirmar.")
        } else if self.has_what() && self.is_only_template(cx) {
            Some("Complete o modelo da mensagem.")
        } else if !self.has_what() && !self.is_untouched(cx) {
            Some("Nenhum arquivo preparado. Prepare o que vai no commit.")
        } else {
            None
        }
    }
}

/// Where a title that is too long ends, between two words, and what is left of it.
fn split_long(title: &str) -> (String, String) {
    let limit = title.char_indices().nth(TITLE).map_or(title.len(), |(at, _)| at);
    let (fits, over) = title.split_at(limit);
    let space = if over.starts_with(' ') { Some(limit) } else { fits.rfind(' ') };
    let start = split_type(title).0.len();
    let at = space.filter(|at| *at > start).unwrap_or(limit);
    let (title, rest) = title.split_at(at);
    (title.trim_end().to_owned(), rest.trim_start().to_owned())
}

fn trimmed(message: &Message) -> Message {
    let text = |text: &str| text.trim().to_owned();
    Message { title: text(&message.title), body: text(&message.body) }
}

#[cfg(test)]
mod tests {
    use super::{TITLE, split_long};

    #[test]
    fn a_long_title_ends_between_two_words() {
        let title = format!("feat: {} fim", "abc ".repeat(20).trim_end());
        let (start, rest) = split_long(&title);
        assert!(start.chars().count() <= TITLE && start.ends_with("abc"));
        assert_eq!(format!("{start} {rest}"), title);
        // A word that alone does not fit is cut, and letters with accents stay whole.
        let (start, rest) = split_long(&format!("fix: {}", "ã".repeat(80)));
        assert_eq!((start.chars().count(), rest.chars().count()), (TITLE, 85 - TITLE));
        let fits = format!("{} b", "a".repeat(TITLE));
        assert_eq!(split_long(&fits), ("a".repeat(TITLE), "b".into()));
    }
}
