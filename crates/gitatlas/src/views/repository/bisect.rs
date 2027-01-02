//! The bar over the graph while someone looks for the commit that brought an error.

use gitatlas_core::vcs::git::{Bisect, BisectStage, Mark};
use gpui_kit::{
    AnyElement, Context, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledText, TestSupportExt as _,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{
    RepositoryEvent, RepositoryView,
    menu::{BisectStep, Request},
};
use crate::{
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
};

/// What stands out, and the rest.
fn text(bisect: &Bisect) -> [String; 2] {
    let ask = format!("O erro aparece em {}?", &bisect.head[..7]);
    match &bisect.stage {
        BisectStage::Choosing => match (bisect.has(Mark::Bad), bisect.has(Mark::Good)) {
            (false, false) => [ask, "Marque também, no grafo, um commit de antes do erro.".into()],
            (false, true) => [
                "Falta um commit que já tem o erro.".into(),
                "Marque no grafo com o botão direito.".into(),
            ],
            _ => [
                "Falta um commit em que ainda funcionava.".into(),
                "Marque no grafo com o botão direito.".into(),
            ],
        },
        BisectStage::Testing { tests: 0, .. } => [ask, "Este é o último teste.".into()],
        BisectStage::Testing { commits, tests } => {
            let verb = if *commits == 1 { "Falta" } else { "Faltam" };
            let commits = count(*commits, "commit", "commits");
            [ask, format!("{verb} {commits}, cerca de {}.", count(*tests, "teste", "testes"))]
        }
        BisectStage::Found(commit) => [
            format!("{} trouxe o erro.", commit.short_hash()),
            format!("{}, de {}.", commit.subject, commit.author),
        ],
        BisectStage::Unsure(commits) => [
            format!("O erro veio de um destes {commits} commits:"),
            "os pulados não deixam saber qual.".into(),
        ],
    }
}

impl RepositoryView {
    /// The graph and the commit on the right say how the search is.
    pub(super) fn bisect_changed(&mut self, cx: &mut Context<Self>) {
        let bisect = self.status.bisect.clone();
        let tested = bisect.as_ref().filter(|it| matches!(it.stage, BisectStage::Testing { .. }));
        let tested = tested.map(|it| it.head.clone());
        self.details.update(cx, |it, cx| it.set_tested(tested, cx));
        let references = self.references.read(cx).references().clone();
        let seen = self.seen.clone();
        self.history.update(cx, |it, cx| {
            it.set_references(&references, seen, bisect.as_ref(), cx);
        });
    }

    pub(super) fn render_bisect(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bisect = self.status.bisect.as_ref()?;
        let colors = colors(cx);
        let [strong, rest] = text(bisect);
        let marked = 0..strong.len();
        let text = format!("{strong} {rest}");
        let strong =
            HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let is_found = bisect.found().is_some();
        let is_over = is_found || matches!(bisect.stage, BisectStage::Unsure(_));
        let is_start = bisect.marks.is_empty();
        let is_test = matches!(bisect.stage, BisectStage::Testing { .. });
        let (icon, color) = match is_found {
            true => (AppIcon::Bug, colors.danger),
            false => (AppIcon::Beaker, colors.info),
        };
        let ask = |id: &'static str, label: SharedString, step: BisectStep| {
            Button::new(id).small().label(label.clone()).accessibility_label(label).on_click(
                cx.listener(move |_, _, _, cx| {
                    cx.emit(RepositoryEvent::Ask(Request::Bisect(step.clone())));
                }),
            )
        };
        let mark = |id, label: &'static str, mark| {
            ask(id, label.into(), BisectStep::Mark(mark, bisect.head.clone()))
        };
        let sized = |icon| Icon::new(icon).size(ui(14.));
        let end = match is_over {
            true => {
                let label = format!("Encerrar e voltar para {}", bisect.from_name());
                ask("bisect-end", label.into(), BisectStep::End).primary()
            }
            false => ask("bisect-end", "Encerrar".into(), BisectStep::End)
                .ghost()
                .tooltip(format!("Voltar para {}", bisect.from_name())),
        };
        let buttons = h_flex()
            .flex_none()
            .gap(ui(6.))
            .when(is_start || is_test, |it| {
                it.child(mark("bisect-good", "Bom", Mark::Good).icon(sized(AppIcon::Checkmark)))
                    .child(mark("bisect-bad", "Ruim", Mark::Bad).icon(sized(AppIcon::Error)))
            })
            .when(is_test, |it| {
                it.child(
                    mark("bisect-skip", "Pular", Mark::Skipped)
                        .ghost()
                        .tooltip("Não dá para testar este commit: escolher outro"),
                )
            })
            .child(end);
        let bar = h_flex()
            .id("bisect")
            .role(Role::Status)
            .aria_label(text.clone())
            .flex_none()
            .min_h(ui(40.))
            .px(ui(12.))
            .gap(ui(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(color)
            .bg(colors.panel)
            .child(Icon::new(icon).size(ui(16.)).flex_none().text_color(color))
            .child(div().flex_1().min_w_0().truncate().text_color(colors.secondary).child(
                StyledText::new(text).with_highlights([(
                    marked,
                    HighlightStyle { color: Some(colors.text), ..strong },
                )]),
            ))
            .when(self.read_only.is_none(), |bar| bar.child(buttons))
            .test_support();
        Some(bar.into_any_element())
    }
}
