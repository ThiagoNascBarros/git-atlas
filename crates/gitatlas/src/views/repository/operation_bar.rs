//! The strip over the panels while there is something to finish.

use gitatlas_core::vcs::git::{Operation, OperationKind, Status};
use gpui_kit::{
    Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        Disableable as _, Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    Conflicts,
    /// Nothing is left to solve.
    Ready,
    /// It only waits for someone.
    Paused,
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map(|it| it.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// What comes in and where to, as far as Git tells.
fn about(operation: &Operation, branch: Option<&str>) -> String {
    let about = operation.about.clone().unwrap_or_default();
    match (operation.kind, branch) {
        (OperationKind::Merge, Some(branch)) if about.is_empty() => format!("em {branch}"),
        (OperationKind::Merge, Some(branch)) => format!("{about} em {branch}"),
        _ => about,
    }
}

fn joined(parts: &[String]) -> String {
    let parts: Vec<_> = parts.iter().filter(|it| !it.is_empty()).map(String::as_str).collect();
    parts.join(" · ")
}

/// The title and what comes after it.
fn texts(status: &Status, mood: Mood) -> (String, String) {
    let files = match status.conflicts.len() {
        0 => String::new(),
        waiting => count(waiting, "arquivo em conflito", "arquivos em conflito"),
    };
    let Some(operation) = &status.operation else {
        let title = if files.is_empty() { "Conflitos resolvidos" } else { "Conflitos" };
        return (title.to_owned(), files);
    };
    let name = capital(operation.kind.name());
    let about = about(operation, status.branch.as_deref());
    match (operation.kind, mood) {
        (OperationKind::Rebase { step, total }, Mood::Conflicts) => {
            (format!("{name} parado no passo {step} de {total}"), joined(&[about, files]))
        }
        (OperationKind::Rebase { step, total }, Mood::Ready) => {
            ("Conflitos resolvidos".into(), joined(&[format!("{name} no passo {step} de {total}")]))
        }
        (OperationKind::Rebase { step, total }, Mood::Paused) => {
            let title = if about.is_empty() { "parado" } else { "parado para editar" };
            (format!("{name} {title}"), joined(&[format!("Passo {step} de {total}"), about]))
        }
        (_, Mood::Conflicts) => (format!("{name} parado"), joined(&[about, files])),
        (_, Mood::Ready) => ("Conflitos resolvidos".into(), format!("{name} de {about}")),
        (_, Mood::Paused) => (format!("{name} parado"), "Há outros commits para trazer".into()),
    }
}

impl RepositoryView {
    pub(super) fn render_operation_bar(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let status = &self.status;
        let operation = status.operation.as_ref();
        if operation.is_none() && status.conflicts.is_empty() && !self.shows_conflicts {
            return None;
        }
        let mood = match operation {
            _ if !status.conflicts.is_empty() => Mood::Conflicts,
            Some(operation) if operation.is_paused => Mood::Paused,
            _ => Mood::Ready,
        };
        let colors = colors(cx);
        let (icon, color): (_, Hsla) = match mood {
            Mood::Conflicts => (AppIcon::Warning, colors.conflict),
            Mood::Ready => (AppIcon::Checkmark, colors.success),
            Mood::Paused => (AppIcon::Pause, colors.info),
        };
        let (title, about) = texts(status, mood);
        let label = match about.is_empty() {
            true => title.clone(),
            false => format!("{title}: {about}"),
        };
        let is_disabled = self.is_working || self.read_only.is_some();
        let button = |id, label: String, event: RepositoryEvent| {
            let on_click = cx.listener(move |_, _, _, cx| cx.emit(event.clone()));
            Button::new(id)
                .small()
                .label(label.clone())
                .accessibility_label(label)
                .on_click(on_click)
        };
        let leave = self.shows_conflicts.then(|| {
            button("leave-conflicts", "Histórico".into(), RepositoryEvent::LeaveConflicts)
                .ghost()
                .icon(Icon::new(AppIcon::ArrowLeft))
                .accessibility_label("Voltar ao histórico")
        });
        let resolve = (!self.shows_conflicts && mood == Mood::Conflicts).then(|| {
            button("resolve-conflicts", "Resolver conflitos".into(), RepositoryEvent::Resolve)
                .map(|it| if operation.is_none() { it.primary() } else { it.outline() })
        });
        let others = operation.map(|operation| {
            let name = operation.kind.name();
            let go_on = match operation.kind {
                OperationKind::Merge => format!("Concluir {name}"),
                _ => "Continuar".to_owned(),
            };
            let abort =
                button("abort-operation", format!("Abortar {name}"), RepositoryEvent::Abort);
            let can_skip = operation.kind.has_steps() && mood != Mood::Paused;
            let skip = can_skip.then(|| {
                button("skip-step", "Pular commit".into(), RepositoryEvent::Skip)
                    .outline()
                    .disabled(is_disabled)
                    .tooltip("Deixa este commit de fora e segue com os próximos")
            });
            // The box of the commit has a button with the same text.
            let what = operation.about.as_ref().map(|it| format!(" de {it}")).unwrap_or_default();
            let label = format!("{go_on}{what}");
            let go_on = button("continue-operation", go_on, RepositoryEvent::Continue)
                .primary()
                .accessibility_label(label)
                .disabled(is_disabled || mood == Mood::Conflicts);
            (abort.outline().disabled(is_disabled), skip, go_on)
        });
        let (abort, skip, go_on) = match others {
            Some((abort, skip, go_on)) => (Some(abort), skip, Some(go_on)),
            None => (None, None, None),
        };
        Some(
            h_flex()
                .flex_none()
                .h(ui(46.))
                .px(ui(12.))
                .gap(ui(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(color)
                .bg(colors.panel)
                .children(leave)
                .child(Icon::new(icon).flex_none().size(ui(16.)).text_color(color))
                .child(
                    h_flex()
                        .id("operation")
                        .role(Role::Status)
                        .aria_label(label)
                        .flex_1()
                        .min_w_0()
                        .gap(ui(8.))
                        .child(div().flex_none().font_semibold().child(title))
                        .child(div().truncate().text_color(colors.secondary).child(about))
                        .test_support(),
                )
                .children(abort)
                .children(skip)
                .children(resolve)
                .children(go_on),
        )
    }
}
