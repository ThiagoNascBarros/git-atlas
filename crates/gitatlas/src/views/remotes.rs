//! The servers of a repository: which there are, whether they answer, and a form for one of them.

use std::collections::BTreeMap;

use gitatlas_core::vcs::git::{Remote, without_password};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::{
        forms::{footer, labeled, problem},
        motion::working,
        widgets::icon_button,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemotesEvent {
    Add,
    Edit(Remote),
    Remove(String),
    Test(String),
    /// Whether a fetch takes out of the list the branches that left the server.
    Forget(bool),
    Close,
}

/// How a server did when it was tested.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Waiting,
    Answered,
    /// With the reason.
    Silent(SharedString),
}

pub struct RemotesView {
    remotes: Vec<Remote>,
    answers: BTreeMap<String, Answer>,
    forgets: bool,
    /// Tells when the repository changes, while this is open.
    _watching: Subscription,
}

impl EventEmitter<RemotesEvent> for RemotesView {}

impl RemotesView {
    pub fn new(remotes: Vec<Remote>, forgets: bool, watching: Subscription) -> Self {
        Self { remotes, answers: BTreeMap::new(), forgets, _watching: watching }
    }

    pub fn remotes(&self) -> &[Remote] {
        &self.remotes
    }

    pub fn set(&mut self, remotes: Vec<Remote>, forgets: bool, cx: &mut Context<Self>) {
        if remotes == self.remotes && forgets == self.forgets {
            return;
        }
        // An answer is only about the address that was tested.
        let before = std::mem::replace(&mut self.remotes, remotes);
        self.answers.retain(|name, _| {
            let find = |all: &[Remote]| all.iter().find(|it| it.name == *name).cloned();
            find(&before) == find(&self.remotes)
        });
        self.forgets = forgets;
        cx.notify();
    }

    /// With the reason for not answering, if it did not.
    pub fn answered(&mut self, name: &str, problem: Option<String>, cx: &mut Context<Self>) {
        // It may have changed meanwhile.
        if let Some(answer) = self.answers.get_mut(name) {
            *answer = problem.map_or(Answer::Answered, |it| Answer::Silent(it.into()));
            cx.notify();
        }
    }

    fn test(&mut self, name: String, cx: &mut Context<Self>) {
        self.answers.insert(name.clone(), Answer::Waiting);
        cx.emit(RemotesEvent::Test(name));
        cx.notify();
    }

    fn render_answer(&self, name: &str, cx: &Context<Self>) -> Option<AnyElement> {
        let colors = colors(cx);
        let (icon, color, text, about) = match self.answers.get(name)? {
            Answer::Waiting => {
                let icon = working(SharedString::from(format!("testing-{name}")), 16., cx);
                (icon, colors.secondary, "Testando", format!("Testando {name}"))
            }
            Answer::Answered => {
                let icon = Icon::new(AppIcon::Checkmark).size(ui(16.)).into_any_element();
                (icon, colors.success, "Respondeu", format!("{name} respondeu"))
            }
            Answer::Silent(why) => {
                let icon = Icon::new(AppIcon::Error).size(ui(16.)).into_any_element();
                (icon, colors.danger, "Não respondeu", format!("{name} não respondeu: {why}"))
            }
        };
        let answer = h_flex()
            .id(SharedString::from(format!("answer-{name}")))
            .role(Role::Status)
            .aria_label(about)
            .flex_none()
            .gap(ui(6.))
            .text_color(color)
            .child(icon)
            .child(text)
            .test_support();
        Some(answer.into_any_element())
    }

    fn render_remote(&self, at: usize, remote: &Remote, cx: &Context<Self>) -> AnyElement {
        let colors = colors(cx);
        let name = &remote.name;
        let mono = cx.theme().mono_font_family.clone();
        let fetch = without_password(&remote.fetch);
        let push = remote.push.as_deref().map(without_password);
        let mut about = format!("{name}, {fetch}");
        about.extend(push.as_ref().map(|push| format!(", envia para {push}")));
        let address = |text: String| {
            div()
                .truncate()
                .font_family(mono.clone())
                .text_size(ui(12.))
                .text_color(colors.secondary)
                .child(text)
        };
        let why = match self.answers.get(name) {
            Some(Answer::Silent(why)) => Some(why.clone()),
            _ => None,
        };
        let id = |what: &str| SharedString::from(format!("{what}-{name}"));
        let (test, edit, remove) = (name.clone(), remote.clone(), name.clone());
        let is_waiting = self.answers.get(name) == Some(&Answer::Waiting);
        h_flex()
            .id(id("remote"))
            .role(Role::ListItem)
            .aria_label(about)
            .px(ui(16.))
            .py(ui(10.))
            .gap(ui(12.))
            .when(at > 0, |row| row.border_t_1().border_color(colors.border))
            .child(Icon::new(AppIcon::Globe).size(ui(16.)).flex_none())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_semibold().child(name.clone()))
                    .child(address(fetch))
                    .children(push.map(|push| address(format!("envia para {push}"))))
                    .children(why.map(|why| div().text_size(ui(12.)).child(why))),
            )
            .children(self.render_answer(name, cx))
            .child(
                Button::new(id("test"))
                    .small()
                    .h(ui(28.))
                    .px(ui(10.))
                    .label("Testar")
                    .accessibility_label(format!("Testar {name}"))
                    .disabled(is_waiting)
                    .on_click(cx.listener(move |this, _, _, cx| this.test(test.clone(), cx))),
            )
            .child(icon_button(id("edit"), AppIcon::Edit, format!("Alterar {name}")).on_click(
                cx.listener(move |_, _, _, cx| cx.emit(RemotesEvent::Edit(edit.clone()))),
            ))
            .child(icon_button(id("remove"), AppIcon::Delete, format!("Remover {name}")).on_click(
                cx.listener(move |_, _, _, cx| cx.emit(RemotesEvent::Remove(remove.clone()))),
            ))
            .test_support()
            .into_any_element()
    }
}

impl Render for RemotesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let remotes = self.remotes.iter().enumerate();
        let remotes: Vec<_> = remotes.map(|(at, it)| self.render_remote(at, it, cx)).collect();
        let list = v_flex()
            .id("remotes")
            .role(Role::List)
            .aria_label("Remotos")
            .max_h(ui(360.))
            .overflow_y_scroll()
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.panel);
        let list = match remotes.is_empty() {
            true => list.child(
                div()
                    .p(ui(16.))
                    .text_color(colors.secondary)
                    .child("Este repositório só está neste computador."),
            ),
            false => list.children(remotes),
        };
        v_flex()
            .gap(ui(16.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(list)
            .child(
                h_flex().child(
                    Button::new("add-remote")
                        .icon(Icon::new(AppIcon::Add).size(ui(16.)))
                        .label("Adicionar remoto")
                        .accessibility_label("Adicionar remoto")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(RemotesEvent::Add))),
                ),
            )
            .child(
                Checkbox::new("forget-what-left")
                    .label("Ao buscar, tirar da lista as branches apagadas no remoto")
                    .checked(self.forgets)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.forgets = *checked;
                        cx.emit(RemotesEvent::Forget(*checked));
                        cx.notify();
                    })),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("close-remotes")
                        .primary()
                        .label("Concluir")
                        .accessibility_label("Concluir")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(RemotesEvent::Close))),
                ),
            )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteFormEvent {
    Save(Remote),
    Close,
}

pub struct RemoteForm {
    name: Entity<InputState>,
    fetch: Entity<InputState>,
    push: Entity<InputState>,
    is_new: bool,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<RemoteFormEvent> for RemoteForm {}

impl RemoteForm {
    /// `remote` has what is written at first.
    pub fn new(remote: Remote, is_new: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |value: String, hint: &'static str| {
            let field =
                cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value));
            cx.subscribe(&field, |this: &mut Self, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            field
        };
        Self {
            name: field(remote.name, "origin"),
            fetch: field(remote.fetch, "https://github.com/usuario/projeto.git"),
            push: field(remote.push.unwrap_or_default(), "O mesmo endereço"),
            is_new,
            is_busy: false,
            problem: None,
        }
    }

    /// In the first field that has nothing.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let has_name = self.is_new && !self.name.read(cx).value().is_empty();
        let field = if has_name { &self.fetch } else { &self.name };
        field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// It was not saved: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn written(&self, cx: &Context<Self>) -> Remote {
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let (name, fetch, push) = (text(&self.name), text(&self.fetch), text(&self.push));
        let push = (!push.is_empty() && push != fetch).then_some(push);
        Remote { name, fetch, push }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let remote = self.written(cx);
        if self.is_busy || remote.name.is_empty() || remote.fetch.is_empty() {
            return;
        }
        self.is_busy = true;
        cx.emit(RemoteFormEvent::Save(remote));
        cx.notify();
    }
}

impl Render for RemoteForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = colors(cx).editor;
        let written = self.written(cx);
        let is_empty = written.name.is_empty() || written.fetch.is_empty();
        let label = if self.is_new { "Adicionar" } else { "Salvar" };
        let field = |name: &'static str, id: &'static str, field: &Entity<InputState>| {
            labeled(name, Input::new(field).id(id).aria_label(name).bg(editor))
        };
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(field("Nome", "remote-name", &self.name))
            .child(field("Endereço", "remote-address", &self.fetch))
            .child(field("Endereço para enviar", "remote-push", &self.push))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(RemoteFormEvent::Close)),
                Button::new("remote-submit")
                    .primary()
                    .label(label)
                    .accessibility_label(label)
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
