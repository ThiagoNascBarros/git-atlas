//! A new branch, or another name for one.

use gitatlas_core::vcs::git::References;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window,
    component::{
        Disableable as _, IndexPath,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
        select::{SearchableVec, Select, SelectState},
        v_flex,
    },
    prelude::FluentBuilder as _,
};

use crate::{
    theme::{colors, ui},
    views::{
        forms::{footer, labeled, problem},
        repository::menu::Origin,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchFormEvent {
    Create {
        name: String,
        /// What it comes from, as Git knows it.
        from: Option<String>,
        switch: bool,
    },
    Close,
}

type Origins = SearchableVec<SharedString>;

pub struct BranchForm {
    name: Entity<InputState>,
    /// Everything a branch can come from. Empty before the first commit.
    origins: Vec<Origin>,
    chosen: Entity<SelectState<Origins>>,
    switch: bool,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<BranchFormEvent> for BranchForm {}

/// What a branch can come from, and which one of them it is when nobody chose.
fn origins(references: &References, chosen: Option<Origin>) -> (Vec<Origin>, usize) {
    let origin =
        |kind: &str, name: String| Origin { revision: format!("refs/{kind}/{name}"), name };
    let local = references.local.iter().map(|it| origin("heads", it.name.clone()));
    let remote = references.remote.iter().map(|it| origin("remotes", it.full_name()));
    let tags = references.tags.iter().map(|it| origin("tags", it.name.clone()));
    let mut origins: Vec<_> = local.chain(remote).chain(tags).collect();
    let current = || {
        let current = references.current().map(|it| origin("heads", it.name.clone()));
        let head = references.head.as_ref();
        let head = head.map(|hash| Origin {
            revision: hash.clone(),
            name: format!("commit {}", hash.get(..7).unwrap_or(hash)),
        });
        current.or(head)
    };
    let Some(chosen) = chosen.or_else(current) else { return (origins, 0) };
    let at = origins.iter().position(|it| *it == chosen).unwrap_or_else(|| {
        origins.insert(0, chosen);
        0
    });
    (origins, at)
}

impl BranchForm {
    pub fn new(
        references: &References,
        from: Option<Origin>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("feature/minha-branch"));
        cx.subscribe(&name, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let (origins, at) = match references.head {
            Some(_) => origins(references, from),
            None => (Vec::new(), 0),
        };
        let names: Vec<_> = origins.iter().map(|it| SharedString::from(it.name.clone())).collect();
        let chosen = cx.new(|cx| {
            let at = Some(IndexPath::default().row(at));
            SelectState::new(SearchableVec::new(names), at, window, cx).searchable(true)
        });
        Self { name, origins, chosen, switch: true, is_busy: false, problem: None }
    }

    /// Where the keyboard goes when it opens.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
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
        let chosen = self.chosen.read(cx).selected_value();
        let from = self.origins.iter().find(|it| chosen.is_some_and(|name| *name == it.name));
        self.is_busy = true;
        cx.emit(BranchFormEvent::Create {
            name,
            from: from.map(|it| it.revision.clone()),
            switch: self.switch || self.origins.is_empty(),
        });
        cx.notify();
    }
}

impl Render for BranchForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = colors(cx).editor;
        let is_empty = self.name.read(cx).value().trim().is_empty();
        let has_origins = !self.origins.is_empty();
        v_flex()
            .gap(ui(12.))
            .child(labeled(
                "Nome da branch",
                Input::new(&self.name).id("branch-name").aria_label("Nome da branch").bg(editor),
            ))
            .when(has_origins, |form| {
                form.child(labeled(
                    "Parte de",
                    Select::new(&self.chosen)
                        .id("branch-origin")
                        .accessibility_label("Parte de")
                        .search_placeholder("Procurar"),
                ))
                .child(
                    Checkbox::new("switch-to-branch")
                        .label("Mudar para ela")
                        .checked(self.switch)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.switch = *checked;
                            cx.notify();
                        })),
                )
            })
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(BranchFormEvent::Close)),
                Button::new("branch-submit")
                    .primary()
                    .label("Criar branch")
                    .accessibility_label("Criar branch")
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameFormEvent {
    Rename(String),
    Close,
}

pub struct RenameForm {
    name: Entity<InputState>,
    before: String,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<RenameFormEvent> for RenameForm {}

impl RenameForm {
    pub fn new(before: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(before.clone()));
        cx.subscribe(&name, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        Self { name, before, is_busy: false, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    /// It has the same name as before: what is written stays, to try again.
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
        if name == self.before {
            return cx.emit(RenameFormEvent::Close);
        }
        self.is_busy = true;
        cx.emit(RenameFormEvent::Rename(name));
        cx.notify();
    }
}

impl Render for RenameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_empty = self.name.read(cx).value().trim().is_empty();
        v_flex()
            .gap(ui(12.))
            .child(
                Input::new(&self.name)
                    .id("branch-new-name")
                    .aria_label("Novo nome da branch")
                    .bg(colors(cx).editor),
            )
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(RenameFormEvent::Close)),
                Button::new("rename-submit")
                    .primary()
                    .label("Renomear")
                    .accessibility_label("Renomear branch")
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{LocalBranch, RemoteBranch};

    use super::*;

    #[test]
    fn starts_from_what_is_checked_out_or_from_what_was_clicked() {
        let local = |name: &str, is_current| LocalBranch {
            name: name.into(),
            is_current,
            ..LocalBranch::default()
        };
        let mut references = References {
            local: vec![local("develop", false), local("main", true)],
            remote: vec![RemoteBranch {
                remote: "origin".into(),
                name: "x".into(),
                hash: "a".into(),
            }],
            head: Some("0123456789".into()),
            ..References::default()
        };
        let revision = |references: &References, from| {
            let (origins, at) = origins(references, from);
            origins[at].revision.clone()
        };
        assert_eq!(revision(&references, None), "refs/heads/main");
        let commit = Origin { revision: "abc".into(), name: "commit abc".into() };
        assert_eq!(revision(&references, Some(commit)), "abc");
        let clicked = Origin { revision: "refs/remotes/origin/x".into(), name: "origin/x".into() };
        assert_eq!(revision(&references, Some(clicked)), "refs/remotes/origin/x");
        // Out of any branch.
        references.local[1].is_current = false;
        assert_eq!(revision(&references, None), "0123456789");
    }
}
