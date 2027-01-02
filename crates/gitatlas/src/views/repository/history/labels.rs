//! The names beside the commits: what is on this computer, what is on the server, and the tags.

use std::collections::HashMap;

use gitatlas_core::vcs::git::{Bisect, BisectStage, Mark, References};
use gpui_kit::{
    App, ElementId, Hsla, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _,
    component::{Icon, StyledExt as _, h_flex, tooltip::Tooltip},
    div, px,
};

use super::super::{menu::Target, seen::Seen};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LabelKind {
    /// What a search for an error knows of the commit comes first.
    Culprit,
    Bad,
    Good,
    Skipped,
    Testing,
    Current,
    Local,
    Remote,
    Tag,
    Stash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub text: SharedString,
    pub kind: LabelKind,
    /// The server where a local branch is at this same commit.
    pub also_on: Option<String>,
    /// What its menu is about.
    pub target: Target,
}

/// The names that point to each commit, with what is checked out first. The ones that are out of the
/// graph would only be noise.
pub fn labels(
    references: &References,
    seen: &Seen,
    bisect: Option<&Bisect>,
) -> HashMap<String, Vec<Label>> {
    let mut labels: HashMap<String, Vec<Label>> = HashMap::new();
    let mut add = |hash: &str, text: String, kind, also_on, target| {
        let label = Label { text: text.into(), kind, also_on, target };
        let name = label.target.reference().filter(|_| kind != LabelKind::Current);
        if name.is_some_and(|name| !seen.has_label(&name)) {
            return;
        }
        labels.entry(hash.to_owned()).or_default().push(label);
    };
    // The ones on the server that show in the label of the local one.
    let mut joined = Vec::new();
    for branch in &references.local {
        let kind = if branch.is_current { LabelKind::Current } else { LabelKind::Local };
        let twin = references.remote.iter().find(|it| {
            it.hash == branch.hash && branch.upstream.as_deref() == Some(it.full_name().as_str())
        });
        joined.extend(twin);
        let target = Target::branch(branch);
        add(&branch.hash, branch.name.clone(), kind, twin.map(|it| it.remote.clone()), target);
    }
    let culprit = bisect.and_then(Bisect::found).map(|commit| commit.hash.as_str());
    for (hash, mark) in bisect.map(|bisect| bisect.marks.as_slice()).unwrap_or_default() {
        let (text, kind) = match mark {
            _ if culprit == Some(hash) => continue,
            Mark::Bad => ("ruim", LabelKind::Bad),
            Mark::Good => ("bom", LabelKind::Good),
            Mark::Skipped => ("pulado", LabelKind::Skipped),
        };
        add(hash, text.into(), kind, None, Target::Commit(hash.clone()));
    }
    if let Some(hash) = culprit {
        let target = Target::Commit(hash.to_owned());
        add(hash, "trouxe o erro".into(), LabelKind::Culprit, None, target);
    }
    if let Some(head) = references.head.as_ref().filter(|_| references.current().is_none()) {
        let is_test = bisect.is_some_and(|it| matches!(it.stage, BisectStage::Testing { .. }));
        let (text, kind) = match is_test {
            true => ("testando", LabelKind::Testing),
            false => ("HEAD", LabelKind::Current),
        };
        add(head, text.into(), kind, None, Target::Commit(head.clone()));
    }
    for branch in references.remote.iter().filter(|it| !joined.contains(it)) {
        let target = Target::Remote { remote: branch.remote.clone(), name: branch.name.clone() };
        add(&branch.hash, branch.full_name(), LabelKind::Remote, None, target);
    }
    for tag in &references.tags {
        let target = Target::Tag { name: tag.name.clone(), hash: tag.hash.clone() };
        add(&tag.hash, tag.name.clone(), LabelKind::Tag, None, target);
    }
    for stash in &references.stashes {
        let target = Target::Stash(stash.hash.clone());
        add(&stash.hash, "stash".into(), LabelKind::Stash, None, target);
    }
    labels.values_mut().for_each(|labels| labels.sort_by_key(|label| label.kind));
    labels
}

impl LabelKind {
    pub fn is_checked_out(self) -> bool {
        matches!(self, Self::Current | Self::Testing)
    }
}

impl Label {
    fn icons(&self) -> Vec<AppIcon> {
        let mut icons = match self.kind {
            // Out of any branch.
            LabelKind::Current if matches!(self.target, Target::Commit(_)) => vec![AppIcon::Pin],
            LabelKind::Current | LabelKind::Local => vec![AppIcon::Desktop],
            LabelKind::Culprit => vec![AppIcon::Bug],
            LabelKind::Bad => vec![AppIcon::Error],
            LabelKind::Good => vec![AppIcon::Checkmark],
            LabelKind::Skipped => vec![AppIcon::Subtract],
            LabelKind::Testing => vec![AppIcon::Beaker],
            LabelKind::Remote => vec![AppIcon::Globe],
            LabelKind::Tag => vec![AppIcon::Tag],
            LabelKind::Stash => vec![AppIcon::Archive],
        };
        icons.extend(self.also_on.as_ref().map(|_| AppIcon::Globe));
        icons
    }

    /// What the icons say, in words.
    fn about(&self) -> String {
        let text = &self.text;
        match (self.kind, &self.also_on) {
            (LabelKind::Culprit, _) => "Este commit trouxe o erro".into(),
            (LabelKind::Bad, _) => "Marcado como ruim: o erro já está aqui".into(),
            (LabelKind::Good, _) => "Marcado como bom: aqui ainda funcionava".into(),
            (LabelKind::Skipped, _) => "Pulado: não deu para testar".into(),
            (LabelKind::Testing, _) => "Você está testando este commit".into(),
            (LabelKind::Current, None) if matches!(self.target, Target::Commit(_)) => {
                "Você está neste commit, fora de uma branch".into()
            }
            (LabelKind::Current, None) => format!("{text}, branch atual, neste computador"),
            (LabelKind::Current, Some(server)) => {
                format!("{text}, branch atual, neste computador e em {server}")
            }
            (_, Some(server)) => format!("{text}, neste computador e em {server}"),
            (LabelKind::Local, None) => format!("{text}, neste computador"),
            (LabelKind::Remote, None) => format!("{text}, no remoto"),
            (LabelKind::Tag, None) => format!("Tag {text}"),
            (LabelKind::Stash, None) => "Stash".into(),
        }
    }
}

/// The label, in the color of its line. What tells the kinds apart is the icon and the fill, and not
/// only the color. The tooltip would be over the menu.
pub fn render_label(
    id: impl Into<ElementId>,
    label: &Label,
    lane: Hsla,
    has_menu: bool,
    cx: &App,
) -> Stateful<gpui_kit::Div> {
    let colors = colors(cx);
    let about = label.about();
    let icons = label.icons().into_iter().map(|icon| Icon::new(icon).size(ui(12.)).flex_none());
    let chip = h_flex()
        .id(id)
        .aria_label(about.clone())
        .flex_none()
        .max_w(ui(240.))
        .h(ui(20.))
        .px(ui(6.))
        .gap(ui(4.))
        .rounded(px(3.))
        .border_1()
        .text_size(ui(11.))
        .line_height(ui(16.))
        .font_semibold()
        .children(icons)
        .child(div().min_w_0().truncate().child(label.text.clone()));
    let chip = match has_menu {
        true => chip,
        false => chip.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx)),
    };
    match label.kind {
        LabelKind::Local => chip.bg(lane).border_color(lane).text_color(colors.on_fill),
        LabelKind::Current | LabelKind::Testing => {
            // A second outline, apart from the first, says that it is the one checked out.
            let ring = div()
                .absolute()
                .inset(px(-4.))
                .rounded(px(6.))
                .border_1()
                .border_color(colors.info_text);
            chip.relative()
                .mx(px(3.))
                .bg(lane)
                .border_color(lane)
                .text_color(colors.on_fill)
                .child(ring)
        }
        LabelKind::Remote | LabelKind::Stash => chip.border_color(lane),
        LabelKind::Culprit => {
            chip.bg(colors.danger).border_color(colors.danger).text_color(colors.on_fill)
        }
        LabelKind::Bad => chip.border_color(colors.border).text_color(colors.danger),
        LabelKind::Good => chip.border_color(colors.border).text_color(colors.success),
        LabelKind::Skipped => chip.border_color(colors.border).text_color(colors.secondary),
        LabelKind::Tag => chip.bg(colors.raised).border_color(colors.border),
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{LocalBranch, RemoteBranch, Tag};

    use super::*;

    #[test]
    fn the_same_branch_on_both_sides_is_only_one_label() {
        let local = |name: &str, hash: &str, is_current| LocalBranch {
            name: name.into(),
            hash: hash.into(),
            upstream: Some(format!("origin/{name}")),
            is_current,
            ..LocalBranch::default()
        };
        let remote = |name: &str, hash: &str| RemoteBranch {
            remote: "origin".into(),
            name: name.into(),
            hash: hash.into(),
        };
        let references = References {
            local: vec![local("a", "1", false), local("b", "1", true)],
            remote: vec![remote("a", "1"), remote("b", "2")],
            tags: vec![Tag { name: "v1".into(), hash: "2".into() }],
            head: Some("1".into()),
            ..References::default()
        };
        let labels = labels(&references, &Seen::default(), None);
        let about = |hash: &str| labels[hash].iter().map(Label::about).collect::<Vec<_>>();
        let first = ["b, branch atual, neste computador", "a, neste computador e em origin"];
        assert_eq!(about("1"), first);
        assert_eq!(about("2"), ["origin/b, no remoto", "Tag v1"]);
    }

    #[test]
    fn out_of_a_branch_the_commit_is_marked() {
        let references = References { head: Some("1".into()), ..References::default() };
        let label = &labels(&references, &Seen::default(), None)["1"][0];
        assert_eq!(label.about(), "Você está neste commit, fora de uma branch");
    }
}
