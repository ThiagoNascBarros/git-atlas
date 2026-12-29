//! Finishing what Git Flow started, with each step in sight.

use std::path::PathBuf;

use gitatlas_core::vcs::git::FinishPlan;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        Disableable as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex, v_flex,
    },
    div, px,
};

use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::{
        forms::{footer, problem},
        switch_form::file_list,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishFormEvent {
    Finish { delete: bool, send: bool },
    Close,
}

pub struct FinishForm {
    plan: FinishPlan,
    /// The server that has the branch too.
    there: Option<String>,
    /// Where all of it can go.
    remote: Option<String>,
    delete: bool,
    send: bool,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<FinishFormEvent> for FinishForm {}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    icon: AppIcon,
    name: String,
    about: String,
}

fn steps(plan: &FinishPlan) -> Vec<Step> {
    let mut steps = Vec::new();
    for (index, receiver) in plan.receivers.iter().enumerate() {
        let name = &receiver.name;
        let is_back = index > 0;
        let about = match receiver.follows() {
            Some(there) => format!("com o que já está em {there}"),
            None if is_back => String::new(),
            None => "um commit de merge".to_owned(),
        };
        let verb = if is_back { "Mesclar de volta em" } else { "Mesclar em" };
        steps.push(Step { icon: AppIcon::Merge, name: format!("{verb} {name}"), about });
        if let Some(tag) = plan.tag.as_ref().filter(|_| !is_back) {
            let (name, about) = (format!("Criar a tag {tag}"), format!("em {name}"));
            steps.push(Step { icon: AppIcon::Tag, name, about });
        }
    }
    steps
}

/// What would go to the server.
fn sent(plan: &FinishPlan) -> String {
    let mut names: Vec<_> = plan.receivers.iter().map(|it| it.name.as_str()).collect();
    names.extend(plan.tag.as_ref().map(|_| "a tag"));
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, others)) => format!("{} e {last}", others.join(", ")),
        None => String::new(),
    }
}

impl FinishForm {
    pub fn new(plan: FinishPlan, there: Option<String>, remote: Option<String>) -> Self {
        Self { plan, there, remote, delete: true, send: false, is_busy: false, problem: None }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.is_busy, true) {
            let Self { delete, send, .. } = *self;
            cx.emit(FinishFormEvent::Finish { delete, send });
            cx.notify();
        }
    }

    /// Nothing changed.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    /// The branch that receives it last, and the files that will need someone.
    fn conflicts(&self) -> Option<(&str, &[PathBuf])> {
        let last = self.plan.receivers.last()?;
        let files = last.conflicts.as_ref().filter(|files| !files.is_empty())?;
        Some((&last.name, files))
    }

    fn render_steps(&self, cx: &App) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let steps = steps(&self.plan).into_iter().enumerate().map(|(index, step)| {
            h_flex()
                .id(("step", index))
                .role(Role::ListItem)
                .aria_label(step.name.clone())
                .px(ui(12.))
                .h(ui(30.))
                .gap(ui(8.))
                .child(Icon::new(step.icon).flex_none().size(ui(16.)).text_color(colors.secondary))
                .child(div().flex_none().max_w_full().truncate().child(step.name))
                .child(div().min_w_0().truncate().text_color(colors.secondary).child(step.about))
                .test_support()
        });
        v_flex()
            .id("steps")
            .role(Role::List)
            .aria_label("O que vai acontecer")
            .py(ui(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor)
            .children(steps)
    }

    fn render_conflicts(&self, cx: &App) -> Option<AnyElement> {
        let (name, files) = self.conflicts()?;
        let warning = colors(cx).warning;
        let verb = if files.len() == 1 { "vai" } else { "vão" };
        let files_text = count(files.len(), "arquivo", "arquivos");
        let text = format!(
            "{files_text} {verb} ter conflito em {name}. O GitAtlas para ali, e você resolve antes \
             de concluir o merge."
        );
        let about = h_flex()
            .id("finish-forecast")
            .role(Role::Status)
            .aria_label(text.clone())
            .items_start()
            .gap(ui(8.))
            .child(
                Icon::new(AppIcon::Warning)
                    .flex_none()
                    .mt(ui(3.))
                    .size(ui(16.))
                    .text_color(warning),
            )
            .child(div().flex_1().min_w_0().font_semibold().text_color(warning).child(text))
            .test_support();
        Some(v_flex().gap(ui(8.)).child(about).child(file_list(files, cx)).into_any_element())
    }
}

impl Render for FinishForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let delete = match &self.there {
            Some(remote) => format!("Excluir a branch no fim. No {remote} ela continua."),
            None => "Excluir a branch no fim".to_owned(),
        };
        let send = self.remote.as_ref().map(|remote| {
            Checkbox::new("send-flow")
                .label(format!("Enviar {} para {remote}", sent(&self.plan)))
                .checked(self.send)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.send = *checked;
                    cx.notify();
                }))
        });
        let label = match self.is_busy {
            true => "Concluindo...".to_owned(),
            false => format!("Concluir {}", self.plan.kind.name()),
        };
        v_flex()
            .gap(ui(12.))
            .child(self.render_steps(cx))
            .children(self.render_conflicts(cx))
            .child(Checkbox::new("delete-finished").label(delete).checked(self.delete).on_click(
                cx.listener(|this, checked: &bool, _, cx| {
                    this.delete = *checked;
                    cx.notify();
                }),
            ))
            .children(send)
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(FinishFormEvent::Close)),
                Button::new("finish-submit")
                    .primary()
                    .label(label.clone())
                    .accessibility_label(label)
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
