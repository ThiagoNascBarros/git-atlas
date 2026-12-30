//! The message of commits that are made again: of one, or of several that become a single one.

use gitatlas_core::vcs::git::{Message, RemakePlan, Replayed};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window,
    component::{
        Disableable as _,
        button::{Button, ButtonVariants as _},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        v_flex,
    },
};

use super::{
    forms::{footer, labeled, note, problem},
    rebase_form::commit_list,
};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageFormEvent {
    Save(Message),
    Close,
}

pub struct MessageForm {
    plan: RemakePlan,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<MessageFormEvent> for MessageForm {}

/// Nothing that was written is lost: the title is the one of the oldest, and the rest goes below.
fn joined(messages: &[Message]) -> Message {
    let Some((oldest, others)) = messages.split_last() else { return Message::default() };
    let has_bodies = messages.iter().any(|it| !it.body.is_empty());
    let mut parts = vec![oldest.body.clone()];
    parts.extend(others.iter().rev().map(|it| it.text().trim().to_owned()));
    parts.retain(|part| !part.is_empty());
    let body = parts.join(if has_bodies { "\n\n" } else { "\n" });
    Message { title: oldest.title.clone(), body }
}

/// What a push will need after commits that a server has are made again.
pub fn push_warning(sent: usize, commits: usize) -> Option<String> {
    let start = match (sent, commits) {
        (0, _) => return None,
        (_, 1) => "Este commit já foi enviado",
        _ => "Há commits aqui que já foram enviados",
    };
    Some(format!("{start}. Enviar de novo vai pedir para substituir a branch no remoto."))
}

/// What gets another hash.
pub fn remade(plan: &RemakePlan) -> String {
    let hash = plan.commits[0].short_hash();
    match plan.after {
        0 => format!("O commit {hash} é refeito, com um hash novo."),
        _ => format!("O commit {hash} e o que veio depois dele são refeitos, com hashes novos."),
    }
}

impl MessageForm {
    pub fn new(plan: RemakePlan, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message = joined(&plan.messages);
        let title = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Título do commit").default_value(message.title)
        });
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 10)
                .placeholder("Descrição")
                .default_value(message.body)
        });
        cx.subscribe_in(&title, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { secondary: true, .. } => this.submit(cx),
            InputEvent::PressEnter { .. } => this.body.update(cx, |it, cx| it.focus(window, cx)),
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&body, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                this.submit(cx);
            }
        })
        .detach();
        Self { plan, title, body, is_busy: false, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.title.update(cx, |title, cx| title.focus(window, cx));
    }

    /// What is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn has_title(&self, cx: &Context<Self>) -> bool {
        !self.title.read(cx).value().trim().is_empty()
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.is_busy || !self.has_title(cx) {
            return;
        }
        let message = Message {
            title: self.title.read(cx).value().trim().to_owned(),
            body: self.body.read(cx).value().trim().to_owned(),
        };
        if matches!(&self.plan.messages[..], [before] if *before == message) {
            return cx.emit(MessageFormEvent::Close);
        }
        self.is_busy = true;
        cx.emit(MessageFormEvent::Save(message));
        cx.notify();
    }
}

impl Render for MessageForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let plan = &self.plan;
        let is_join = plan.commits.len() > 1;
        let list = is_join.then(|| {
            // Who sent them is in the warning, for all of them.
            let commit = |it: &gitatlas_core::vcs::git::Commit| Replayed {
                commit: it.clone(),
                is_sent: false,
            };
            commit_list(&plan.commits.iter().map(commit).collect::<Vec<_>>(), cx)
        });
        let (name, about, button, busy) = match is_join {
            true => (
                "Título do commit novo",
                "O commit novo fica com a data e o autor do mais antigo.".to_owned(),
                "Juntar",
                "Juntando...",
            ),
            false => ("Título", remade(plan), "Salvar mensagem", "Salvando..."),
        };
        let warning = push_warning(plan.sent, plan.commits.len() + plan.after);
        v_flex()
            .gap(ui(12.))
            .children(list)
            .child(labeled(
                name,
                Input::new(&self.title).id("message-title").aria_label(name).bg(colors.editor),
            ))
            .child(labeled(
                "Descrição",
                Textarea::new(&self.body).aria_label("Descrição do commit").bg(colors.editor),
            ))
            .child(note(AppIcon::Info, colors.secondary, about))
            .children(warning.map(|text| note(AppIcon::Warning, colors.warning, text)))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(MessageFormEvent::Close)),
                Button::new("message-submit")
                    .primary()
                    .label(if self.is_busy { busy } else { button })
                    .accessibility_label(button)
                    .disabled(self.is_busy || !self.has_title(cx))
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joined_message_keeps_what_was_written() {
        let message = |title: &str, body: &str| Message { title: title.into(), body: body.into() };
        let titles = joined(&[message("três", ""), message("dois", ""), message("um", "")]);
        assert_eq!(titles, message("um", "dois\ntrês"));
        let bodies = joined(&[message("dois", "corpo 2"), message("um", "corpo 1")]);
        assert_eq!(bodies, message("um", "corpo 1\n\ndois\n\ncorpo 2"));
        assert_eq!(joined(&[message("um", "corpo")]), message("um", "corpo"));
    }

    #[test]
    fn tells_when_a_push_will_replace_the_branch() {
        assert_eq!(push_warning(0, 3), None);
        assert!(push_warning(1, 1).unwrap().starts_with("Este commit já foi enviado."));
        assert!(push_warning(1, 3).unwrap().starts_with("Há commits aqui"));
    }
}
