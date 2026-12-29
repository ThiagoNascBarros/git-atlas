//! Why a commit was not made, with everything that was said and the ways to go on.

use gpui_kit::{
    ClipboardItem, Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window,
    component::{
        ActiveTheme as _, Icon, WindowExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        notification::NotificationType,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::widgets::{icon_button, toast};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

/// A longer answer shows only its end, where the reason usually is. The copy has all of it.
const LINES: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedFormEvent {
    Again,
    /// Without what got in the way, only this time.
    Without,
    Close,
}

/// The way to go on without what got in the way.
pub struct Without {
    pub name: &'static str,
    /// It skips a check that someone put there.
    pub is_risky: bool,
}

pub struct RefusedForm {
    about: SharedString,
    /// What to do about it.
    advice: Option<SharedString>,
    /// What the programs said, whole.
    output: String,
    shown: SharedString,
    without: Without,
}

impl EventEmitter<RefusedFormEvent> for RefusedForm {}

impl RefusedForm {
    pub fn new(
        about: impl Into<SharedString>,
        advice: Option<SharedString>,
        output: String,
        without: Without,
    ) -> Self {
        let hidden = output.lines().count().saturating_sub(LINES);
        let shown = match hidden {
            0 => output.clone(),
            _ => {
                let end: Vec<_> = output.lines().skip(hidden).collect();
                format!("[As primeiras {hidden} linhas estão na cópia.]\n{}", end.join("\n"))
            }
        };
        Self { about: about.into(), advice, output, shown: shown.into(), without }
    }

    fn render_output(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        let copy = icon_button("copy-output", AppIcon::Copy, "Copiar a resposta").on_click(
            cx.listener(|this, _, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(this.output.clone()));
                window.push_notification(toast(NotificationType::Success, "Resposta copiada"), cx);
            }),
        );
        div()
            .relative()
            .child(
                div()
                    .id("output")
                    .role(Role::Log)
                    .aria_label(self.shown.clone())
                    .max_h(ui(300.))
                    .overflow_y_scroll()
                    .p(ui(12.))
                    .pr(ui(40.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor)
                    .font_family(mono)
                    .text_size(ui(12.))
                    .child(self.shown.clone())
                    .test_support(),
            )
            .child(div().absolute().top(ui(6.)).right(ui(8.)).child(copy))
    }

    fn render_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Without { name, is_risky } = self.without;
        let without = Button::new("without")
            .label(name)
            .accessibility_label(name)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(RefusedFormEvent::Without)));
        // Away from the others, so that nobody picks it by habit.
        let (first, last) = match is_risky {
            true => (Some(without.ghost().icon(Icon::new(AppIcon::Warning))), None),
            false => (None, Some(without)),
        };
        h_flex()
            .gap(ui(8.))
            .children(first)
            .child(div().flex_1())
            .child(
                Button::new("close")
                    .ghost()
                    .label("Fechar")
                    .accessibility_label("Fechar")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RefusedFormEvent::Close))),
            )
            .children(last)
            .child(
                Button::new("again")
                    .primary()
                    .label("Tentar de novo")
                    .accessibility_label("Tentar de novo")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RefusedFormEvent::Again))),
            )
    }
}

impl Render for RefusedForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let advice = self.advice.clone().map(|advice| {
            h_flex()
                .id("advice")
                .role(Role::Status)
                .aria_label(advice.clone())
                .items_start()
                .gap(ui(8.))
                .child(Icon::new(AppIcon::Lightbulb).size(ui(16.)).mt(ui(2.)))
                .child(div().flex_1().min_w_0().child(advice))
                .test_support()
        });
        v_flex()
            .gap(ui(12.))
            .child(div().child(self.about.clone()))
            .when_some(advice, |form, advice| form.child(advice))
            .child(self.render_output(cx))
            .child(self.render_buttons(cx))
    }
}
