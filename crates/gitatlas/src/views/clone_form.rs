//! Bringing a repository that is somewhere else: its address, where it goes and how it is going.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::git::{Progress, check_address, name_in};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
        progress::Progress as ProgressBar,
        v_flex,
    },
    div,
};

use crate::{
    text::{long_path, progress_text, short_path},
    theme::{colors, ui},
    views::forms::{folder_field, footer, labeled, problem},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneFormEvent {
    Clone {
        address: String,
        folder: PathBuf,
        is_recent: bool,
    },
    /// Picks the folder that will hold it.
    Browse,
    /// Stops what is running or, with nothing running, leaves.
    Cancel,
}

pub struct CloneForm {
    home: PathBuf,
    address: Entity<InputState>,
    folder: Entity<InputState>,
    /// Where new clones go. The name comes from the address.
    parent: PathBuf,
    /// The folder the address suggested. While the field has it, it follows the address.
    suggested: String,
    is_recent: bool,
    is_running: bool,
    progress: Option<Progress>,
    problem: Option<SharedString>,
}

impl EventEmitter<CloneFormEvent> for CloneForm {}

impl CloneForm {
    pub fn new(
        home: PathBuf,
        parent: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://github.com/usuario/projeto.git")
        });
        let suggested = short_path(&parent, &home);
        let folder = cx.new(|cx| InputState::new(window, cx).default_value(suggested.clone()));
        cx.subscribe_in(&address, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.suggest(window, cx);
            }
            this.on_input(event, cx);
        })
        .detach();
        cx.subscribe(&folder, |this, _, event, cx| this.on_input(event, cx)).detach();
        Self {
            home,
            address,
            folder,
            parent,
            suggested,
            is_recent: false,
            is_running: false,
            progress: None,
            problem: None,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |address, cx| address.focus(window, cx));
    }

    /// The folder that was picked, where the clone gets one of its own.
    pub fn set_parent(&mut self, parent: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.parent = parent.to_path_buf();
        self.suggested = self.folder.read(cx).value().to_string();
        self.suggest(window, cx);
    }

    /// The folder follows the address until the user writes another.
    fn suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if *self.folder.read(cx).value() != *self.suggested {
            return;
        }
        let folder = match name_in(&self.address.read(cx).value()) {
            Some(name) => self.parent.join(name),
            None => self.parent.clone(),
        };
        self.suggested = short_path(&folder, &self.home);
        let text = self.suggested.clone();
        self.folder.update(cx, |folder, cx| folder.set_value(text, window, cx));
    }

    fn on_input(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { .. } => self.submit(cx),
            InputEvent::Change => {
                self.problem = None;
                cx.notify();
            }
            _ => {}
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let address = self.address.read(cx).value().trim().to_owned();
        if self.is_running || address.is_empty() {
            return;
        }
        cx.notify();
        if let Err(error) = check_address(&address) {
            self.problem = Some(error.to_string().into());
            return;
        }
        let Some(folder) = long_path(&self.folder.read(cx).value(), &self.home) else {
            self.problem = Some("Escreva o caminho completo da pasta, desde / ou ~.".into());
            return;
        };
        (self.is_running, self.progress, self.problem) = (true, None, None);
        cx.emit(CloneFormEvent::Clone { address, folder, is_recent: self.is_recent });
    }

    pub fn advance(&mut self, progress: Progress, cx: &mut Context<Self>) {
        self.progress = Some(progress);
        cx.notify();
    }

    /// It stopped. Without a problem, it was the user who asked.
    pub fn stopped(&mut self, problem: Option<String>, cx: &mut Context<Self>) {
        self.is_running = false;
        self.problem = problem.map(Into::into);
        cx.notify();
    }

    fn render_progress(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let text = self.progress.as_ref().map_or_else(|| "Conectando".to_owned(), progress_text);
        let bar = ProgressBar::new("clone-progress").h(ui(4.)).accessibility_label("Clonando");
        let percent = self.progress.as_ref().and_then(|it| it.percent);
        v_flex()
            .gap(ui(6.))
            .child(match percent {
                Some(percent) => bar.value(f32::from(percent)),
                None => bar.loading(true),
            })
            .child(
                div()
                    .id("clone-stage")
                    .aria_label(text.clone())
                    .text_color(colors(cx).secondary)
                    .child(text)
                    .test_support(),
            )
    }
}

impl Render for CloneForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = colors(cx).editor;
        let is_running = self.is_running;
        let is_empty = self.address.read(cx).value().trim().is_empty();
        let address = Input::new(&self.address).id("clone-address").aria_label("Endereço");
        let folder = Input::new(&self.folder).id("clone-folder").aria_label("Pasta");
        let label = if is_running { "Clonando" } else { "Clonar" };
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(labeled("Endereço", address.bg(editor).disabled(is_running)))
            .child(folder_field(
                "Pasta",
                folder.bg(editor).disabled(is_running),
                is_running,
                cx.listener(|_, _, _, cx| cx.emit(CloneFormEvent::Browse)),
            ))
            .child(
                Checkbox::new("clone-recent")
                    .label("Só os commits mais recentes. Baixa menos e mostra menos história.")
                    .checked(self.is_recent)
                    .disabled(is_running)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.is_recent = *checked;
                        cx.notify();
                    })),
            )
            .children(is_running.then(|| self.render_progress(cx)))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(CloneFormEvent::Cancel)),
                Button::new("clone-submit")
                    .primary()
                    .label(label)
                    .accessibility_label(label)
                    .disabled(is_running || is_empty)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
