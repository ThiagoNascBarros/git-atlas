//! A repository that starts now: its name, where it goes and its first files.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::git::{Ignore, License, NewRepository};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window,
    component::{
        Disableable as _, IndexPath,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        select::{SearchableVec, Select, SelectState},
        v_flex,
    },
};

use crate::{
    text::{long_path, short_path},
    theme::{colors, ui},
    views::forms::{folder_field, footer, labeled, problem},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateFormEvent {
    Create(NewRepository),
    /// Picks the folder that will hold it.
    Browse,
    Close,
}

type Choices = Entity<SelectState<SearchableVec<SharedString>>>;

/// What the first choice of both lists is called.
const NOTHING: &str = "Nenhum";
const NO_LICENSE: &str = "Nenhuma";

pub struct CreateForm {
    home: PathBuf,
    name: Entity<InputState>,
    parent: Entity<InputState>,
    ignore: Choices,
    license: Choices,
    branch: Entity<InputState>,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<CreateFormEvent> for CreateForm {}

impl CreateForm {
    pub fn new(
        home: PathBuf,
        parent: &Path,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("meu-projeto"));
        let parent = short_path(parent, &home);
        let parent = cx.new(|cx| InputState::new(window, cx).default_value(parent));
        let branch = cx.new(|cx| InputState::new(window, cx).default_value(branch));
        for field in [&name, &parent, &branch] {
            cx.subscribe(field, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
        }
        let mut choices = |first: &'static str, names: Vec<&'static str>| {
            let names =
                [first].into_iter().chain(names).map(SharedString::from).collect::<Vec<_>>();
            let first = Some(IndexPath::default());
            cx.new(|cx| SelectState::new(SearchableVec::new(names), first, window, cx))
        };
        let ignore = choices(NOTHING, Ignore::ALL.map(Ignore::name).to_vec());
        let license = choices(NO_LICENSE, License::ALL.map(License::name).to_vec());
        Self { home, name, parent, ignore, license, branch, is_busy: false, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    pub fn set_parent(&mut self, parent: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let text = short_path(parent, &self.home);
        self.parent.update(cx, |parent, cx| parent.set_value(text, window, cx));
    }

    /// It was not made: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.is_busy {
            return;
        }
        cx.notify();
        if name.contains('/') || name == "." || name == ".." {
            self.problem = Some("Use um nome sem barras.".into());
            return;
        }
        let Some(parent) = long_path(&self.parent.read(cx).value(), &self.home) else {
            self.problem = Some("Escreva o caminho completo da pasta, desde / ou ~.".into());
            return;
        };
        let chosen = |choices: &Choices| choices.read(cx).selected_value().cloned();
        let (ignore, license) = (chosen(&self.ignore), chosen(&self.license));
        let is = |chosen: &Option<SharedString>, name| chosen.as_ref().is_some_and(|it| it == name);
        let new = NewRepository {
            folder: parent.join(name),
            ignore: Ignore::ALL.into_iter().find(|it| is(&ignore, it.name())),
            license: License::ALL.into_iter().find(|it| is(&license, it.name())),
            branch: self.branch.read(cx).value().trim().to_owned(),
        };
        (self.is_busy, self.problem) = (true, None);
        cx.emit(CreateFormEvent::Create(new));
    }
}

impl Render for CreateForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = colors(cx).editor;
        let is_empty = self.name.read(cx).value().trim().is_empty();
        let field = |state: &Entity<InputState>, id: &'static str, name: &'static str| {
            Input::new(state).id(id).aria_label(name).bg(editor)
        };
        let choose = |state: &Choices, id: &'static str, name: &'static str| {
            let select = Select::new(state).id(id).accessibility_label(name);
            labeled(name, select).flex_1().min_w_0()
        };
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(labeled("Nome", field(&self.name, "new-name", "Nome")))
            .child(folder_field(
                "Dentro de",
                field(&self.parent, "new-parent", "Dentro de"),
                self.is_busy,
                cx.listener(|_, _, _, cx| cx.emit(CreateFormEvent::Browse)),
            ))
            .child(
                h_flex()
                    .gap(ui(12.))
                    .child(choose(&self.ignore, "new-ignore", "Ignorar arquivos de"))
                    .child(choose(&self.license, "new-license", "Licença")),
            )
            .child(labeled("Branch inicial", field(&self.branch, "new-branch", "Branch inicial")))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(CreateFormEvent::Close)),
                Button::new("new-submit")
                    .primary()
                    .label("Criar repositório")
                    .accessibility_label("Criar")
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
