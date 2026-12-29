//! How to join a branch with another, with what is going to happen in sight.

use gitatlas_core::vcs::{engine::MergeWay, git::MergePreview};
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        Disableable as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
};

use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::{
        forms::{Way, footer, problem, ways},
        switch_form::file_list,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeFormEvent {
    Merge(MergeWay),
    Close,
}

pub struct MergeForm {
    from: String,
    into: String,
    /// `into` is not the branch that is checked out.
    is_elsewhere: bool,
    preview: MergePreview,
    way: MergeWay,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<MergeFormEvent> for MergeForm {}

impl MergeForm {
    pub fn new(from: String, into: String, is_elsewhere: bool, preview: MergePreview) -> Self {
        let way = MergeWay::Commit;
        Self { from, into, is_elsewhere, preview, way, is_busy: false, problem: None }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.is_busy, true) {
            cx.emit(MergeFormEvent::Merge(self.way));
            cx.notify();
        }
    }

    /// Nothing changed.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    /// What the files will be like.
    fn forecast(&self) -> (AppIcon, String) {
        match &self.preview.conflicts {
            None => (
                AppIcon::Info,
                "Este Git não sabe prever conflitos. A partir do 2.38, eles aparecem aqui.".into(),
            ),
            Some(files) if files.is_empty() => {
                let commits = match self.preview.incoming {
                    1 => "1 commit entra".to_owned(),
                    number => format!("{number} commits entram"),
                };
                (AppIcon::Checkmark, format!("Sem conflitos: {commits} em {}", self.into))
            }
            Some(files) => {
                let verb = if files.len() == 1 { "vai" } else { "vão" };
                let files = count(files.len(), "arquivo", "arquivos");
                (AppIcon::Warning, format!("{files} {verb} ter conflito"))
            }
        }
    }

    fn render_forecast(&self, cx: &App) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let (icon, text) = self.forecast();
        let (tint, color) = match icon {
            AppIcon::Warning => (colors.warning, colors.warning),
            AppIcon::Checkmark => (colors.success, colors.text),
            _ => (colors.info, colors.text),
        };
        h_flex()
            .id("merge-forecast")
            .role(Role::Status)
            .aria_label(text.clone())
            .items_start()
            .gap(ui(8.))
            .child(Icon::new(icon).flex_none().mt(ui(3.)).size(ui(16.)).text_color(tint))
            .child(div().flex_1().min_w_0().font_semibold().text_color(color).child(text))
            .test_support()
    }

    fn render_ways(&self, cx: &mut Context<Self>) -> AnyElement {
        let Self { from, into, preview, .. } = self;
        let mut commit = Way::new(
            MergeWay::Commit,
            "Criar um commit de merge",
            "Mantém a história das duas branches.",
        );
        if preview.has_conflicts() {
            commit.about = "Para nos conflitos, e você os resolve antes de concluir.".into();
        }
        let mut squash = Way::new(
            MergeWay::Squash,
            "Juntar em um commit só",
            match preview.incoming {
                1 => format!("O commit entra sem ligação com {from}."),
                number => format!("Os {number} commits viram um, sem ligação com {from}."),
            },
        );
        if preview.has_conflicts() {
            squash.is_disabled = true;
            squash.about =
                "Indisponível: com conflitos, só dá para criar um commit de merge.".into();
        }
        let mut forward = Way::new(
            MergeWay::OnlyForward,
            "Só avançar",
            format!("{into} vai até o último commit de {from}, sem criar outro."),
        );
        if !preview.can_forward() {
            forward.is_disabled = true;
            forward.about = "Indisponível: as duas branches têm commits próprios.".into();
        }
        ways("Como mesclar", vec![commit, squash, forward], self.way, cx, |this, way, _| {
            this.way = way;
        })
    }
}

impl Render for MergeForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let files = self.preview.conflicts.as_ref().filter(|files| !files.is_empty());
        let goes = self.is_elsewhere && self.way != MergeWay::OnlyForward;
        let goes = goes.then(|| {
            let text = format!("O GitAtlas muda para {} antes de mesclar.", self.into);
            div().text_color(colors(cx).secondary).child(text)
        });
        let label = if self.is_busy { "Mesclando..." } else { "Mesclar" };
        v_flex()
            .gap(ui(12.))
            .child(self.render_forecast(cx))
            .children(files.map(|files| file_list(files, cx)))
            .child(self.render_ways(cx))
            .children(goes)
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(MergeFormEvent::Close)),
                Button::new("merge-submit")
                    .primary()
                    .label(label)
                    .accessibility_label(label)
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_is_going_to_happen() {
        let forecast = |incoming, conflicts: Option<Vec<&str>>| {
            let conflicts = conflicts.map(|files| files.into_iter().map(Into::into).collect());
            let preview = MergePreview { own: 1, incoming, conflicts };
            MergeForm::new("x".into(), "main".into(), false, preview).forecast().1
        };
        assert_eq!(forecast(1, Some(vec![])), "Sem conflitos: 1 commit entra em main");
        assert_eq!(forecast(3, Some(vec![])), "Sem conflitos: 3 commits entram em main");
        assert_eq!(forecast(3, Some(vec!["a"])), "1 arquivo vai ter conflito");
        assert_eq!(forecast(3, Some(vec!["a", "b"])), "2 arquivos vão ter conflito");
        assert!(forecast(3, None).starts_with("Este Git não sabe"));
    }
}
