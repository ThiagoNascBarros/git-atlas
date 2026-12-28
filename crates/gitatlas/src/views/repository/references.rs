//! The panel on the left: every branch, remote branch and tag, in groups that close.

use std::ops::Range;

use gitatlas_core::{
    config::ClosedGroups,
    vcs::git::{References, Stash},
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Role,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, UniformListScrollHandle, Window,
    component::{
        Icon, StyledExt as _, h_flex,
        input::{Input, InputEvent, InputState},
        menu::{ContextMenuExt as _, PopupMenuItem},
        scroll::ScrollableElement as _,
        tooltip::Tooltip,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::StashAction;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::empty,
};

const ROW: f32 = 32.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Local,
    Remote,
    Tags,
    Stashes,
}

impl Group {
    const ALL: [Self; 4] = [Self::Local, Self::Remote, Self::Tags, Self::Stashes];

    fn title(self) -> &'static str {
        match self {
            Self::Local => "Locais",
            Self::Remote => "Remotos",
            Self::Tags => "Tags",
            Self::Stashes => "Stashes",
        }
    }

    fn icon(self) -> AppIcon {
        match self {
            Self::Local => AppIcon::Desktop,
            Self::Remote => AppIcon::Globe,
            Self::Tags => AppIcon::Tag,
            Self::Stashes => AppIcon::Archive,
        }
    }

    fn is_closed(self, closed: ClosedGroups) -> bool {
        match self {
            Self::Local => closed.local,
            Self::Remote => closed.remote,
            Self::Tags => closed.tags,
            Self::Stashes => closed.stashes,
        }
    }

    fn toggle(self, closed: &mut ClosedGroups) {
        let group = match self {
            Self::Local => &mut closed.local,
            Self::Remote => &mut closed.remote,
            Self::Tags => &mut closed.tags,
            Self::Stashes => &mut closed.stashes,
        };
        *group = !*group;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferencesEvent {
    /// Show a commit, by its hash.
    GoTo(String),
    /// Do this with a stash, by its hash.
    Stash(StashAction, String),
    /// The user opened or closed a group.
    Closed(ClosedGroups),
}

/// A branch or a tag, as the panel shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Item {
    name: String,
    hash: String,
    is_current: bool,
    ahead: usize,
    behind: usize,
    /// More about it, for when the mouse stops over it.
    note: Option<String>,
}

impl Item {
    /// What tells it from the others of its group: two stashes may have the same message.
    fn key(&self, group: Group) -> &str {
        if group == Group::Stashes { &self.hash } else { &self.name }
    }

    /// The folders, with the last slash, and what comes after them.
    fn parts(&self) -> (&str, &str) {
        self.name.split_at(self.name.rfind('/').map_or(0, |slash| slash + 1))
    }

    fn label(&self) -> String {
        let mut label = self.name.clone();
        if self.is_current {
            label.push_str(", atual");
        }
        if self.ahead > 0 {
            label.push_str(&format!(", {} à frente", self.ahead));
        }
        if self.behind > 0 {
            label.push_str(&format!(", {} atrás", self.behind));
        }
        label
    }
}

fn items(references: &References, group: Group) -> Vec<Item> {
    match group {
        Group::Local => {
            let detached = references.head.as_ref().filter(|_| references.current().is_none());
            let detached = detached.map(|hash| Item {
                name: format!("HEAD em {}", hash.get(..7).unwrap_or(hash)),
                hash: hash.clone(),
                is_current: true,
                note: Some("Fora de uma branch".into()),
                ..Item::default()
            });
            let branches = references.local.iter().map(|branch| Item {
                name: branch.name.clone(),
                hash: branch.hash.clone(),
                is_current: branch.is_current,
                ahead: branch.ahead,
                behind: branch.behind,
                note: branch.upstream.as_ref().map(|upstream| match branch.upstream_gone {
                    true => format!("{upstream} foi apagada no servidor"),
                    false => format!("Acompanha {upstream}"),
                }),
            });
            detached.into_iter().chain(branches).collect()
        }
        Group::Remote => {
            let item = |name, hash: &String| Item { name, hash: hash.clone(), ..Item::default() };
            references.remote.iter().map(|it| item(it.full_name(), &it.hash)).collect()
        }
        Group::Tags => {
            let item = |name: &String, hash: &String| Item {
                name: name.clone(),
                hash: hash.clone(),
                ..Item::default()
            };
            references.tags.iter().map(|it| item(&it.name, &it.hash)).collect()
        }
        Group::Stashes => {
            let item = |stash: &Stash| Item {
                name: stash.message.clone(),
                hash: stash.hash.clone(),
                ..Item::default()
            };
            references.stashes.iter().map(item).collect()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Row {
    /// With how many it has, and whether they show.
    Title(Group, usize, bool),
    Item(Group, Item),
}

fn rows(references: &References, closed: ClosedGroups, query: &str) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let mut rows = Vec::new();
    for group in Group::ALL {
        let mut items = items(references, group);
        items.retain(|item| item.name.to_lowercase().contains(&query));
        // A search is for what is there, wherever it is.
        let is_open = !query.is_empty() || !group.is_closed(closed);
        if items.is_empty() && !query.is_empty() {
            continue;
        }
        rows.push(Row::Title(group, items.len(), is_open));
        if is_open {
            rows.extend(items.into_iter().map(|item| Row::Item(group, item)));
        }
    }
    rows
}

pub struct ReferencesView {
    references: References,
    closed: ClosedGroups,
    rows: Vec<Row>,
    is_read_only: bool,
    /// The group and the name. Without a name, it is the title of the group.
    selected: Option<(Group, Option<String>)>,
    /// Made when it is first drawn, because it needs the window.
    query: Option<Entity<InputState>>,
    scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
}

impl EventEmitter<ReferencesEvent> for ReferencesView {}

impl ReferencesView {
    pub fn new(closed: ClosedGroups, cx: &mut Context<Self>) -> Self {
        Self {
            references: References::default(),
            closed,
            rows: rows(&References::default(), closed, ""),
            is_read_only: false,
            selected: None,
            query: None,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.is_read_only = is_read_only;
        cx.notify();
    }

    pub fn references(&self) -> &References {
        &self.references
    }

    pub fn set(&mut self, references: References, cx: &mut Context<Self>) {
        if references != self.references {
            self.references = references;
            self.update_rows(cx);
        }
    }

    pub fn set_closed(&mut self, closed: ClosedGroups, cx: &mut Context<Self>) {
        if closed != self.closed {
            self.closed = closed;
            self.update_rows(cx);
        }
    }

    fn update_rows(&mut self, cx: &mut Context<Self>) {
        let query = self.query.as_ref().map(|query| query.read(cx).value());
        self.rows = rows(&self.references, self.closed, &query.unwrap_or_default());
        cx.notify();
    }

    fn toggle(&mut self, group: Group, cx: &mut Context<Self>) {
        group.toggle(&mut self.closed);
        self.update_rows(cx);
        cx.emit(ReferencesEvent::Closed(self.closed));
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        match self.rows.get(row) {
            Some(Row::Title(group, ..)) => self.selected = Some((*group, None)),
            Some(Row::Item(group, item)) => {
                self.selected = Some((*group, Some(item.key(*group).to_owned())));
                cx.emit(ReferencesEvent::GoTo(item.hash.clone()));
            }
            None => return,
        }
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn is_selected(&self, group: Group, name: Option<&str>) -> bool {
        self.selected.as_ref().is_some_and(|it| it.0 == group && it.1.as_deref() == name)
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let current = self.rows.iter().position(|row| match row {
            Row::Title(group, ..) => self.is_selected(*group, None),
            Row::Item(group, item) => self.is_selected(*group, Some(item.key(*group))),
        });
        let last = self.rows.len().saturating_sub(1);
        match (event.keystroke.key.as_str(), current) {
            ("down", None) => self.choose(0, cx),
            ("down", Some(at)) => self.choose((at + 1).min(last), cx),
            ("up", Some(at)) => self.choose(at.saturating_sub(1), cx),
            ("home", _) => self.choose(0, cx),
            ("end", _) => self.choose(last, cx),
            (key @ ("left" | "right" | "enter" | "space"), Some(at)) => match self.rows[at] {
                Row::Title(group, _, is_open) => {
                    let wants = key != "left" && !(key != "right" && is_open);
                    if wants != is_open {
                        self.toggle(group, cx);
                    }
                }
                // To the title of its group, as in any tree.
                Row::Item(group, _) if key == "left" => {
                    let is_title = |row: &Row| matches!(row, Row::Title(it, ..) if *it == group);
                    if let Some(title) = self.rows.iter().position(is_title) {
                        self.choose(title, cx);
                    }
                }
                Row::Item(..) => self.choose(at, cx),
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = match self.rows.get(at) {
            Some(Row::Title(group, number, is_open)) => {
                self.render_title(at, *group, *number, *is_open, cx)
            }
            Some(Row::Item(group, item)) => self.render_item(at, *group, item, cx),
            None => div().into_any_element(),
        };
        div().w_full().h(ui(ROW)).py(px(1.)).px(ui(8.)).child(row).into_any_element()
    }

    fn render_title(
        &self,
        at: usize,
        group: Group,
        number: usize,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let chevron = if is_open { AppIcon::ChevronDown } else { AppIcon::ChevronRight };
        h_flex()
            .id(("reference", at))
            .role(Role::TreeItem)
            .aria_label(format!("{}, {number}", group.title()))
            .aria_expanded(is_open)
            .size_full()
            .px(ui(8.))
            .gap(ui(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|row| row.bg(colors.hover))
            .when(self.is_selected(group, None), |row| row.bg(colors.selected))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.selected = Some((group, None));
                this.toggle(group, cx);
            }))
            .child(Icon::new(group.icon()).size(ui(16.)))
            .child(div().font_semibold().child(group.title()))
            .child(div().flex_1().text_color(colors.secondary).child(number.to_string()))
            .child(Icon::new(chevron).size(ui(14.)).text_color(colors.secondary))
            .test_support()
            .into_any_element()
    }

    fn render_item(
        &self,
        at: usize,
        group: Group,
        item: &Item,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let (folder, name) = match group {
            Group::Stashes => ("", item.name.as_str()),
            _ => item.parts(),
        };
        let (folder, name) = (SharedString::from(folder.to_owned()), name.to_owned());
        let is_selected = self.is_selected(group, Some(item.key(group)));
        let icon = match group {
            Group::Tags => AppIcon::Tag,
            Group::Stashes => AppIcon::Archive,
            _ if item.is_current => AppIcon::Checkmark,
            _ => AppIcon::Branch,
        };
        let distance = |arrow: AppIcon, number: usize| {
            (number > 0).then(|| {
                h_flex()
                    .flex_none()
                    .gap(ui(2.))
                    .text_size(ui(12.))
                    .child(Icon::new(arrow).size(ui(12.)))
                    .child(number.to_string())
            })
        };
        let about = match &item.note {
            Some(note) => format!("{}\n{note}", item.name),
            None => item.name.clone(),
        };
        let row = h_flex()
            .id(("reference", at))
            .role(Role::TreeItem)
            .aria_label(match group {
                Group::Stashes => format!("{}, stash", item.name),
                _ => item.label(),
            })
            .aria_selected(is_selected)
            .size_full()
            .pl(ui(20.))
            .pr(ui(8.))
            .gap(ui(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .map(|row| match (is_selected, item.is_current) {
                (true, _) => row.bg(colors.selected),
                (false, true) => row.bg(colors.current),
                (false, false) => row.hover(|row| row.bg(colors.hover)),
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.choose(at, cx);
            }))
            // It would cover the menu, and choosing the stash tells more.
            .when(group != Group::Stashes, |row| {
                row.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
            })
            .child(Icon::new(icon).size(ui(16.)).text_color(match item.is_current {
                true => colors.info_text,
                false => colors.secondary,
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    // The folders get shorter first: the name is what tells two branches apart.
                    .child(div().min_w_0().truncate().text_color(colors.secondary).child(folder))
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .truncate()
                            .when(item.is_current, |name| name.font_semibold())
                            .child(name),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(ui(6.))
                    .text_color(if item.is_current { colors.info_text } else { colors.secondary })
                    .children(distance(AppIcon::ArrowUp, item.ahead))
                    .children(distance(AppIcon::ArrowDown, item.behind)),
            )
            .test_support();
        if group != Group::Stashes || self.is_read_only {
            return row.into_any_element();
        }
        let (this, hash) = (cx.weak_entity(), item.hash.clone());
        row.context_menu(move |menu, _, _| {
            StashAction::ALL.into_iter().fold(menu, |menu, action| {
                let (this, hash) = (this.clone(), hash.clone());
                menu.item(PopupMenuItem::new(action.name()).on_click(move |_, _, cx| {
                    let event = ReferencesEvent::Stash(action, hash.clone());
                    this.update(cx, |_, cx| cx.emit(event)).ok();
                }))
            })
        })
        .into_any_element()
    }

    /// The field that filters, made the first time.
    fn query(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(query) = &self.query {
            return query.clone();
        }
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filtrar referências"));
        cx.subscribe(&query, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.update_rows(cx),
            InputEvent::PressEnter { .. } => {
                let first = this.rows.iter().position(|row| matches!(row, Row::Item(..)));
                if let Some(first) = first {
                    this.choose(first, cx);
                }
            }
            _ => {}
        })
        .detach();
        self.query = Some(query.clone());
        query
    }
}

impl Render for ReferencesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query(window, cx);
        let editor = colors(cx).editor;
        let list = match self.rows.is_empty() {
            true => {
                let query = query.read(cx).value();
                empty(format!("Nenhuma referência com “{query}”."), cx).into_any_element()
            }
            false => uniform_list(
                "reference-rows",
                self.rows.len(),
                cx.processor(|this, range: Range<usize>, _, cx| {
                    range.map(|at| this.render_row(at, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .into_any_element(),
        };
        v_flex()
            .size_full()
            .child(
                div().flex_none().p(ui(8.)).child(
                    Input::new(&query)
                        .id("reference-query")
                        .aria_label("Filtrar referências")
                        .h(ui(28.))
                        .bg(editor)
                        .cleanable(true)
                        .prefix(Icon::new(AppIcon::Filter).size(ui(14.))),
                ),
            )
            .child(
                div()
                    .id("references")
                    .role(Role::Tree)
                    .aria_label("Branches e tags")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .track_focus(&self.focus_handle)
                    .tab_index(0)
                    .on_key_down(cx.listener(Self::on_key))
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{LocalBranch, RemoteBranch, Tag};

    use super::*;

    fn references() -> References {
        let local = |name: &str| LocalBranch { name: name.into(), ..LocalBranch::default() };
        References {
            local: vec![local("develop"), local("feature/Atlas-009")],
            remote: vec![RemoteBranch {
                remote: "origin".into(),
                name: "develop".into(),
                hash: "a".into(),
            }],
            tags: vec![Tag { name: "v1".into(), hash: "a".into() }],
            ..References::default()
        }
    }

    fn drawn(closed: ClosedGroups, query: &str) -> Vec<String> {
        rows(&references(), closed, query)
            .into_iter()
            .map(|row| match row {
                Row::Title(group, number, is_open) => {
                    format!("{} {number}{}", group.title(), if is_open { "" } else { " ..." })
                }
                Row::Item(_, item) => item.name,
            })
            .collect()
    }

    #[test]
    fn a_closed_group_only_shows_how_many_it_has() {
        let closed = ClosedGroups { local: true, ..ClosedGroups::default() };
        let expected = ["Locais 2 ...", "Remotos 1", "origin/develop", "Tags 1", "v1", "Stashes 0"];
        assert_eq!(drawn(closed, ""), expected);
    }

    #[test]
    fn a_search_looks_inside_closed_groups_and_hides_the_rest() {
        let closed = ClosedGroups { local: true, remote: true, tags: true, stashes: true };
        assert_eq!(drawn(closed, " ATLAS "), ["Locais 1", "feature/Atlas-009"]);
        let expected = ["Locais 1", "develop", "Remotos 1", "origin/develop"];
        assert_eq!(drawn(closed, "dev"), expected);
        assert!(drawn(closed, "nada").is_empty());
    }

    #[test]
    fn what_is_checked_out_shows_even_outside_a_branch() {
        let head = References { head: Some("0123456789".into()), ..references() };
        let items = items(&head, Group::Local);
        assert_eq!((items[0].name.as_str(), items[0].is_current), ("HEAD em 0123456", true));
        let item = Item { name: "a/b/c".into(), ahead: 2, behind: 1, ..Item::default() };
        assert_eq!(item.parts(), ("a/b/", "c"));
        assert_eq!(item.label(), "a/b/c, 2 à frente, 1 atrás");
    }
}
