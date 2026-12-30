//! What a rebase will do, before it starts.

use gitatlas_core::vcs::git::{RebasePlan, Replayed};
use gpui_kit::{
    App, Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div, px,
};

use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::forms::{footer_starting, note, problem},
};

/// More than this would push the buttons out of the window.
const TALLEST: f32 = 240.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseFormEvent {
    Rebase,
    /// Arrange the commits before.
    Arrange,
    Close,
}

pub struct RebaseForm {
    plan: RebasePlan,
    /// Where to, as the user knows it.
    onto: String,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<RebaseFormEvent> for RebaseForm {}

/// What a push will need after sent commits are made again.
pub fn sent_warning(sent: usize) -> Option<String> {
    let start = match sent {
        0 => return None,
        1 => "1 commit já foi enviado".to_owned(),
        sent => format!("{sent} commits já foram enviados"),
    };
    Some(format!(
        "{start}. Depois do rebase, enviar vai pedir para substituir a branch no remoto, e quem \
         baixou a antiga terá de se ajustar."
    ))
}

/// The commits of a merge stay, but not the merge.
pub fn merges_warning(merges: usize) -> Option<String> {
    let start = count(merges, "merge deixa", "merges deixam");
    (merges > 0).then(|| format!("{start} de existir: os commits ficam em uma linha só."))
}

/// What happens with the changes that no commit has.
pub fn waiting_changes(changed: usize) -> Option<String> {
    match changed {
        0 => None,
        1 => Some("A alteração local é guardada antes e devolvida no fim.".into()),
        _ => {
            Some(format!("As {changed} alterações locais são guardadas antes e devolvidas no fim."))
        }
    }
}

/// The commits that are made again, with a sign on the ones that are on a server.
pub fn commit_list(commits: &[Replayed], cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let rows = commits.iter().map(|Replayed { commit, is_sent }| {
        let sent = is_sent.then(|| {
            h_flex()
                .flex_none()
                .gap(ui(6.))
                .text_size(ui(12.))
                .text_color(colors.secondary)
                .child(Icon::new(AppIcon::Globe).size(ui(12.)))
                .child("já enviado")
        });
        let label = match is_sent {
            true => format!("{}, já enviado", commit.subject),
            false => commit.subject.clone(),
        };
        h_flex()
            .id(SharedString::from(commit.hash.clone()))
            .aria_label(label)
            .flex_none()
            .h(ui(28.))
            .px(ui(12.))
            .gap(ui(10.))
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(ui(12.))
                    .text_color(colors.secondary)
                    .child(commit.short_hash().to_owned()),
            )
            .child(div().flex_1().min_w_0().truncate().child(commit.subject.clone()))
            .children(sent)
            .test_support()
    });
    v_flex()
        .id("commits")
        .max_h(ui(TALLEST))
        .overflow_y_scroll()
        .py(ui(4.))
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor)
        .children(rows)
}

impl RebaseForm {
    pub fn new(plan: RebasePlan, onto: String) -> Self {
        Self { plan, onto, is_busy: false, problem: None }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.plan.is_useless() && !std::mem::replace(&mut self.is_busy, true) {
            cx.emit(RebaseFormEvent::Rebase);
            cx.notify();
        }
    }

    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn about(&self) -> String {
        let (branch, onto) = (self.plan.branch.as_deref().unwrap_or("HEAD"), &self.onto);
        match self.plan.commits.len() {
            _ if self.plan.is_useless() => {
                format!("{branch} já começa em {onto}. Não há nada para refazer.")
            }
            0 => format!("{branch} não tem commits que {onto} não tenha. Ela só avança até lá."),
            1 => format!("Este commit é refeito em cima de {onto}:"),
            number => format!("Estes {number} commits são refeitos em cima de {onto}, um por um:"),
        }
    }
}

impl Render for RebaseForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let (plan, is_useless) = (&self.plan, self.plan.is_useless());
        let has_list = !is_useless && !plan.commits.is_empty();
        let list = has_list.then(|| commit_list(&plan.commits, cx));
        let merges = merges_warning(plan.merges).filter(|_| !is_useless);
        let sent = sent_warning(plan.sent()).filter(|_| !is_useless);
        let warnings = [merges, sent].into_iter().flatten();
        let warnings: Vec<_> =
            warnings.map(|text| note(AppIcon::Warning, colors.warning, text)).collect();
        let changes = waiting_changes(plan.changed).filter(|_| !is_useless);
        v_flex()
            .gap(ui(12.))
            .child(div().child(self.about()))
            .children(list)
            .children(warnings)
            .children(changes.map(|text| note(AppIcon::Archive, colors.secondary, text)))
            .children(problem(self.problem.as_ref(), cx))
            .child(footer_starting(
                has_list.then(|| {
                    Button::new("rebase-arrange")
                        .ghost()
                        .icon(AppIcon::List)
                        .label("Rebase interativo")
                        .disabled(self.is_busy)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(RebaseFormEvent::Arrange)))
                }),
                "Cancelar",
                cx.listener(|_, _, _, cx| cx.emit(RebaseFormEvent::Close)),
                Button::new("rebase-submit")
                    .primary()
                    .label(if self.is_busy { "Rebaseando..." } else { "Rebasear" })
                    .accessibility_label("Rebasear")
                    .disabled(self.is_busy || is_useless)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}
