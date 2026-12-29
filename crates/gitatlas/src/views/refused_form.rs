//! Why a commit was not made, with everything that was said and the ways to go on.

use gpui_kit::{
    Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div, px,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedFormEvent {
    Again,
    /// Without what got in the way, only this time.
    Without,
    Close,
}

pub struct RefusedForm {
    pub about: SharedString,
    /// What to do about it.
    pub advice: SharedString,
    /// What the programs said, whole.
    pub output: SharedString,
    /// The button that goes on without it.
    pub without: &'static str,
}

impl EventEmitter<RefusedFormEvent> for RefusedForm {}

impl Render for RefusedForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        v_flex()
            .gap(ui(12.))
            .child(div().child(self.about.clone()))
            .child(
                h_flex()
                    .id("advice")
                    .role(Role::Status)
                    .aria_label(self.advice.clone())
                    .items_start()
                    .gap(ui(8.))
                    .child(Icon::new(AppIcon::Lightbulb).size(ui(16.)).mt(ui(2.)))
                    .child(div().flex_1().min_w_0().child(self.advice.clone()))
                    .test_support(),
            )
            .child(
                div()
                    .id("output")
                    .aria_label("O que foi respondido")
                    .max_h(ui(300.))
                    .overflow_y_scroll()
                    .p(ui(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor)
                    .font_family(mono)
                    .text_size(ui(12.))
                    .child(self.output.clone()),
            )
            .child(
                h_flex()
                    .gap(ui(8.))
                    .child(div().flex_1())
                    .child(
                        Button::new("close")
                            .ghost()
                            .label("Fechar")
                            .accessibility_label("Fechar")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(RefusedFormEvent::Close))),
                    )
                    .child(
                        Button::new("without")
                            .label(self.without)
                            .accessibility_label(self.without)
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(RefusedFormEvent::Without)),
                            ),
                    )
                    .child(
                        Button::new("again")
                            .primary()
                            .label("Tentar de novo")
                            .accessibility_label("Tentar de novo")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(RefusedFormEvent::Again))),
                    ),
            )
    }
}
