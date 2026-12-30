//! What the branches and the tags of Git Flow are called in this repository.

use gitatlas_core::vcs::git::Flow;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window,
    component::{
        ActiveTheme as _, Disableable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
};

use crate::{
    theme::{colors, ui},
    views::forms::{footer, labeled, problem},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowNamesEvent {
    Save(Flow),
    Close,
}

/// The names, in the order of the fields.
const FIELDS: [(&str, &str); 6] = [
    ("flow-main", "Branch principal"),
    ("flow-develop", "Branch de desenvolvimento"),
    ("flow-feature", "Início de uma feature"),
    ("flow-release", "Início de uma release"),
    ("flow-hotfix", "Início de um hotfix"),
    ("flow-tag", "Início de uma tag"),
];

pub struct FlowNamesForm {
    fields: [Entity<InputState>; 6],
    before: Flow,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<FlowNamesEvent> for FlowNamesForm {}

impl FlowNamesForm {
    pub fn new(flow: Flow, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Flow { main, develop, feature, release, hotfix, tag } = flow.clone();
        let fields = [main, develop, feature, release, hotfix, tag].map(|value| {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(value));
            cx.subscribe(&field, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            field
        });
        Self { fields, before: flow, is_busy: false, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields[0].update(cx, |field, cx| field.focus(window, cx));
    }

    /// They are as before: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let value = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let [main, develop, feature, release, hotfix, tag] = self.fields.each_ref().map(value);
        let flow = Flow { main, develop, feature, release, hotfix, tag };
        if flow == self.before {
            return cx.emit(FlowNamesEvent::Close);
        }
        if !std::mem::replace(&mut self.is_busy, true) {
            cx.emit(FlowNamesEvent::Save(flow));
            cx.notify();
        }
    }
}

impl Render for FlowNamesForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        let fields: Vec<_> = self.fields.iter().zip(FIELDS).collect();
        let rows = fields.chunks(2).map(|pair| {
            h_flex().items_start().gap(ui(12.)).children(pair.iter().map(|(field, (id, name))| {
                let field = Input::new(field)
                    .id(*id)
                    .aria_label(*name)
                    .font_family(mono.clone())
                    .bg(colors.editor);
                labeled(name, field).flex_1().min_w_0()
            }))
        });
        let about = "Valem só para este repositório. O Git os guarda na configuração, no mesmo \
                     lugar que a ferramenta git-flow.";
        v_flex()
            .gap(ui(12.))
            .child(div().text_color(colors.secondary).child(about))
            .children(rows)
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(FlowNamesEvent::Close)),
                Button::new("flow-names-submit")
                    .primary()
                    .label("Guardar nomes")
                    .accessibility_label("Guardar nomes")
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
