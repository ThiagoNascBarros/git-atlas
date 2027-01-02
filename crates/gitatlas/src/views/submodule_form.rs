//! Where a new submodule comes from, and where it goes.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::{engine::NewSubmodule, git::Submodule};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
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
pub enum SubmoduleFormEvent {
    Add(NewSubmodule),
    /// And stop what was being brought.
    Close,
}

pub struct SubmoduleForm {
    /// Where the others are.
    place: PathBuf,
    url: Entity<InputState>,
    path: Entity<InputState>,
    branch: Entity<InputState>,
    /// The user wrote it, so it does not follow the address any more.
    is_my_path: bool,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<SubmoduleFormEvent> for SubmoduleForm {}

impl SubmoduleForm {
    pub fn new(others: &[Submodule], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |text: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(text))
        };
        let url = input("https://github.com/exemplo/temas.git", cx);
        let path = input("vendor/temas", cx);
        let branch = input("A principal do outro repositório", cx);
        cx.subscribe_in(&url, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                if !this.is_my_path {
                    let path = this.suggested(cx);
                    this.path.update(cx, |it, cx| it.set_value(path, window, cx));
                }
                this.changed(cx);
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&path, |this, path, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                // It also comes when the form is who writes.
                this.is_my_path |= path.read(cx).value() != this.suggested(cx);
                this.changed(cx);
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&branch, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => this.changed(cx),
            _ => {}
        })
        .detach();
        let place = others.last().and_then(|it| it.path.parent()).unwrap_or(Path::new(""));
        Self {
            place: place.to_owned(),
            url,
            path,
            branch,
            is_my_path: false,
            is_busy: false,
            problem: None,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.url.focus_handle(cx).focus(window, cx);
    }

    /// It was not added: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        cx.notify();
    }

    fn suggested(&self, cx: &App) -> String {
        match name_of(&self.url.read(cx).value()) {
            "" => String::new(),
            name => self.place.join(name).to_string_lossy().into_owned(),
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let (url, path, branch) = (text(&self.url), text(&self.path), text(&self.branch));
        if url.is_empty() || path.is_empty() || self.is_busy {
            return;
        }
        self.is_busy = true;
        let branch = (!branch.is_empty()).then_some(branch);
        cx.emit(SubmoduleFormEvent::Add(NewSubmodule { url, path: path.into(), branch }));
        cx.notify();
    }
}

/// The end of an address, as in `temas`.
fn name_of(url: &str) -> &str {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url).trim_end_matches('/');
    url.rsplit(['/', ':']).next().unwrap_or_default()
}

impl Render for SubmoduleForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = colors(cx);
        let is_empty = |field: &Entity<InputState>| field.read(cx).value().trim().is_empty();
        let is_incomplete = is_empty(&self.url) || is_empty(&self.path);
        let field = |id: &'static str, name: &'static str, state: &Entity<InputState>| {
            let input = Input::new(state).id(id).aria_label(name).bg(palette.editor);
            labeled(name, input.disabled(self.is_busy))
        };
        let submit = if self.is_busy { "Adicionando..." } else { "Adicionar submódulo" };
        v_flex()
            .gap(ui(12.))
            .child(field("submodule-url", "Endereço", &self.url))
            .child(field("submodule-path", "Pasta no projeto", &self.path))
            .child(field("submodule-branch", "Branch", &self.branch))
            .child(
                div()
                    .text_color(palette.secondary)
                    .child("O submódulo e o .gitmodules ficam preparados para o próximo commit."),
            )
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(SubmoduleFormEvent::Close)),
                Button::new("submodule-submit")
                    .primary()
                    .label(submit)
                    .accessibility_label(submit)
                    .disabled(is_incomplete || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::name_of;

    #[test]
    fn the_folder_has_the_name_of_the_other_repository() {
        for url in [
            "https://github.com/exemplo/temas.git",
            "https://github.com/exemplo/temas/",
            "git@github.com:exemplo/temas.git",
            "servidor:temas.git",
            " ../temas ",
        ] {
            assert_eq!(name_of(url), "temas", "{url}");
        }
        assert_eq!(name_of(""), "");
    }
}
