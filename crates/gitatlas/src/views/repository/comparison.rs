//! What is different between two branches, tags or commits, or between one of them and the files as
//! they are now.

use gitatlas_core::vcs::git::{Commit, Comparison};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, relative,
};

use super::{
    files::{FilesView, Section, SectionKind},
    menu::Origin,
};
use crate::{
    assets::AppIcon,
    theme::{colors, lane_color, ui},
    views::widgets::{empty, icon_button},
};

/// The two sides. Without the second, it is with the files as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sides {
    pub old: Origin,
    pub new: Option<Origin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComparisonEvent {
    /// Show a commit, by its hash.
    GoTo(String),
    Swap,
}

#[derive(Default)]
enum Content {
    #[default]
    Nothing,
    /// One side is chosen, and the next commit selected is the other.
    Waiting(Origin),
    Ready {
        sides: Sides,
        comparison: Box<Comparison>,
        /// The lines of the graph where the two are.
        lanes: (Option<usize>, Option<usize>),
    },
}

pub struct ComparisonView {
    content: Content,
    files: Entity<FilesView>,
}

impl EventEmitter<ComparisonEvent> for ComparisonView {}

impl ComparisonView {
    pub fn new(as_tree: bool, cx: &mut Context<Self>) -> Self {
        Self { content: Content::default(), files: cx.new(|cx| FilesView::new(as_tree, cx)) }
    }

    pub fn files(&self) -> &Entity<FilesView> {
        &self.files
    }

    /// The side that is chosen while the other is not.
    pub fn waiting(&self) -> Option<&Origin> {
        match &self.content {
            Content::Waiting(from) => Some(from),
            _ => None,
        }
    }

    pub fn ready(&self) -> Option<(&Sides, &Comparison)> {
        match &self.content {
            Content::Ready { sides, comparison, .. } => Some((sides, comparison)),
            _ => None,
        }
    }

    /// Whether it lists this commit.
    pub fn lists(&self, hash: &str) -> bool {
        self.ready().is_some_and(|(_, it)| {
            it.only_old.iter().chain(&it.only_new).any(|commit| commit.hash == hash)
        })
    }

    pub fn wait(&mut self, from: Origin, cx: &mut Context<Self>) {
        self.content = Content::Waiting(from);
        self.set_files(None, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content = Content::Nothing;
        self.set_files(None, cx);
    }

    pub fn set(
        &mut self,
        sides: Sides,
        comparison: Comparison,
        lanes: (Option<usize>, Option<usize>),
        cx: &mut Context<Self>,
    ) {
        let files = comparison.files.clone();
        self.content = Content::Ready { sides, comparison: Box::new(comparison), lanes };
        self.set_files(Some(Section { kind: SectionKind::Compared, files }), cx);
    }

    fn set_files(&mut self, section: Option<Section>, cx: &mut Context<Self>) {
        self.files.update(cx, |it, cx| it.set(section.into_iter().collect(), cx));
        cx.notify();
    }

    fn render_commit(
        &self,
        id: (&'static str, usize),
        commit: &Commit,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let hash = commit.hash.clone();
        Button::new(id)
            .ghost()
            .w_full()
            .h(ui(28.))
            .px(ui(12.))
            .rounded(px(0.))
            .accessibility_label(format!("Ver o commit {}", commit.subject))
            .child(
                h_flex()
                    .w_full()
                    .gap(ui(8.))
                    .child(
                        div()
                            .flex_none()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(ui(12.))
                            .text_color(colors.secondary)
                            .child(commit.short_hash().to_owned()),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(commit.subject.clone())),
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(ComparisonEvent::GoTo(hash.clone()));
            }))
    }

    /// The commits of one side, when there are any.
    fn render_only(
        &self,
        id: &'static str,
        name: &str,
        commits: &[Commit],
        total: usize,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let colors = colors(cx);
        let title = format!("Só em {name}");
        let rows: Vec<_> = commits
            .iter()
            .enumerate()
            .map(|(at, commit)| self.render_commit((id, at), commit, cx))
            .collect();
        let hidden = total.saturating_sub(commits.len());
        (total > 0).then(|| {
            v_flex()
                .child(
                    h_flex()
                        .h(ui(28.))
                        .px(ui(12.))
                        .gap(ui(8.))
                        .text_size(ui(12.))
                        .child(
                            div()
                                .id(id)
                                .role(Role::Heading)
                                .aria_label(format!("{title}, {total}"))
                                .min_w_0()
                                .truncate()
                                .font_semibold()
                                .child(title)
                                .test_support(),
                        )
                        .child(div().text_color(colors.secondary).child(total.to_string())),
                )
                .children(rows)
                .when(hidden > 0, |it| it.child(empty(format!("E mais {hidden}."), cx)))
        })
    }

    fn render_about(
        &self,
        sides: &Sides,
        comparison: &Comparison,
        lanes: (Option<usize>, Option<usize>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let secondary = colors(cx).secondary;
        let new = match &sides.new {
            Some(new) => chip(new, lanes.1, cx).into_any_element(),
            None => {
                let label = "Os seus arquivos agora";
                chip_of(AppIcon::Desktop, label, None, cx).into_any_element()
            }
        };
        let swap = icon_button("swap-sides", AppIcon::Swap, "Trocar os lados")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ComparisonEvent::Swap)));
        let arrow = Icon::new(AppIcon::ArrowRight).size(ui(16.)).text_color(secondary);
        let about = about(sides, comparison);
        v_flex()
            .p(ui(12.))
            .gap(ui(8.))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(ui(8.))
                    .child(chip(&sides.old, lanes.0, cx))
                    // The files are always what comes after a commit.
                    .child(match &sides.new {
                        Some(_) => swap.into_any_element(),
                        None => arrow.into_any_element(),
                    })
                    .child(new),
            )
            .child(
                div()
                    .id("comparison-about")
                    .aria_label(about.clone())
                    .text_color(secondary)
                    .child(about)
                    .test_support(),
            )
    }
}

/// How far apart the two are, in words.
fn about(sides: &Sides, comparison: &Comparison) -> String {
    let Some(new) = &sides.new else {
        return "O que mudou desde este ponto, com o que ainda não tem commit.".to_owned();
    };
    let commits = |count| match count {
        1 => "1 commit".to_owned(),
        _ => format!("{count} commits"),
    };
    let (old, new) = (&sides.old.name, &new.name);
    match (comparison.total_old, comparison.total_new) {
        (0, 0) => "Os dois estão no mesmo commit.".to_owned(),
        (0, ahead) => format!("{new} tem {} a mais", commits(ahead)),
        (behind, 0) => format!("{old} tem {} a mais", commits(behind)),
        (behind, ahead) => format!("{} só em {old}, {ahead} só em {new}", commits(behind)),
    }
}

/// With the icon and the color that it has in the graph.
fn chip(origin: &Origin, lane: Option<usize>, cx: &gpui_kit::App) -> impl IntoElement + use<> {
    let (icon, has_lane) = match origin.revision.strip_prefix("refs/") {
        Some(name) if name.starts_with("heads/") => (AppIcon::Desktop, true),
        Some(name) if name.starts_with("remotes/") => (AppIcon::Globe, true),
        Some(_) => (AppIcon::Tag, false),
        None => (AppIcon::History, false),
    };
    let lane = lane.filter(|_| has_lane).map(|lane| (lane_color(lane, cx), icon));
    let lane = lane.map(|(color, icon)| (color, icon == AppIcon::Desktop));
    chip_of(icon, &origin.name, lane, cx)
}

/// `lane` is a color, and whether it fills the chip.
fn chip_of(
    icon: AppIcon,
    name: &str,
    lane: Option<(Hsla, bool)>,
    cx: &gpui_kit::App,
) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let chip = h_flex()
        .min_w_0()
        .max_w(ui(240.))
        .h(ui(20.))
        .px(ui(6.))
        .gap(ui(4.))
        .rounded(px(3.))
        .border_1()
        .text_size(ui(11.))
        .line_height(ui(16.))
        .font_semibold()
        .child(Icon::new(icon).size(ui(12.)).flex_none())
        .child(div().min_w_0().truncate().child(name.to_owned()));
    match lane {
        Some((color, true)) => chip.bg(color).border_color(color).text_color(colors.on_fill),
        Some((color, false)) => chip.border_color(color),
        None => chip.bg(colors.raised).border_color(colors.border),
    }
}

impl Render for ComparisonView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (sides, comparison, lanes) = match &self.content {
            Content::Nothing => return div().into_any_element(),
            Content::Waiting(from) => {
                let ask = "Escolha no histórico o outro commit. Pelo teclado, vá até ele com as \
                           setas e use Enter.";
                return v_flex()
                    .p(ui(12.))
                    .gap(ui(8.))
                    .child(h_flex().child(chip(from, None, cx)))
                    .child(
                        div()
                            .id("comparison-ask")
                            .role(Role::Status)
                            .aria_label(ask)
                            .text_color(colors(cx).secondary)
                            .child(ask)
                            .test_support(),
                    )
                    .into_any_element();
            }
            Content::Ready { sides, comparison, lanes } => (sides, comparison, *lanes),
        };
        let new = sides.new.as_ref().map(|it| it.name.as_str()).unwrap_or_default();
        let (only_old, only_new) = (&comparison.only_old, &comparison.only_new);
        let top = v_flex()
            .child(self.render_about(sides, comparison, lanes, cx))
            .children(self.render_only(
                "only-old",
                &sides.old.name,
                only_old,
                comparison.total_old,
                cx,
            ))
            .children(self.render_only("only-new", new, only_new, comparison.total_new, cx));
        let files = match comparison.files.is_empty() {
            true => empty("Nenhum arquivo diferente.", cx).into_any_element(),
            false => self.files.clone().into_any_element(),
        };
        v_flex()
            .size_full()
            .child(
                div()
                    .id("comparison-commits")
                    .flex_none()
                    .max_h(relative(0.6))
                    .pb(ui(6.))
                    .overflow_y_scroll()
                    .child(top),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pt(ui(6.))
                    .border_t_1()
                    .border_color(colors(cx).border)
                    .child(files),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_apart_the_two_are() {
        let origin = |name: &str| Origin { revision: name.into(), name: name.into() };
        let sides = Sides { old: origin("a"), new: Some(origin("b")) };
        let about = |total_old, total_new| {
            let comparison = Comparison {
                old: String::new(),
                new: Some(String::new()),
                only_old: Vec::new(),
                total_old,
                only_new: Vec::new(),
                total_new,
                files: Vec::new(),
            };
            super::about(&sides, &comparison)
        };
        assert_eq!(about(0, 0), "Os dois estão no mesmo commit.");
        assert_eq!(about(0, 1), "b tem 1 commit a mais");
        assert_eq!(about(3, 0), "a tem 3 commits a mais");
        assert_eq!(about(2, 1), "2 commits só em a, 1 só em b");
    }
}
