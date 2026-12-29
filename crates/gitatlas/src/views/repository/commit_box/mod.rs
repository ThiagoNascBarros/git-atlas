//! The message of the next commit and the button that makes it.

mod menus;

use gitatlas_core::{
    config::Templates,
    vcs::git::{Message, OperationKind, Person, Status},
};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        Disableable as _, Icon,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use self::menus::tool;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::{avatar::avatar, widgets::icon_button},
};

/// Longer titles are cut in many places, such as the list of commits of GitHub.
const TITLE: usize = 72;
/// More than this do not fit in the menu.
const MOST_PEOPLE: usize = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitEvent {
    Commit {
        message: String,
        /// In place of the last commit.
        amend: bool,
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
    fn is_untouched(&self, cx: &gpui_kit::App) -> bool {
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
            self.commit(cx);
        }
        can_end
    }

    /// The fields for a new message.
    fn start_over(&mut self, cx: &mut Context<Self>) {
        self.applied = self.git_template.clone();
        self.fill(self.git_template.clone().unwrap_or_default(), cx);
    }

    /// What is written, without the co-authors.
    pub fn message(&self, cx: &gpui_kit::App) -> Message {
        if let Some(pending) = &self.pending {
            return trimmed(pending);
        }
        let Some(fields) = &self.fields else { return Message::default() };
        trimmed(&Message {
            title: fields.title.read(cx).value().to_string(),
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
    fn is_only_template(&self, cx: &gpui_kit::App) -> bool {
        self.git_template.as_ref().is_some_and(|it| trimmed(it) == self.message(cx))
    }

    fn can_commit(&self, cx: &gpui_kit::App) -> bool {
        let status = &self.status;
        let has_what = self.amend || self.is_halfway() || !status.staged.is_empty();
        has_what
            && status.conflicts.is_empty()
            && !self.is_committing
            && !self.message(cx).title.is_empty()
            && !self.is_only_template(cx)
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        if self.can_commit(cx) {
            self.is_committing = true;
            let message = self.message(cx).with_coauthors(&self.coauthors);
            cx.emit(CommitEvent::Commit { message, amend: self.amend });
            cx.notify();
        }
    }

    /// Makes the fields and writes what was waiting for them.
    fn fields(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &Fields {
        let pending = self.pending.take();
        let fields = self.fields.get_or_insert_with(|| {
            let title = cx.new(|cx| InputState::new(window, cx).placeholder("Título do commit"));
            let body = cx
                .new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).placeholder("Descrição"));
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
            Fields { title, body }
        });
        if let Some(Message { title, body }) = pending {
            fields.title.update(cx, |it, cx| it.set_value(title, window, cx));
            fields.body.update(cx, |it, cx| it.set_value(body, window, cx));
        }
        if std::mem::take(&mut self.wants_focus) {
            fields.title.update(cx, |it, cx| it.focus(window, cx));
        }
        fields
    }

    fn label(&self, cx: &gpui_kit::App) -> String {
        let staged = match self.status.staged.len() {
            1 => "1 arquivo".to_owned(),
            count => format!("{count} arquivos"),
        };
        let has_staged = !self.status.staged.is_empty();
        if self.is_committing {
            return "Confirmando...".into();
        }
        if !self.status.conflicts.is_empty() {
            return "Resolva os conflitos antes".into();
        }
        if let Some(operation) = self.status.operation.as_ref().filter(|it| !it.is_paused) {
            let name = operation.kind.name();
            return match operation.kind {
                OperationKind::Merge => format!("Concluir {name}"),
                _ => format!("Continuar {name}"),
            };
        }
        if (self.amend || has_staged) && self.is_only_template(cx) {
            return "Complete o modelo da mensagem".into();
        }
        match (self.amend, has_staged) {
            (true, true) => format!("Corrigir com {staged}"),
            (true, false) => "Corrigir só a mensagem".into(),
            (false, true) => format!("Confirmar {staged}"),
            (false, false) => "Nenhum arquivo preparado".into(),
        }
    }

    fn render_people(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_new = |person: &&Person| !self.coauthors.contains(person);
        let people: Vec<_> = self.people.iter().filter(is_new).take(MOST_PEOPLE).cloned().collect();
        let this = cx.weak_entity();
        tool("add-coauthor", AppIcon::Person, "Adicionar coautor")
            .disabled(people.is_empty())
            .dropdown_menu(move |menu, _, _| {
                people.iter().fold(menu, |menu, person| {
                    let (this, name, person) = (this.clone(), person.name.clone(), person.clone());
                    menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| {
                            this.coauthors.push(person.clone());
                            cx.notify();
                        })
                        .ok();
                    }))
                })
            })
    }

    fn render_coauthor(
        &self,
        index: usize,
        person: &Person,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        h_flex()
            .id(("coauthor", index))
            .aria_label(format!("Coautor {}", person.name))
            .h(ui(26.))
            .pl(ui(4.))
            .pr(ui(2.))
            .gap(ui(6.))
            .rounded(px(4.))
            .bg(colors.hover)
            .child(avatar(&person.name, &person.email, 18., cx))
            .child(div().max_w(ui(140.)).truncate().child(person.name.clone()))
            .child(
                icon_button(
                    ("remove-coauthor", index),
                    AppIcon::Dismiss,
                    format!("Tirar {}", person.name),
                )
                .icon_size(12.)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.coauthors.remove(index);
                    cx.notify();
                })),
            )
            .test_support()
    }

    fn render_count(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let is_long = count > TITLE;
        div()
            .id("title-count")
            .role(Role::Status)
            .aria_label(format!("{count} de {TITLE} letras no título"))
            .text_size(ui(12.))
            .text_color(if is_long { colors.warning } else { colors.secondary })
            .child(if is_long { format!("{count}/{TITLE}") } else { count.to_string() })
            .test_support()
    }
}

fn trimmed(message: &Message) -> Message {
    let text = |text: &str| text.trim().to_owned();
    Message { title: text(&message.title), body: text(&message.body) }
}

impl Render for CommitBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Fields { title, body } = self.fields(window, cx);
        let (title, body) = (title.clone(), body.clone());
        let count = title.read(cx).value().chars().count();
        let colors = colors(cx);
        // On the server, the old one stays, and the two histories go apart.
        let sent_to = self.status.upstream.as_ref();
        let sent_to = sent_to.filter(|_| self.amend && self.status.ahead == 0);
        let warning = sent_to.map(|upstream| {
            let text =
                format!("Este commit já está em {upstream}. Corrigir vai exigir um envio forçado.");
            h_flex()
                .id("amend-warning")
                .role(Role::Status)
                .aria_label(text.clone())
                .items_start()
                .gap(ui(6.))
                .text_size(ui(12.))
                .child(Icon::new(AppIcon::Warning).size(ui(16.)).text_color(colors.warning))
                .child(div().flex_1().min_w_0().child(text))
                .test_support()
        });
        let coauthors: Vec<_> = self
            .coauthors
            .iter()
            .enumerate()
            .map(|(index, person)| self.render_coauthor(index, person, cx))
            .collect();
        let label = self.label(cx);
        v_flex()
            .id("commit-box")
            .flex_none()
            .p(ui(12.))
            .gap(ui(8.))
            .border_t_1()
            .border_color(colors.border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.key == "enter" && key.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    this.commit(cx);
                }
            }))
            .child(
                Input::new(&title)
                    .id("commit-title")
                    .aria_label("Título do commit")
                    .h(ui(28.))
                    .bg(colors.editor)
                    .when(count > 0, |input| input.suffix(self.render_count(count, cx))),
            )
            .child(Textarea::new(&body).aria_label("Descrição do commit").bg(colors.editor))
            .when(!coauthors.is_empty(), |it| {
                it.child(h_flex().flex_wrap().gap(ui(6.)).children(coauthors))
            })
            .child(
                h_flex()
                    .child(
                        Checkbox::new("amend")
                            .label("Corrigir o último commit")
                            .checked(self.amend)
                            .disabled(
                                !self.status.has_commits || self.is_committing || self.is_halfway(),
                            )
                            .on_click(cx.listener(|this, amend: &bool, _, cx| {
                                this.set_amend(*amend, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(self.render_types(cx))
                    .child(self.render_templates(cx))
                    .child(self.render_people(cx)),
            )
            .children(warning)
            .child(
                Button::new("commit")
                    .primary()
                    .w_full()
                    .h(ui(28.))
                    .label(label.clone())
                    .accessibility_label(label)
                    .tooltip("Ctrl+Enter")
                    .disabled(!self.can_commit(cx))
                    .on_click(cx.listener(|this, _, _, cx| this.commit(cx))),
            )
    }
}
