//! The question before something is deleted, or leaves the branch.

use gpui_kit::{
    Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex, v_flex,
    },
    div, px,
};

use crate::{
    theme::{colors, ui},
    views::forms::{footer, problem},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteFormEvent {
    /// `also_there` is on the server too.
    Delete {
        also_there: bool,
    },
    Close,
}

pub struct DeleteForm {
    about: SharedString,
    /// The question about the server, when it is there too.
    server: Option<SharedString>,
    submit: SharedString,
    busy: SharedString,
    /// The commits that it is about: the hash and the title of each.
    commits: Vec<(SharedString, SharedString)>,
    also_there: bool,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<DeleteFormEvent> for DeleteForm {}

impl DeleteForm {
    pub fn new(
        about: impl Into<SharedString>,
        server: Option<SharedString>,
        submit: impl Into<SharedString>,
    ) -> Self {
        Self {
            about: about.into(),
            server,
            submit: submit.into(),
            busy: "Excluindo...".into(),
            commits: Vec::new(),
            also_there: false,
            is_busy: false,
            problem: None,
        }
    }

    pub fn while_busy(self, text: &'static str) -> Self {
        Self { busy: text.into(), ..self }
    }

    pub fn about_commits(self, commits: Vec<(String, String)>) -> Self {
        let commits = commits.into_iter().map(|(hash, title)| (hash.into(), title.into()));
        Self { commits: commits.collect(), ..self }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.is_busy, true) {
            cx.emit(DeleteFormEvent::Delete { also_there: self.also_there });
            cx.notify();
        }
    }

    /// It is still there.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }
}

impl DeleteForm {
    fn render_commits(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let mono = cx.theme().mono_font_family.clone();
        let commits = self.commits.iter().enumerate().map(|(at, (hash, title))| {
            h_flex()
                .id(("leaving", at))
                .role(Role::ListItem)
                .aria_label(title.clone())
                .gap(ui(8.))
                .child(
                    div()
                        .flex_none()
                        .font_family(mono.clone())
                        .text_color(colors.secondary)
                        .child(hash.clone()),
                )
                .child(div().min_w_0().truncate().child(title.clone()))
                .test_support()
        });
        v_flex()
            .gap(ui(6.))
            .p(ui(10.))
            .rounded(px(6.))
            .bg(colors.window)
            .text_size(ui(12.))
            .children(commits.collect::<Vec<_>>())
    }
}

impl Render for DeleteForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if self.is_busy { self.busy.clone() } else { self.submit.clone() };
        let server = self.server.clone().map(|label| {
            Checkbox::new("also-there").label(label).checked(self.also_there).on_click(cx.listener(
                |this, checked: &bool, _, cx| {
                    this.also_there = *checked;
                    cx.notify();
                },
            ))
        });
        v_flex()
            .gap(ui(12.))
            .child(div().child(self.about.clone()))
            .children((!self.commits.is_empty()).then(|| self.render_commits(cx)))
            .children(server)
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(DeleteFormEvent::Close)),
                Button::new("delete-submit")
                    .danger()
                    .label(label.clone())
                    .accessibility_label(label)
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
