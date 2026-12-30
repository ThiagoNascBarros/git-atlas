//! The panel on the left: every branch, remote branch and tag, in groups that close.

mod rows;

use std::{ops::Range, path::PathBuf};

use gitatlas_core::{
    config::ClosedGroups,
    vcs::git::{References, Submodule, Worktree},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement,
    Render, Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _, UniformListScrollHandle, Window,
    component::{
        Icon, StyledExt as _, h_flex,
        input::{Input, InputEvent, InputState},
        menu::{ContextMenuExt as _, ShowContextMenu},
        scroll::ScrollableElement as _,
        tooltip::Tooltip,
        v_flex,
    },
    div, point,
    prelude::FluentBuilder as _,
    px, relative, uniform_list,
};

use self::rows::{Folders, Group, Item, Key, Row, Sign, moved, rows};
use super::{
    drag::with_drag,
    menu::{self, Around, Menu, Request, Shortcut, Target},
    seen::Seen,
};
use crate::{
    assets::AppIcon,
    theme::{colors, ui, ui_px},
    views::widgets::empty,
};

const ROW: f32 = 32.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferencesEvent {
    /// Show a commit, by its hash.
    GoTo(String),
    /// Tell more about this submodule.
    Submodule(PathBuf),
    Ask(Request),
    /// The user opened or closed a group.
    Closed(ClosedGroups),
}

pub struct ReferencesView {
    references: References,
    folders: Folders,
    closed: ClosedGroups,
    rows: Vec<Row>,
    around: Around,
    selected: Option<Key>,
    /// The tooltip of a row would be over its menu.
    has_menu: bool,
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
            folders: Folders::default(),
            closed,
            rows: rows(&References::default(), &Folders::default(), closed, "", &Seen::default()),
            around: Around::default(),
            selected: None,
            has_menu: false,
            query: None,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.around.is_read_only = is_read_only;
        cx.notify();
    }

    pub fn references(&self) -> &References {
        &self.references
    }

    pub fn worktrees(&self) -> &[Worktree] {
        &self.folders.worktrees
    }

    pub fn set_worktrees(&mut self, worktrees: Vec<Worktree>, cx: &mut Context<Self>) {
        if worktrees != self.folders.worktrees {
            self.folders.worktrees = worktrees;
            self.update_rows(cx);
        }
    }

    pub fn submodules(&self) -> &[Submodule] {
        &self.folders.submodules
    }

    pub fn set_submodules(&mut self, submodules: Vec<Submodule>, cx: &mut Context<Self>) {
        if submodules != self.folders.submodules {
            self.folders.submodules = submodules;
            self.update_rows(cx);
        }
    }

    pub fn set(&mut self, references: References, seen: Seen, cx: &mut Context<Self>) {
        if references != self.references || seen != self.around.seen {
            self.around.set_references(&references);
            (self.references, self.around.seen) = (references, seen);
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
        let query = query.unwrap_or_default();
        self.rows = rows(&self.references, &self.folders, self.closed, &query, &self.around.seen);
        cx.notify();
    }

    fn toggle(&mut self, group: Group, cx: &mut Context<Self>) {
        group.toggle(&mut self.closed);
        self.update_rows(cx);
        cx.emit(ReferencesEvent::Closed(self.closed));
    }

    fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(at) else { return };
        self.selected = Some(row.key());
        if let Row::Item(_, item) = row {
            match &item.target {
                Target::Submodule { path, .. } => {
                    cx.emit(ReferencesEvent::Submodule(path.clone()));
                }
                // Another folder may have no commit yet.
                _ if item.hash.is_empty() => {}
                _ => cx.emit(ReferencesEvent::GoTo(item.hash.clone())),
            }
        }
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn selected_row(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|row| row.key() == *selected)
    }

    fn is_selected(&self, row: &Row) -> bool {
        self.selected.as_ref() == Some(&row.key())
    }

    /// Whether the shortcut does something with the selected row.
    fn on_shortcut(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) -> bool {
        let target = self.selected_row().and_then(|at| target(&self.rows[at]));
        let Some(target) = target else { return false };
        let request = menu::request_for(shortcut, &target, &self.around, cx);
        let is_done = request.is_some();
        if let Some(request) = request {
            cx.emit(ReferencesEvent::Ask(request));
        }
        is_done
    }

    /// The menu of the selected row, under it, as a right click would show.
    fn open_menu(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.selected_row() else { return };
        let Some(target) = target(&self.rows[at]) else { return };
        let groups = menu::items(&target, &self.around);
        if groups.is_empty() {
            return;
        }
        let list = self.scroll.0.borrow().base_handle.clone();
        let bounds = list.bounds();
        let below = ui_px(ROW, cx) * (at + 1) as f32 + list.offset().y;
        let at = point(bounds.left() + ui_px(28., cx), bounds.top() + below);
        let menu = Menu { title: None, groups, at, keys: true };
        self.has_menu = true;
        cx.emit(ReferencesEvent::Ask(Request::Open(menu)));
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.rows.len().saturating_sub(1);
        match (event.keystroke.key.as_str(), self.selected_row()) {
            ("down", None) => self.choose(0, cx),
            ("down", Some(at)) => self.choose((at + 1).min(last), cx),
            ("up", Some(at)) => self.choose(at.saturating_sub(1), cx),
            ("home", _) => self.choose(0, cx),
            ("end", _) => self.choose(last, cx),
            (key @ ("left" | "right" | "enter" | "space"), Some(at)) => match self.rows[at] {
                Row::Title { group, is_open, .. } => {
                    let wants = key != "left" && !(key != "right" && is_open);
                    if wants != is_open {
                        self.toggle(group, cx);
                    }
                }
                // To the title of its group, as in any tree.
                Row::Item(..) if key == "left" => {
                    let is_title = |row: &Row| matches!(row, Row::Title { .. });
                    if let Some(title) = self.rows[..at].iter().rposition(is_title) {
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
            Some(row @ Row::Title { group, name, count, is_open, is_hidden }) => {
                let is_selected = self.is_selected(row);
                self.render_title(at, *group, name, *count, *is_open, *is_hidden, is_selected, cx)
            }
            Some(row @ Row::Item(group, item)) => {
                self.render_item(at, *group, item, self.is_selected(row), cx)
            }
            None => div().into_any_element(),
        };
        div().w_full().h(ui(ROW)).py(px(1.)).px(ui(8.)).child(row).into_any_element()
    }

    #[allow(clippy::too_many_arguments, reason = "the fields of the row")]
    fn render_title(
        &self,
        at: usize,
        group: Group,
        name: &str,
        count: usize,
        is_open: bool,
        is_hidden: bool,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let chevron = if is_open { AppIcon::ChevronDown } else { AppIcon::ChevronRight };
        let out = if is_hidden { ", fora do grafo" } else { "" };
        let row = h_flex()
            .id(("reference", at))
            .role(Role::TreeItem)
            .aria_label(format!("{name}, {count}{out}"))
            .aria_expanded(is_open)
            .size_full()
            .px(ui(8.))
            .gap(ui(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|row| row.bg(colors.hover))
            .when(is_selected, |row| row.bg(colors.selected))
            .when(is_hidden, |row| row.text_color(colors.secondary))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.choose(at, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.choose(at, cx);
                this.toggle(group, cx);
            }))
            .child(Icon::new(group.icon()).size(ui(16.)))
            .child(div().font_semibold().child(name.to_owned()))
            .child(div().flex_1().text_color(colors.secondary).child(count.to_string()))
            .when(is_hidden, |row| row.child(aside("fora do grafo", cx)))
            .child(Icon::new(chevron).size(ui(14.)).text_color(colors.secondary))
            .test_support();
        match group.target(name) {
            Some(target) => self.with_menu(row, &target, cx),
            None => row.into_any_element(),
        }
    }

    /// What a right click on the row offers.
    fn with_menu(
        &self,
        row: impl ParentElement + Styled + InteractiveElement + IntoElement + 'static,
        target: &Target,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let groups = menu::items(target, &self.around);
        if groups.is_empty() {
            return row.into_any_element();
        }
        let ask = self.ask(cx);
        row.context_menu(move |it, window, cx| {
            menu::build(it, &groups, true, ask.clone(), window, cx)
        })
        .into_any_element()
    }

    /// Hands to the window what a menu asks for.
    fn ask(&self, cx: &Context<Self>) -> impl Fn(Request, &mut App) + Clone + use<> {
        let this = cx.weak_entity();
        move |request, cx| {
            this.update(cx, |this, cx| {
                // The tooltip of the row would be over the menu that comes.
                this.has_menu |= matches!(request, Request::Drop { .. });
                cx.emit(ReferencesEvent::Ask(request));
            })
            .ok();
        }
    }

    fn render_item(
        &self,
        at: usize,
        group: Group,
        item: &Item,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let (folder, name) = item.parts();
        let (folder, name) = (SharedString::from(folder.to_owned()), name.to_owned());
        let icon = match group {
            Group::Local | Group::Worktrees if item.is_current => AppIcon::Checkmark,
            Group::Local => AppIcon::Branch,
            Group::Worktrees => AppIcon::Folder,
            _ => group.icon(),
        };
        let changed = (item.changed > 0).then(|| {
            let icon = sign_icon(AppIcon::Edit);
            h_flex().gap(ui(2.)).child(icon).child(item.changed.to_string())
        });
        let about = item.about();
        let row = h_flex()
            .id(("reference", at))
            .role(Role::TreeItem)
            .aria_label(item.label())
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.choose(at, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.focus_handle.focus(window, cx);
                this.choose(at, cx);
                if event.click_count() == 2 {
                    this.on_shortcut(Shortcut::Switch, cx);
                }
            }))
            .when(!self.has_menu, |row| {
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
                            .when(item.is_hidden, |name| name.text_color(colors.secondary))
                            .child(name),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .max_w(relative(0.5))
                    .gap(ui(6.))
                    .text_size(ui(12.))
                    .text_color(if item.is_current { colors.info_text } else { colors.secondary })
                    .children(
                        item.branch.clone().map(|it| div().flex_1().min_w_0().truncate().child(it)),
                    )
                    .children(changed)
                    .when(item.is_pinned, |signs| signs.child(sign_icon(AppIcon::Pin)))
                    .when(item.is_alone, |signs| {
                        signs.child(sign_icon(AppIcon::Filter).text_color(colors.accent))
                    })
                    .map(|it| match item.is_hidden {
                        true => it.child("fora do grafo"),
                        false => it.children(signs(item.sign, cx)),
                    }),
            );
        let row = match self.around.is_read_only {
            true => row,
            false => with_drag(row, &item.target, self.ask(cx)),
        };
        self.with_menu(row.test_support(), &item.target, cx)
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

/// Something small at the end of a row.
fn aside(text: &'static str, cx: &App) -> Div {
    div().flex_none().text_size(ui(12.)).text_color(colors(cx).secondary).child(text)
}

fn sign_icon(icon: AppIcon) -> Icon {
    Icon::new(icon).size(ui(12.))
}

/// How far a branch is from its server, or a submodule from the project.
fn signs(sign: Sign, cx: &App) -> Vec<AnyElement> {
    let icon = sign_icon;
    let distance = |arrow: AppIcon, number: usize| {
        let sign = || h_flex().gap(ui(2.)).child(icon(arrow)).child(number.to_string());
        (number > 0).then(|| sign().into_any_element())
    };
    match sign {
        Sign::None => Vec::new(),
        Sign::Moved(distance) => {
            let sign = h_flex().gap(ui(4.)).text_color(colors(cx).warning);
            let sign = sign.child(icon(AppIcon::ArrowSwap)).child(moved(distance));
            vec![sign.into_any_element()]
        }
        Sign::Same | Sign::InPlace => vec![icon(AppIcon::Checkmark).into_any_element()],
        Sign::Note(note) => vec![div().child(note).into_any_element()],
        Sign::Apart { ahead, behind } => {
            let signs = [distance(AppIcon::ArrowUp, ahead), distance(AppIcon::ArrowDown, behind)];
            signs.into_iter().flatten().collect()
        }
    }
}

/// What the menu of a row is about.
fn target(row: &Row) -> Option<Target> {
    match row {
        Row::Item(_, item) => Some(item.target.clone()),
        Row::Title { group, name, .. } => group.target(name),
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
                menu::with_shortcuts(div(), cx, Self::on_shortcut)
                    .id("references")
                    .key_context("References")
                    .role(Role::Tree)
                    .aria_label("Branches e tags")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .track_focus(&self.focus_handle)
                    .tab_index(0)
                    .on_key_down(cx.listener(Self::on_key))
                    .on_action(cx.listener(|this, _: &ShowContextMenu, _, cx| this.open_menu(cx)))
                    .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.has_menu = event.button == MouseButton::Right;
                        cx.notify();
                    }))
                    // The menu keeps the pointer for itself, so this is only after it closes.
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        if std::mem::take(&mut this.has_menu) {
                            cx.notify();
                        }
                    }))
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
