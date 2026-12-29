//! What the server loses with a forced push, before it happens.

use gitatlas_core::vcs::git::{Commit, OnlyThere};
use gpui_kit::{
    Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    theme::{colors, ui},
    views::avatar::avatar,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForcePushEvent {
    Cancel,
    Force,
}

pub struct ForcePushView {
    branch: String,
    /// As in `origin/main`.
    there: String,
    lost: OnlyThere,
}

impl EventEmitter<ForcePushEvent> for ForcePushView {}

impl ForcePushView {
    pub fn new(branch: String, there: String, lost: OnlyThere) -> Self {
        Self { branch, there, lost }
    }

    fn render_commit(commit: &Commit, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .id(("lost", usize::from_str_radix(commit.short_hash(), 16).unwrap_or_default()))
            .aria_label(format!("{}, de {}", commit.subject, commit.author))
            .gap(ui(8.))
            .child(avatar(&commit.author, &commit.email, 20., cx))
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(ui(12.))
                    .text_color(colors(cx).secondary)
                    .child(commit.short_hash().to_owned()),
            )
            .child(div().min_w_0().truncate().child(commit.subject.clone()))
            .test_support()
    }
}

impl Render for ForcePushView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let there = &self.there;
        let text = match self.lost.count {
            1 => format!("1 commit sai do {there}. Quem já o puxou vai precisar ajustar a cópia."),
            count => format!(
                "{count} commits saem do {there}. Quem já os puxou vai precisar ajustar a cópia."
            ),
        };
        let others = self.lost.count.saturating_sub(self.lost.commits.len());
        let commits: Vec<_> =
            self.lost.commits.iter().map(|it| Self::render_commit(it, cx)).collect();
        v_flex()
            .gap(ui(14.))
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(text)
            .when(!commits.is_empty(), |it| {
                it.child(
                    v_flex()
                        .p(ui(12.))
                        .gap(ui(8.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.panel)
                        .children(commits)
                        .when(others > 0, |it| {
                            it.child(
                                div()
                                    .text_color(colors.secondary)
                                    .child(format!("e mais {others}")),
                            )
                        }),
                )
            })
            .child(
                div()
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .child("Se alguém enviar algo novo antes, o envio é recusado."),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(ui(8.))
                    .child(
                        Button::new("keep-server")
                            .ghost()
                            .label("Cancelar")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ForcePushEvent::Cancel))),
                    )
                    .child(
                        Button::new("force-push")
                            .danger()
                            .label("Forçar envio")
                            .accessibility_label(format!("Forçar envio de {}", self.branch))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ForcePushEvent::Force))),
                    ),
            )
    }
}
