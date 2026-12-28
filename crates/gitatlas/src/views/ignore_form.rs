//! The `.gitignore` of the repository, to edit as text.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Styled as _, Window,
    component::{
        ActiveTheme as _, Disableable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Textarea, TextareaState},
        v_flex,
    },
    div,
};

use crate::theme::{colors, ui};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IgnoreFormEvent {
    /// `shown` is what the file had when it was read.
    Save { shown: String, text: String },
    /// There is nothing to save.
    Close,
}

pub struct IgnoreForm {
    shown: String,
    text: Entity<TextareaState>,
    is_saving: bool,
}

impl EventEmitter<IgnoreFormEvent> for IgnoreForm {}

impl IgnoreForm {
    pub fn new(shown: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| {
            let mut state =
                TextareaState::new(window, cx).rows(14).placeholder("Um padrão por linha");
            state.set_value(shown.replace("\r\n", "\n"), window, cx);
            state
        });
        Self { shown, text, is_saving: false }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| text.focus(window, cx));
    }

    /// It was not saved: what is written stays, to try again.
    pub fn failed(&mut self, cx: &mut Context<Self>) {
        self.is_saving = false;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_saving {
            return;
        }
        let text = self.text.read(cx).value().replace("\r\n", "\n");
        if text == self.shown.replace("\r\n", "\n") {
            cx.emit(IgnoreFormEvent::Close);
            return;
        }
        // The field only knows one end of line. The file keeps its own.
        let text = if self.shown.contains("\r\n") { text.replace('\n', "\r\n") } else { text };
        self.is_saving = true;
        cx.emit(IgnoreFormEvent::Save { shown: self.shown.clone(), text });
        cx.notify();
    }
}

impl Render for IgnoreForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        v_flex()
            .gap(ui(12.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.key == "enter" && key.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    this.save(cx);
                }
            }))
            .child(div().text_size(ui(12.)).text_color(colors.secondary).child(
                "Um padrão por linha: “*.log” é todo arquivo .log, “/pasta/” é a pasta da raiz e \
                 “!” na frente traz de volta. Só vale para arquivos que o Git ainda não rastreia.",
            ))
            .child(
                Textarea::new(&self.text)
                    .aria_label("Conteúdo do .gitignore")
                    .font_family(cx.theme().mono_font_family.clone())
                    .bg(colors.editor),
            )
            .child(
                h_flex().child(div().flex_1()).child(
                    Button::new("save-ignore")
                        .primary()
                        .label("Salvar")
                        .accessibility_label("Salvar o .gitignore")
                        .tooltip("Ctrl+Enter")
                        .disabled(self.is_saving)
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                ),
            )
    }
}
