//! The question before an operation that stopped halfway is thrown away.

use gpui_kit::{
    Context, EventEmitter, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window,
    component::{
        Disableable as _, Icon,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::forms::{footer_with, problem},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbortFormEvent {
    Abort,
    Close,
}

pub struct AbortForm {
    /// Such as `merge`.
    name: &'static str,
    about: SharedString,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<AbortFormEvent> for AbortForm {}

impl AbortForm {
    /// `branch` is what goes back to how it was.
    pub fn new(name: &'static str, branch: &str) -> Self {
        let about = format!(
            "{branch} volta a ser como era antes do {name}. Suas alterações de antes continuam no \
             lugar."
        );
        Self { name, about: about.into(), is_busy: false, problem: None }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.is_busy, true) {
            cx.emit(AbortFormEvent::Abort);
            cx.notify();
        }
    }

    /// It is still halfway.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }
}

impl Render for AbortForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let warning = "O que você já resolveu se perde, e abortar não pode ser desfeito.";
        v_flex()
            .gap(ui(12.))
            .child(div().child(self.about.clone()))
            .child(
                h_flex()
                    .items_start()
                    .gap(ui(8.))
                    .child(
                        Icon::new(AppIcon::Warning)
                            .flex_none()
                            .size(ui(16.))
                            .text_color(colors(cx).warning),
                    )
                    .child(div().flex_1().min_w_0().child(warning)),
            )
            .children(problem(self.problem.as_ref(), cx))
            .child(footer_with(
                format!("Continuar no {}", self.name),
                cx.listener(|_, _, _, cx| cx.emit(AbortFormEvent::Close)),
                Button::new("abort-submit")
                    .danger()
                    .label(format!("Abortar {}", self.name))
                    .accessibility_label("Confirmar abortar")
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
