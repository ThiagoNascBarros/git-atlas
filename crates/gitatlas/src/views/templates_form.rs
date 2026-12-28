//! The messages to start from in this repository: to keep the one that is written, or to delete.

use gitatlas_core::{
    config::{Template, Templates},
    vcs::git::Message,
};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::widgets::icon_button;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

/// These are the ones to keep from now on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatesChanged(pub Templates);

pub struct TemplatesForm {
    name: Entity<InputState>,
    /// What is written in the commit box.
    message: Message,
    templates: Templates,
    /// The last one that was deleted, and where it was.
    deleted: Option<(usize, Template)>,
}

impl EventEmitter<TemplatesChanged> for TemplatesForm {}

impl TemplatesForm {
    pub fn new(
        message: Message,
        templates: Templates,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Nome do modelo"));
        cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.keep(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        Self { name, message, templates, deleted: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.focus_handle(cx).focus(window, cx);
    }

    fn typed_name(&self, cx: &gpui_kit::App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        if name.is_empty() || self.message.is_empty() {
            return;
        }
        self.templates.put(Template { name, message: self.message.clone() });
        self.name.update(cx, |name, cx| name.set_value("", window, cx));
        self.changed(cx);
    }

    fn delete(&mut self, index: usize, cx: &mut Context<Self>) {
        self.deleted = Some((index, self.templates.items.remove(index)));
        self.changed(cx);
    }

    fn bring_back(&mut self, cx: &mut Context<Self>) {
        if let Some((index, template)) = self.deleted.take() {
            // One with the same name may have come meanwhile, and is the newer one.
            if self.templates.items.iter().all(|it| it.name != template.name) {
                let index = index.min(self.templates.items.len());
                self.templates.items.insert(index, template);
            }
            self.changed(cx);
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(TemplatesChanged(self.templates.clone()));
        cx.notify();
    }

    fn render_template(
        &self,
        index: usize,
        template: &Template,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let Template { name, message } = template;
        let start = if message.title.is_empty() { &message.body } else { &message.title };
        h_flex()
            .id(("template", index))
            .aria_label(format!("Modelo {name}"))
            .h(ui(34.))
            .px(ui(8.))
            .gap(ui(8.))
            .rounded(px(6.))
            .hover(|it| it.bg(colors.hover))
            .child(div().flex_none().max_w(ui(180.)).truncate().child(name.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.secondary)
                    .child(start.lines().next().unwrap_or_default().to_owned()),
            )
            .child(
                icon_button(
                    ("delete-template", index),
                    AppIcon::Delete,
                    format!("Apagar o modelo {name}"),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.delete(index, cx))),
            )
            .test_support()
    }
}

impl Render for TemplatesForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let secondary = colors(cx).secondary;
        let name = self.typed_name(cx);
        let is_there = self.templates.items.iter().any(|it| it.name == name);
        let help = match self.message.is_empty() {
            true => "Para guardar um modelo, escreva antes a mensagem no painel do commit.",
            false => "Guarda o título e a descrição que estão no painel do commit.",
        };
        let rows = self.templates.items.iter().enumerate();
        let rows: Vec<_> =
            rows.map(|(index, template)| self.render_template(index, template, cx)).collect();
        let deleted = self.deleted.as_ref().map(|(_, template)| {
            let name = &template.name;
            h_flex()
                .gap(ui(8.))
                .text_color(secondary)
                .child(div().flex_1().min_w_0().truncate().child(format!("“{name}” foi apagado.")))
                .child(
                    Button::new("bring-back")
                        .outline()
                        .label("Desfazer")
                        .accessibility_label(format!("Trazer de volta o modelo {name}"))
                        .on_click(cx.listener(|this, _, _, cx| this.bring_back(cx))),
                )
        });
        v_flex()
            .gap(ui(12.))
            .child(div().text_size(ui(12.)).text_color(secondary).child(help))
            .child(
                h_flex()
                    .gap(ui(8.))
                    .child(div().flex_1().child(
                        Input::new(&self.name).id("template-name").aria_label("Nome do modelo"),
                    ))
                    .child(
                        Button::new("keep-template")
                            .primary()
                            .label(if is_there { "Substituir" } else { "Guardar" })
                            .accessibility_label("Guardar modelo")
                            .disabled(name.is_empty() || self.message.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.keep(window, cx))),
                    ),
            )
            .when(!rows.is_empty(), |it| {
                it.child(
                    v_flex().id("templates").max_h(ui(280.)).overflow_y_scroll().children(rows),
                )
            })
            .children(deleted)
    }
}
