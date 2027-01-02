//! Going somewhere else when some of the changes are in the way.

use std::path::PathBuf;

use gitatlas_core::vcs::engine::Carry;
use gpui_kit::{
    Context, EventEmitter, IntoElement, ParentElement as _, Render, Styled as _, Window,
    component::{
        Icon,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::forms::{Way, footer, ways},
};

/// More than this would push the choices out of the window.
const SHOWN: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchFormEvent {
    Go(Carry),
    Close,
}

pub struct SwitchForm {
    /// Where to, as in `em main`.
    place: String,
    files: Vec<PathBuf>,
    carry: Carry,
}

impl EventEmitter<SwitchFormEvent> for SwitchForm {}

impl SwitchForm {
    pub fn new(place: String, files: Vec<PathBuf>) -> Self {
        Self { place, files, carry: Carry::PutAway }
    }

    pub fn submit(&self, cx: &mut Context<Self>) {
        cx.emit(SwitchFormEvent::Go(self.carry));
    }
}

/// The files, each with its folder, and how many did not fit.
pub fn file_list(files: &[PathBuf], cx: &gpui_kit::App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let rows = files.iter().take(SHOWN).map(|file| {
        let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy().into_owned();
        let folder = file.parent().map(|it| it.display().to_string()).unwrap_or_default();
        h_flex()
            .px(ui(12.))
            .h(ui(26.))
            .gap(ui(8.))
            .child(Icon::new(AppIcon::Document).size(ui(14.)).text_color(colors.secondary))
            .child(div().flex_none().max_w_full().truncate().child(name))
            .child(div().min_w_0().truncate().text_color(colors.secondary).child(folder))
    });
    let hidden = files.len().saturating_sub(SHOWN);
    v_flex()
        .py(ui(4.))
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor)
        .children(rows)
        .when(hidden > 0, |list| {
            let more = format!("e mais {}", count(hidden, "arquivo", "arquivos"));
            list.child(div().px(ui(12.)).h(ui(26.)).text_color(colors.secondary).child(more))
        })
}

impl Render for SwitchForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let files = match self.files.len() {
            1 => "Você alterou 1 arquivo que é diferente".to_owned(),
            number => format!("Você alterou {number} arquivos que são diferentes"),
        };
        let choices = vec![
            Way::new(
                Carry::PutAway,
                "Guardar e mudar",
                "As alterações vão para um stash, prontas para aplicar depois.",
            ),
            Way::new(
                Carry::Join,
                "Levar comigo",
                "Elas se juntam ao que há lá. Pode haver conflitos para você resolver.",
            ),
        ];
        let submit = if self.carry == Carry::Join { "Levar e mudar" } else { "Guardar e mudar" };
        v_flex()
            .gap(ui(12.))
            .child(div().child(format!("{files} {}:", self.place)))
            .child(file_list(&self.files, cx))
            .child(ways("O que fazer com elas", choices, self.carry, cx, |this, carry, _| {
                this.carry = carry;
            }))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(SwitchFormEvent::Close)),
                Button::new("switch-submit")
                    .primary()
                    .label(submit)
                    .accessibility_label("Mudar assim")
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
