//! Starting a feature, a release or a hotfix.

use gitatlas_core::vcs::git::FlowKind;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window,
    component::{
        ActiveTheme as _, Disableable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
};

use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::{
        forms::{footer, labeled, problem},
        repository::references::ReferencesView,
        widgets::{choice, icon_button},
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowFormEvent {
    Start {
        name: String,
        /// What it comes from, as Git knows it.
        from: String,
    },
    /// The branch where features and releases start is still to be made.
    MakeDevelop {
        name: String,
        from: String,
    },
    /// The one that is checked out.
    Finish(String),
    Names,
    Close,
}

pub struct FlowForm {
    references: Entity<ReferencesView>,
    kind: FlowKind,
    /// Without the prefix. Each kind has its own, with a suggestion.
    names: [Entity<InputState>; 3],
    /// For when there is no name to write.
    focus: FocusHandle,
    is_busy: bool,
    makes_develop: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<FlowFormEvent> for FlowForm {}

fn title(kind: FlowKind) -> &'static str {
    match kind {
        FlowKind::Feature => "Feature",
        FlowKind::Release => "Release",
        FlowKind::Hotfix => "Hotfix",
    }
}

impl FlowForm {
    pub fn new(
        references: Entity<ReferencesView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // A branch may come or go while it is open.
        cx.observe(&references, |_, _, cx| cx.notify()).detach();
        let names = FlowKind::ALL.map(|kind| {
            let known = references.read(cx).references();
            let suggestion = known.flow.suggestion(kind, known).unwrap_or_default();
            let hint = match kind {
                FlowKind::Feature => "minha-feature",
                FlowKind::Release | FlowKind::Hotfix => "1.0.0",
            };
            let name = cx
                .new(|cx| InputState::new(window, cx).placeholder(hint).default_value(suggestion));
            cx.subscribe(&name, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            name
        });
        Self {
            references,
            kind: FlowKind::Feature,
            names,
            focus: cx.focus_handle(),
            is_busy: false,
            makes_develop: false,
            problem: None,
        }
    }

    fn name(&self) -> &Entity<InputState> {
        &self.names[self.kind as usize]
    }

    /// Where the keyboard goes when it opens.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        let references = self.references.read(cx).references();
        match references.flow.origin(self.kind, references) {
            Some(_) => self.name().focus_handle(cx),
            None => self.focus.clone(),
        }
    }

    /// Whether there is something left to do here.
    pub fn done(&mut self, cx: &mut Context<Self>) -> bool {
        self.is_busy = false;
        cx.notify();
        !std::mem::take(&mut self.makes_develop)
    }

    /// It was not made: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.makes_develop = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.name().read(cx).value().trim().to_owned();
        let references = self.references.read(cx).references();
        let flow = &references.flow;
        let Some(origin) = flow.origin(self.kind, references) else { return };
        if name.is_empty() || self.is_busy {
            return;
        }
        let name = format!("{}{name}", flow.prefix(self.kind));
        self.is_busy = true;
        cx.emit(FlowFormEvent::Start { name, from: origin.revision });
        cx.notify();
    }

    fn make_develop(&mut self, from: String, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        (self.is_busy, self.makes_develop) = (true, true);
        let name = self.references.read(cx).references().flow.develop.clone();
        cx.emit(FlowFormEvent::MakeDevelop { name, from });
        cx.notify();
    }

    /// The way to finish what is checked out.
    fn render_current(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let references = self.references.read(cx).references();
        let branch = references.current()?.name.clone();
        let (kind, _) = references.flow.of(&branch)?;
        let label = format!("Concluir {}", kind.name());
        let colors = colors(cx);
        let row = h_flex()
            .gap(ui(8.))
            .pb(ui(12.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.secondary)
                    .child(format!("Você está em {branch}")),
            )
            .child(
                Button::new("flow-finish")
                    .outline()
                    .label(label.clone())
                    .accessibility_label(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(FlowFormEvent::Finish(branch.clone()));
                    })),
            );
        Some(row.into_any_element())
    }

    fn render_start(&self, cx: &mut Context<Self>) -> AnyElement {
        let references = self.references.read(cx).references();
        let flow = &references.flow;
        let (colors, mono) = (colors(cx), cx.theme().mono_font_family.clone());
        let kind = self.kind;
        let Some(origin) = flow.origin(kind, references) else {
            return self.render_missing(cx);
        };
        let targets = flow.targets(kind).join(" e ");
        let ahead = match origin.ahead {
            0 => String::new(),
            ahead => {
                let more = count(ahead, "commit", "commits");
                format!(", que tem {more} a mais que a sua")
            }
        };
        let verb = if kind == FlowKind::Feature { "volta" } else { "vai" };
        let about = format!("Parte de {}{ahead}. Ao concluir, {verb} para {targets}.", origin.name);
        let prefix = flow.prefix(kind).to_owned();
        let is_empty = self.name().read(cx).value().trim().is_empty();
        let label = format!("Começar {}", kind.name());
        v_flex()
            .gap(ui(12.))
            .child(labeled(
                "Nome",
                Input::new(self.name())
                    .id("flow-name")
                    .aria_label("Nome")
                    .bg(colors.editor)
                    .prefix(div().font_family(mono).text_color(colors.secondary).child(prefix)),
            ))
            .child(div().text_color(colors.secondary).child(about))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(FlowFormEvent::Close)),
                Button::new("flow-submit")
                    .primary()
                    .label(label.clone())
                    .accessibility_label(label)
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
            .into_any_element()
    }

    /// The branch that it should come from is nowhere.
    fn render_missing(&self, cx: &mut Context<Self>) -> AnyElement {
        let references = self.references.read(cx).references();
        let flow = &references.flow;
        let main = flow.origin(FlowKind::Hotfix, references);
        let close = cx.listener(|_, _, _, cx| cx.emit(FlowFormEvent::Close));
        let (about, submit) = match main {
            Some(main) => {
                let (develop, revision) = (&flow.develop, main.revision);
                let label = format!("Criar {develop} a partir de {}", main.name);
                let submit = Button::new("flow-develop")
                    .primary()
                    .label(label.clone())
                    .accessibility_label(label)
                    .disabled(self.is_busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.make_develop(revision.clone(), cx);
                    }));
                let about = format!(
                    "Este repositório ainda não tem a branch {develop}, de onde saem as features \
                     e as releases."
                );
                (about, submit)
            }
            None => {
                let submit = Button::new("flow-names")
                    .primary()
                    .label("Mudar os nomes")
                    .accessibility_label("Mudar os nomes")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FlowFormEvent::Names)));
                let about = format!(
                    "Este repositório não tem a branch {}. Se a principal tem outro nome, diga \
                     qual é.",
                    flow.main
                );
                (about, submit)
            }
        };
        v_flex()
            .gap(ui(12.))
            .child(div().child(about))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(close, submit))
            .into_any_element()
    }
}

impl Render for FlowForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = FlowKind::ALL.map(|kind| (kind, title(kind)));
        v_flex()
            .track_focus(&self.focus)
            .gap(ui(12.))
            .children(self.render_current(cx))
            .child(
                h_flex()
                    .justify_between()
                    .child(div().text_size(ui(15.)).font_semibold().child("Começar"))
                    .child(
                        icon_button("flow-settings", AppIcon::Settings, "Nomes do Git Flow")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(FlowFormEvent::Names))),
                    ),
            )
            .child(h_flex().child(choice(
                "O que começar",
                &options,
                self.kind,
                cx,
                |kind, cx: &mut Context<Self>| {
                    let this = cx.weak_entity();
                    cx.defer(move |cx| {
                        this.update(cx, |this, cx| {
                            (this.kind, this.problem) = (kind, None);
                            cx.notify();
                        })
                        .ok();
                    });
                },
            )))
            .child(self.render_start(cx))
    }
}
