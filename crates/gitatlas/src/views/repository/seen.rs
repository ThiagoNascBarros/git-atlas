//! What of the repository the graph has now: the bar that tells it, and the names it is about.

use std::collections::BTreeSet;

use gitatlas_core::{
    config::{GraphChange, GraphFilter, STASHES, TAGS},
    vcs::git::References,
};
use gpui_kit::{
    AnyElement, Context, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, StyledText,
    TestSupportExt as _,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{RepositoryEvent, RepositoryView, menu::Request};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

/// The bar has room for these, and the others are only counted.
const MAX_NAMES: usize = 3;

/// The choices of the user, for the branches and tags that there are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub filter: GraphFilter,
    /// The chosen ones, with their sides on the server.
    alone: BTreeSet<String>,
}

impl Seen {
    pub fn new(filter: &GraphFilter, references: &References) -> Self {
        let filter = filter.existing(references);
        Self { alone: filter.alone(references), filter }
    }

    /// One of the few that the graph has.
    pub fn is_alone(&self, name: &str) -> bool {
        self.alone.contains(name)
    }

    /// Whether its name shows beside its commit.
    pub fn has_label(&self, name: &str) -> bool {
        // The versions still tell where in time the branch is.
        let is_left_out = !self.alone.is_empty() && !name.starts_with(TAGS);
        self.is_alone(name) || !is_left_out && !self.filter.is_hidden(name)
    }

    /// What the bar says: the start, the names and the end.
    fn text(&self) -> Option<[String; 3]> {
        let GraphFilter { only, hidden, .. } = &self.filter;
        if !only.is_empty() {
            let end = ". As outras branches estão fora do grafo.";
            Some(["Só ".into(), join(only), end.into()])
        } else if !hidden.is_empty() {
            Some(["Fora do grafo: ".into(), join(hidden), String::new()])
        } else {
            None
        }
    }
}

/// As the user knows it.
fn short(name: &str) -> &str {
    match name {
        TAGS => "tags",
        STASHES => "stashes",
        _ => {
            let folders = ["refs/heads/", "refs/remotes/", TAGS];
            let short = folders.iter().find_map(|folder| name.strip_prefix(folder));
            short.unwrap_or(name).trim_end_matches('/')
        }
    }
}

fn join(names: &BTreeSet<String>) -> String {
    let mut parts: Vec<_> = names.iter().take(MAX_NAMES).map(|it| short(it).to_owned()).collect();
    let left = names.len() - parts.len();
    if left > 0 {
        parts.push(format!("mais {left}"));
    }
    match parts.split_last() {
        Some((last, before)) if !before.is_empty() => format!("{} e {last}", before.join(", ")),
        _ => parts.concat(),
    }
}

impl RepositoryView {
    /// Over the graph, while it does not have everything.
    pub(super) fn render_seen(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let [start, names, end] = self.seen.text()?;
        let colors = colors(cx);
        let is_alone = !self.seen.filter.only.is_empty();
        let marked = start.len()..start.len() + names.len();
        let text = format!("{start}{names}{end}");
        let style =
            HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let bar = h_flex()
            .id("graph-filter")
            .role(Role::Status)
            .aria_label(text.clone())
            .flex_none()
            .h(ui(40.))
            .px(ui(12.))
            .gap(ui(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(if is_alone { colors.accent } else { colors.border })
            .bg(colors.panel)
            .child(
                Icon::new(if is_alone { AppIcon::Filter } else { AppIcon::Eye })
                    .size(ui(16.))
                    .when(is_alone, |icon| icon.text_color(colors.accent)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(StyledText::new(text).with_highlights([(marked, style)])),
            )
            .child(Button::new("show-all").label("Mostrar tudo").ghost().small().on_click(
                cx.listener(|_, _, _, cx| {
                    cx.emit(RepositoryEvent::Ask(Request::Graph(GraphChange::ShowAll)));
                }),
            ))
            .test_support();
        Some(bar.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{LocalBranch, RemoteBranch, Tag};

    use super::*;

    fn seen(changes: &[GraphChange]) -> Seen {
        let local = |name: &str| LocalBranch {
            name: name.into(),
            upstream: Some(format!("origin/{name}")),
            ..LocalBranch::default()
        };
        let remote = RemoteBranch { remote: "origin".into(), name: "a".into(), hash: "1".into() };
        let references = References {
            local: ["a", "b", "c", "d", "e"].map(local).into(),
            remote: vec![remote],
            tags: vec![Tag { name: "v1".into(), hash: "1".into() }],
            ..References::default()
        };
        let mut filter = GraphFilter::default();
        changes.iter().cloned().for_each(|change| filter.change(change));
        Seen::new(&filter, &references)
    }

    #[test]
    fn the_bar_tells_what_is_there() {
        let text = |changes: &[GraphChange]| seen(changes).text().map(|text| text.concat());
        let join = |name: &str| GraphChange::Join(format!("refs/heads/{name}"));
        assert_eq!(text(&[]), None);
        let end = ". As outras branches estão fora do grafo.";
        assert_eq!(text(&[join("a")]), Some(format!("Só a{end}")));
        assert_eq!(text(&[join("a"), join("b")]), Some(format!("Só a e b{end}")));
        let all = ["a", "b", "c", "d", "e"].map(join);
        assert_eq!(text(&all), Some(format!("Só a, b, c e mais 2{end}")));
        let hidden = ["refs/remotes/origin/", TAGS, "refs/heads/b"];
        let hidden = hidden.map(|name| GraphChange::Hide(name.into()));
        assert_eq!(text(&hidden).unwrap(), "Fora do grafo: b, origin e tags");
    }

    #[test]
    fn labels_are_only_of_what_is_there() {
        let alone = seen(&[GraphChange::Only("refs/heads/a".into())]);
        assert!(
            ["refs/heads/a", "refs/remotes/origin/a", "refs/tags/v1"]
                .iter()
                .all(|name| alone.has_label(name))
        );
        assert!(!alone.has_label("refs/heads/b"));
        let hidden = seen(&[GraphChange::Hide(TAGS.into())]);
        assert!(!hidden.has_label("refs/tags/v1") && hidden.has_label("refs/heads/b"));
    }
}
