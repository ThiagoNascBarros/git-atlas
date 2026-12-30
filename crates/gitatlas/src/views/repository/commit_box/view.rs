//! How the commit box looks.

use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window,
    component::{
        Disableable as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, Textarea},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{BODY, CommitBox, Fields, TITLE};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::{avatar::avatar, widgets::icon_button},
};
use gitatlas_core::vcs::git::Person;

/// `5000` as `5.000`.
fn grouped(number: usize) -> String {
    match number {
        1000.. => format!("{}.{:03}", number / 1000, number % 1000),
        _ => number.to_string(),
    }
}

/// The name of a field and how much of its limit is taken, always in sight.
fn heading(
    name: &'static str,
    of: &'static str,
    count: usize,
    limit: usize,
    is_over: bool,
    cx: &gpui_kit::App,
) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let count_color = if is_over { colors.danger } else { colors.secondary };
    h_flex().text_size(ui(12.)).child(div().flex_1().font_semibold().child(name)).child(
        div()
            .id(of)
            .role(Role::Status)
            .aria_label(format!("{} de {} letras {of}", grouped(count), grouped(limit)))
            .text_color(count_color)
            .child(format!("{}/{}", grouped(count), grouped(limit)))
            .test_support(),
    )
}

/// What stops the commit, or what to know before it.
fn note(
    id: &'static str,
    icon: AppIcon,
    color: gpui_kit::Hsla,
    text: impl Into<SharedString>,
) -> AnyElement {
    let text = text.into();
    h_flex()
        .id(id)
        .role(Role::Status)
        .aria_label(text.clone())
        .items_start()
        .gap(ui(6.))
        .text_size(ui(12.))
        .child(Icon::new(icon).size(ui(16.)).text_color(color))
        .child(div().flex_1().min_w_0().child(text))
        .test_support()
        .into_any_element()
}

fn over_the_limit(count: usize, what: &str) -> String {
    let letters = if count == 1 { "letra" } else { "letras" };
    format!("Passou {count} {letters} do limite. Encurte {what} para confirmar.")
}

impl CommitBox {
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = if self.amend { "Corrigir commit" } else { "Novo commit" };
        h_flex()
            .gap(ui(4.))
            .child(div().min_w_0().truncate().font_semibold().child(title))
            .when(self.amend, |row| {
                row.child(
                    icon_button("stop-amend", AppIcon::Dismiss, "Voltar a um novo commit")
                        .icon_size(12.)
                        .on_click(cx.listener(|this, _, _, cx| this.set_amend(false, cx))),
                )
            })
            .child(div().flex_1())
            .child(self.render_tools(cx))
    }

    fn render_coauthor(
        &self,
        index: usize,
        person: &Person,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        h_flex()
            .id(("coauthor", index))
            .aria_label(format!("Coautor {}", person.name))
            .h(ui(26.))
            .pl(ui(4.))
            .pr(ui(2.))
            .gap(ui(6.))
            .rounded(px(4.))
            .bg(colors.hover)
            .child(avatar(&person.name, &person.email, 18., cx))
            .child(div().max_w(ui(140.)).truncate().child(person.name.clone()))
            .child(
                icon_button(
                    ("remove-coauthor", index),
                    AppIcon::Dismiss,
                    format!("Tirar {}", person.name),
                )
                .icon_size(12.)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.coauthors.remove(index);
                    cx.notify();
                })),
            )
            .test_support()
    }

    /// On the server, the old one stays, and the two histories go apart.
    fn render_amend_warning(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sent_to = self.status.upstream.as_ref().filter(|_| self.corrects_sent())?;
        let text =
            format!("Este commit já está em {sent_to}. Corrigir vai exigir um envio forçado.");
        Some(note("amend-warning", AppIcon::Warning, colors(cx).warning, text))
    }

    /// With a server, sending is the main one, and the other is for who has more commits to make.
    fn render_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = self.label();
        let shown = match (self.is_committing, self.amend) {
            (true, _) => label.clone(),
            (false, true) => "Corrigir".into(),
            (false, false) if self.is_halfway() => label.clone(),
            (false, false) => "Confirmar".into(),
        };
        let can_send = self.can_send();
        let can_commit = self.can_commit(cx);
        let button = |id, shown: String, label: String, keys: &str, send: bool| {
            Button::new(id)
                .h(ui(28.))
                .flex_1()
                .label(shown)
                .accessibility_label(label.clone())
                .tooltip(format!("{label} ({keys})"))
                .disabled(!can_commit)
                .on_click(cx.listener(move |this, _, _, cx| this.commit(send, cx)))
        };
        let verb = if self.amend { "Corrigir" } else { "Confirmar" };
        let send = can_send.then(|| {
            let shown = format!("{verb} e enviar");
            // The other one tells that it is working.
            let label =
                if self.is_committing { shown.clone() } else { format!("{label} e enviar") };
            button("commit-and-send", shown, label, "Ctrl+Shift+Enter", true).primary()
        });
        let commit = button("commit", shown, label, "Ctrl+Enter", false);
        let commit = if can_send { commit.outline() } else { commit.primary() };
        h_flex().w_full().gap(ui(8.)).child(commit).children(send)
    }
}

impl Render for CommitBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Fields { title, body } = self.fields(window, cx);
        let (title, body) = (title.clone(), body.clone());
        let message = self.message(cx);
        let count = message.title.chars().count();
        let body_count = message.body.chars().count();
        let (over_title, over_body) = self.excess(&message);
        let colors = colors(cx);
        let danger = colors.danger;
        let coauthors: Vec<_> = self
            .coauthors
            .iter()
            .enumerate()
            .map(|(index, person)| self.render_coauthor(index, person, cx))
            .collect();
        let missing = self.missing(cx);
        let missing =
            missing.map(|text| note("commit-missing", AppIcon::Info, colors.secondary, text));
        v_flex()
            .id("commit-box")
            .flex_none()
            .p(ui(12.))
            .gap(ui(10.))
            .border_t_1()
            .border_color(colors.border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.key == "enter" && key.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    this.commit(key.modifiers.shift, cx);
                }
            }))
            .child(self.render_header(cx))
            .child(
                v_flex()
                    .gap(ui(4.))
                    .child(heading("Título", "no título", count, TITLE, over_title > 0, cx))
                    .child(
                        h_flex().gap(ui(6.)).child(self.render_types(cx)).child(
                            div().flex_1().min_w_0().child(
                                Input::new(&title)
                                    .id("commit-title")
                                    .aria_label("Título do commit")
                                    .h(ui(28.))
                                    .bg(colors.editor)
                                    .when(over_title > 0, |input| input.border_color(danger)),
                            ),
                        ),
                    )
                    .when(over_title > 0, |it| {
                        let text = over_the_limit(over_title, "o título");
                        let move_excess = "Passar o resto para a descrição";
                        it.child(note("title-over", AppIcon::Error, danger, text)).child(
                            h_flex().child(
                                Button::new("move-excess")
                                    .outline()
                                    .h(ui(26.))
                                    .label(move_excess)
                                    .accessibility_label(move_excess)
                                    .on_click(cx.listener(|this, _, _, cx| this.move_excess(cx))),
                            ),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap(ui(4.))
                    .child(heading(
                        "Descrição (opcional)",
                        "na descrição",
                        body_count,
                        BODY,
                        over_body > 0,
                        cx,
                    ))
                    .child(
                        Textarea::new(&body)
                            .aria_label("Descrição do commit")
                            .bg(colors.editor)
                            .when(over_body > 0, |input| input.border_color(danger)),
                    )
                    .when(over_body > 0, |it| {
                        let text = over_the_limit(over_body, "a descrição");
                        it.child(note("body-over", AppIcon::Error, danger, text))
                    }),
            )
            .when(!coauthors.is_empty(), |it| {
                it.child(h_flex().flex_wrap().gap(ui(6.)).children(coauthors))
            })
            .children(self.render_amend_warning(cx))
            .children(missing)
            .child(self.render_buttons(cx))
    }
}
