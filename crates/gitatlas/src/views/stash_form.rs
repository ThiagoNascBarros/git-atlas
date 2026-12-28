//! What to put away, and with which message.

use std::path::PathBuf;

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, Styled as _, Window,
    component::{
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};

use crate::theme::ui;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StashFormEvent {
    Stash { message: String, new_files: bool, chosen: Option<Vec<PathBuf>> },
}

pub struct StashForm {
    message: Entity<InputState>,
    /// The files that were selected when it opened.
    selected: Vec<PathBuf>,
    only_selected: bool,
    new_files: bool,
}

impl EventEmitter<StashFormEvent> for StashForm {}

impl StashForm {
    pub fn new(selected: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message =
            cx.new(|cx| InputState::new(window, cx).placeholder("Mensagem (pode ficar vazia)"));
        cx.subscribe(&message, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(cx);
            }
        })
        .detach();
        Self { message, selected, only_selected: false, new_files: true }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.message.focus_handle(cx).focus(window, cx);
    }

    fn submit(&self, cx: &mut Context<Self>) {
        cx.emit(StashFormEvent::Stash {
            message: self.message.read(cx).value().trim().to_owned(),
            // The ones that were chosen go, whatever they are.
            new_files: self.new_files || self.only_selected,
            chosen: self.only_selected.then(|| self.selected.clone()),
        });
    }
}

impl Render for StashForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = match self.selected.as_slice() {
            [] => None,
            [file] => {
                let name = file.file_name().unwrap_or(file.as_os_str());
                Some(format!("Só {}", name.to_string_lossy()))
            }
            files => Some(format!("Só os {} selecionados", files.len())),
        };
        v_flex()
            .gap(ui(12.))
            .child(Input::new(&self.message).id("stash-message").aria_label("Mensagem do stash"))
            .when_some(selected, |it, label| {
                it.child(
                    Checkbox::new("only-selected")
                        .label(label)
                        .checked(self.only_selected)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.only_selected = *checked;
                            cx.notify();
                        })),
                )
            })
            .when(!self.only_selected, |it| {
                it.child(
                    Checkbox::new("new-files")
                        .label("Incluir arquivos novos")
                        .checked(self.new_files)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.new_files = *checked;
                            cx.notify();
                        })),
                )
            })
            .child(
                h_flex().child(div().flex_1()).child(
                    Button::new("stash-submit")
                        .primary()
                        .label("Guardar")
                        .accessibility_label("Guardar alterações")
                        .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                ),
            )
    }
}
