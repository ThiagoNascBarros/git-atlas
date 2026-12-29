//! A new tag.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        v_flex,
    },
    div,
};

use crate::{
    theme::{colors, ui},
    views::forms::{footer, labeled, problem},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagFormEvent {
    Create {
        name: String,
        message: String,
        /// Send it to the server too.
        send: bool,
    },
    Close,
}

pub struct TagForm {
    name: Entity<InputState>,
    message: Entity<TextareaState>,
    /// The commit that gets it.
    about: SharedString,
    /// Where it can go.
    remote: Option<String>,
    send: bool,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<TagFormEvent> for TagForm {}

impl TagForm {
    pub fn new(
        about: impl Into<SharedString>,
        remote: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("v1.0.0"));
        cx.subscribe(&name, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let message = cx.new(|cx| {
            let hint = "Opcional. Com ela, a tag guarda autor e data.";
            TextareaState::new(window, cx).auto_grow(3, 8).placeholder(hint)
        });
        let about = about.into();
        Self { name, message, about, remote, send: false, is_busy: false, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    /// It was not made: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || std::mem::replace(&mut self.is_busy, true) {
            return;
        }
        let message = self.message.read(cx).value().trim().to_owned();
        cx.emit(TagFormEvent::Create { name, message, send: self.send });
        cx.notify();
    }
}

impl Render for TagForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let is_empty = self.name.read(cx).value().trim().is_empty();
        let send = self.remote.as_ref().map(|remote| {
            Checkbox::new("send-tag")
                .label(format!("Enviar para {remote}"))
                .checked(self.send)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.send = *checked;
                    cx.notify();
                }))
        });
        v_flex()
            .gap(ui(12.))
            .child(labeled(
                "Nome",
                Input::new(&self.name).id("tag-name").aria_label("Nome da tag").bg(colors.editor),
            ))
            .child(labeled(
                "Mensagem",
                Textarea::new(&self.message).aria_label("Mensagem da tag").bg(colors.editor),
            ))
            .child(div().truncate().text_color(colors.secondary).child(self.about.clone()))
            .children(send)
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(TagFormEvent::Close)),
                Button::new("tag-submit")
                    .primary()
                    .label("Criar tag")
                    .accessibility_label("Criar tag")
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
