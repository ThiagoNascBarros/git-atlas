//! The list of commits, with the graph beside it.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use gitatlas_core::vcs::git::{
    Commit, Edge, GraphRow, HistoryPage, Person, References, SearchQuery,
};
use gpui_kit::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PathBuilder, Pixels,
    Render, Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledText, TestSupportExt as _, UniformListScrollHandle, Window, canvas,
    component::{Icon, StyledExt as _, h_flex, scroll::ScrollableElement as _},
    div, point,
    prelude::FluentBuilder as _,
    px, size, uniform_list,
};
use jiff::Timestamp;

use crate::{
    assets::AppIcon,
    text::ago,
    theme::{colors, lane_color, ui, ui_px},
    views::{avatar::avatar, widgets::empty},
};

const ROW: f32 = 28.;
const LANE: f32 = 16.;
const NODE: f32 = 10.;
const STROKE: f32 = 2.;
/// The graph keeps the space the design gives it, and grows up to a point.
const GRAPH: (f32, f32) = (108., 220.);
/// More labels than this would leave no room for the message.
const MAX_LABELS: usize = 3;

/// What the panels around the history are about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// What no commit has yet.
    Local,
    /// By its hash.
    Commit(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryEvent {
    Select(Selection),
    /// Nobody chose it: what was selected is gone.
    Fall(Selection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LabelKind {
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
}

/// The names that point to each commit, with what is checked out first.
fn labels(references: &References) -> HashMap<String, Vec<Label>> {
    let mut labels: HashMap<String, Vec<Label>> = HashMap::new();
    let mut add = |hash: &str, text: String, kind| {
        labels.entry(hash.to_owned()).or_default().push(Label { text: text.into(), kind });
    };
    for branch in &references.local {
        let kind = if branch.is_current { LabelKind::Current } else { LabelKind::Local };
        add(&branch.hash, branch.name.clone(), kind);
    }
    if let Some(head) = references.head.as_ref().filter(|_| references.current().is_none()) {
        add(head, "HEAD".into(), LabelKind::Current);
    }
    for branch in &references.remote {
        add(&branch.hash, branch.full_name(), LabelKind::Remote);
    }
    for tag in &references.tags {
        add(&tag.hash, tag.name.clone(), LabelKind::Tag);
    }
    for stash in &references.stashes {
        add(&stash.hash, "stash".into(), LabelKind::Stash);
    }
    labels.values_mut().for_each(|labels| labels.sort_by_key(|label| label.kind));
    labels
}

/// What a search found, while it is on screen.
struct Search {
    query: SearchQuery,
    /// In the order of the list.
    found: Vec<String>,
    known: HashSet<String>,
}

pub struct HistoryView {
    /// How many files changed since the last commit, and the row that shows them.
    local: Option<(usize, GraphRow)>,
    commits: Vec<Commit>,
    rows: Vec<GraphRow>,
    lanes: usize,
    labels: HashMap<String, Vec<Label>>,
    selected: Option<Selection>,
    search: Option<Search>,
    is_loading: bool,
    scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
}

impl EventEmitter<HistoryEvent> for HistoryView {}

impl HistoryView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            local: None,
            commits: Vec::new(),
            rows: Vec::new(),
            lanes: 0,
            labels: HashMap::new(),
            selected: None,
            search: None,
            is_loading: true,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn commits(&self) -> &[Commit] {
        &self.commits
    }

    /// Who made the commits, starting with the newest ones, each once.
    pub fn people(&self) -> Vec<Person> {
        let mut known = HashSet::new();
        let new = self.commits.iter().filter(|commit| known.insert(&commit.email));
        let person = |it: &Commit| Person { name: it.author.clone(), email: it.email.clone() };
        new.map(person).collect()
    }

    pub fn selected(&self) -> Option<&Selection> {
        self.selected.as_ref()
    }

    pub fn has_local_changes(&self) -> bool {
        self.local.is_some()
    }

    /// Updates the names beside the commits, which stay the same.
    pub fn set_references(&mut self, references: &References, cx: &mut Context<Self>) {
        self.labels = labels(references);
        cx.notify();
    }

    /// Updates how many files the row of local changes tells, if there is one.
    pub fn set_local_files(&mut self, files: usize, cx: &mut Context<Self>) {
        if let Some((shown, _)) = &mut self.local
            && *shown != files
        {
            *shown = files;
            cx.notify();
        }
    }

    /// Starts the list over. The next pages go through [`Self::add_page`]. Who had scrolled goes on
    /// seeing the same commits, as long as they are in this page.
    pub fn set(
        &mut self,
        local: Option<(usize, GraphRow)>,
        page: HistoryPage,
        cx: &mut Context<Self>,
    ) {
        let top = self.top_row();
        let place = match self.at(top) {
            Some(Selection::Commit(hash)) if top > 0 => Some((hash, top, self.row_height())),
            _ => None,
        };
        self.lanes = local.as_ref().map_or(0, |(_, row)| row.width());
        self.local = local;
        self.commits.clear();
        self.rows.clear();
        self.is_loading = false;
        self.add_page(page, cx);
        if let Some((hash, before, height)) = place
            && let Some(index) = self.commits.iter().position(|commit| commit.hash == hash)
        {
            let handle = self.scroll.0.borrow().base_handle.clone();
            let mut offset = handle.offset();
            offset.y -= height * ((index + self.before()) as f32 - before as f32);
            handle.set_offset(offset);
        }
    }

    fn row_height(&self) -> Pixels {
        let count = self.commits.len() + self.before();
        let size = self.scroll.0.borrow().last_item_size;
        size.map_or(px(0.), |size| size.contents.height / count.max(1) as f32)
    }

    /// The first row in sight.
    pub fn top_row(&self) -> usize {
        let height = self.row_height();
        let offset = self.scroll.0.borrow().base_handle.offset().y;
        if height > px(0.) { (-offset / height).max(0.) as usize } else { 0 }
    }

    /// What is selected is in the list.
    pub fn has_selected(&self) -> bool {
        self.selected_row().is_some()
    }

    pub fn add_page(&mut self, page: HistoryPage, cx: &mut Context<Self>) {
        let widest = page.rows.iter().map(GraphRow::width).max().unwrap_or_default();
        self.lanes = self.lanes.max(widest);
        self.commits.extend(page.commits);
        self.rows.extend(page.rows);
        cx.notify();
    }

    pub fn select(&mut self, selection: Selection, cx: &mut Context<Self>) {
        self.selected = Some(selection.clone());
        cx.emit(HistoryEvent::Select(selection));
        cx.notify();
    }

    /// The local changes or, without any, what is checked out.
    pub fn select_first(&mut self, cx: &mut Context<Self>) {
        let is_head = |labels: &Vec<Label>| labels.iter().any(|it| it.kind == LabelKind::Current);
        let head = self.labels.iter().find(|(_, labels)| is_head(labels)).map(|(hash, _)| hash);
        let index = head.and_then(|head| self.commits.iter().position(|it| it.hash == *head));
        let row = if self.local.is_some() { Some(0) } else { index };
        if let Some((row, selection)) = row.and_then(|row| Some((row, self.at(row)?))) {
            self.selected = Some(selection.clone());
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
            cx.emit(HistoryEvent::Fall(selection));
            cx.notify();
        }
    }

    /// Selects a commit and brings it into sight. `false` when it is not in the list.
    pub fn go_to(&mut self, hash: &str, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.commits.iter().position(|commit| commit.hash == hash) else {
            return false;
        };
        self.select(Selection::Commit(hash.to_owned()), cx);
        self.scroll.scroll_to_item(index + self.before(), ScrollStrategy::Center);
        true
    }

    /// Starts to mark what a search finds. `None` ends it.
    pub fn set_search(&mut self, query: Option<SearchQuery>, cx: &mut Context<Self>) {
        self.search = query.map(|query| Search { query, found: Vec::new(), known: HashSet::new() });
        cx.notify();
    }

    pub fn add_found(&mut self, hashes: Vec<String>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let is_first = search.found.is_empty();
        search.known.extend(hashes.iter().cloned());
        search.found.extend(hashes);
        if is_first
            && let Some(first) = search.found.first()
            && let Some(index) = self.commits.iter().position(|commit| commit.hash == *first)
        {
            self.scroll.scroll_to_item(index + self.before(), ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub fn has_search(&self) -> bool {
        self.search.is_some()
    }

    pub fn found(&self) -> &[String] {
        self.search.as_ref().map(|search| search.found.as_slice()).unwrap_or_default()
    }

    /// Which of the commits found is selected.
    pub fn current_found(&self) -> Option<usize> {
        let Some(Selection::Commit(hash)) = &self.selected else { return None };
        let search = self.search.as_ref().filter(|search| search.known.contains(hash))?;
        search.found.iter().position(|it| it == hash)
    }

    /// Selects the next commit found after the selected row, or the previous one. After the last one
    /// comes the first.
    pub fn step_found(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        let is_found = |commit: &&Commit| search.known.contains(&commit.hash);
        let from = self.selected_row().and_then(|row| row.checked_sub(self.before()));
        let hash = match (next, from) {
            (true, from) => {
                let (before, after) = self.commits.split_at(from.map_or(0, |from| from + 1));
                after.iter().chain(before).find(is_found)
            }
            (false, from) => {
                let (before, after) = self.commits.split_at(from.unwrap_or(0));
                before.iter().rev().chain(after.iter().rev()).find(is_found)
            }
        };
        if let Some(hash) = hash.map(|commit| commit.hash.clone()) {
            self.go_to(&hash, cx);
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    /// How many rows come before the first commit.
    fn before(&self) -> usize {
        usize::from(self.local.is_some())
    }

    fn at(&self, row: usize) -> Option<Selection> {
        match row.checked_sub(self.before()) {
            None => Some(Selection::Local),
            Some(index) => Some(Selection::Commit(self.commits.get(index)?.hash.clone())),
        }
    }

    fn selected_row(&self) -> Option<usize> {
        match self.selected.as_ref()? {
            Selection::Local => self.local.is_some().then_some(0),
            Selection::Commit(hash) => {
                let index = self.commits.iter().position(|commit| commit.hash == *hash)?;
                Some(index + self.before())
            }
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let page = 20;
        let step = match event.keystroke.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -page,
            "pagedown" => page,
            "home" => isize::MIN,
            "end" => isize::MAX,
            _ => return,
        };
        cx.stop_propagation();
        let last = (self.commits.len() + self.before()).saturating_sub(1);
        let to = self.selected_row().map_or(0, |row| row.saturating_add_signed(step).min(last));
        if let Some(selection) = self.at(to) {
            self.select(selection, cx);
            self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        }
    }

    fn graph_width(&self) -> f32 {
        (self.lanes as f32 * LANE + 12.).clamp(GRAPH.0, GRAPH.1)
    }

    fn render_row(&self, at: usize, now: Timestamp, cx: &mut Context<Self>) -> AnyElement {
        let colors = colors(cx);
        let Some(selection) = self.at(at) else { return div().h(ui(ROW)).into_any_element() };
        let is_selected = self.selected.as_ref() == Some(&selection);
        let row = h_flex()
            .id(("commit", at))
            .role(Role::Row)
            .aria_selected(is_selected)
            .w_full()
            .h(ui(ROW))
            .pr(ui(12.))
            .gap(ui(8.))
            .when(is_selected, |row| row.bg(colors.selected))
            .when(!is_selected, |row| row.hover(|row| row.bg(colors.hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.select(selection.clone(), cx);
            }));
        let graph = |row: &GraphRow, is_loose: bool| {
            let drawing = drawing(row.clone(), is_loose, cx);
            div().flex_none().w(ui(self.graph_width())).h_full().overflow_hidden().child(drawing)
        };
        let Some(index) = at.checked_sub(self.before()) else {
            let Some((files, local)) = &self.local else { return row.into_any_element() };
            return row
                .aria_label("Alterações locais")
                .child(graph(local, true))
                .child(
                    div().flex_1().italic().text_color(colors.secondary).child("Alterações locais"),
                )
                .child(div().text_color(colors.secondary).child(format!("{files} arq.")))
                .test_support()
                .into_any_element();
        };
        let (Some(commit), Some(place)) = (self.commits.get(index), self.rows.get(index)) else {
            return row.into_any_element();
        };
        let labels = self.labels.get(&commit.hash).map(Vec::as_slice).unwrap_or_default();
        let is_stash = labels.iter().any(|label| label.kind == LabelKind::Stash);
        let hidden = labels.len().saturating_sub(MAX_LABELS);
        let labels: Vec<_> = labels
            .iter()
            .take(MAX_LABELS)
            .map(|label| render_label(label, lane_color(place.color, cx), cx).into_any_element())
            .collect();
        let search = self.search.as_ref();
        let is_found = search.is_some_and(|search| search.known.contains(&commit.hash));
        let marked = |text: &String, ranges: Vec<Range<usize>>| {
            let style =
                HighlightStyle { background_color: Some(colors.found), ..Default::default() };
            StyledText::new(text.clone())
                .with_highlights(ranges.into_iter().map(|range| (range, style)))
        };
        let query = search.filter(|_| is_found).map(|search| &search.query);
        let subject = query.map(|it| it.found_in(&commit.subject)).unwrap_or_default();
        let author = query.map(|it| it.found_in_author(&commit.author)).unwrap_or_default();
        let found = if is_found { ", encontrado" } else { "" };
        row.aria_label(format!("Commit: {}{found}", commit.subject))
            .relative()
            .when(search.is_some() && !is_found, |row| row.text_color(colors.faint))
            .when(is_found, |row| {
                // What was found may be in the rest of the message, where no word can be marked.
                let mark = div().absolute().left_0().top_0().bottom_0().w(px(3.));
                row.child(mark.bg(colors.warning))
            })
            .child(graph(place, is_stash))
            .children(labels)
            .when(hidden > 0, |row| {
                row.child(
                    div().flex_none().text_color(colors.secondary).child(format!("+{hidden}")),
                )
            })
            .child(div().flex_1().min_w(ui(80.)).truncate().child(marked(&commit.subject, subject)))
            .child(avatar(&commit.author, &commit.email, 20., cx))
            .child(
                div()
                    .flex_none()
                    .w(ui(110.))
                    .truncate()
                    .text_color(colors.secondary)
                    .child(marked(&commit.author, author)),
            )
            .child(
                div()
                    .flex_none()
                    .w(ui(64.))
                    .text_right()
                    .text_color(colors.secondary)
                    .child(ago(commit.time, now)),
            )
            .test_support()
            .into_any_element()
    }
}

impl Render for HistoryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.commits.len() + self.before();
        let message = match (count, self.is_loading) {
            (0, true) => Some("Lendo o histórico..."),
            (0, false) => Some("Nenhum commit ainda."),
            _ => None,
        };
        div()
            .id("history")
            .role(Role::Table)
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .on_key_down(cx.listener(Self::on_key))
            .children(message.map(|message| empty(message, cx)))
            .child(
                uniform_list(
                    "commits",
                    count,
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        let now = Timestamp::now();
                        range.map(|at| this.render_row(at, now, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
    }
}

/// A name that points to a commit, in the color of its line. What tells the kinds apart is the icon
/// and the fill, and not only the color.
fn render_label(label: &Label, lane: Hsla, cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let icon = match label.kind {
        LabelKind::Current | LabelKind::Local => AppIcon::Branch,
        LabelKind::Remote => AppIcon::Globe,
        LabelKind::Tag => AppIcon::Tag,
        LabelKind::Stash => AppIcon::Archive,
    };
    let chip = h_flex()
        .flex_none()
        .max_w(ui(200.))
        .h(ui(20.))
        .px(ui(6.))
        .gap(ui(4.))
        .rounded(px(3.))
        .border_1()
        .text_size(ui(11.))
        .line_height(ui(16.))
        .font_semibold()
        .child(Icon::new(icon).size(ui(12.)).flex_none())
        .child(div().min_w_0().truncate().child(label.text.clone()));
    match label.kind {
        LabelKind::Local => chip.bg(lane).border_color(lane).text_color(colors.on_fill),
        LabelKind::Current => {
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
        LabelKind::Tag => chip.bg(colors.raised).border_color(colors.border),
    }
}

/// One row of the graph. Lines go straight down, and turn at the row of the commit they leave or
/// reach. A loose one is not in any branch: a stash, or what no commit has yet.
fn drawing(row: GraphRow, is_loose: bool, cx: &App) -> impl IntoElement + use<> {
    let measure = |value: f32| f32::from(ui_px(value, cx));
    let (lane, stroke) = (measure(LANE), measure(STROKE));
    let radius = measure(NODE) / 2.;
    let background = colors(cx).editor;
    let color_of = |edge: &Edge| match *edge {
        Edge::Past { color, .. } | Edge::In { color, .. } | Edge::Out { color, .. } => {
            lane_color(color, cx)
        }
    };
    let edges: Vec<_> = row.edges.iter().map(|edge| (*edge, color_of(edge))).collect();
    let (column, color) = (row.column, lane_color(row.color, cx));
    let paint = move |bounds: Bounds<Pixels>, window: &mut Window| {
        let height = f32::from(bounds.size.height);
        let at = |column: usize, y: f32| {
            bounds.origin + point(px((column as f32 + 0.5) * lane + stroke * 2.), px(y))
        };
        let middle = height / 2.;
        let mut line = |from: (usize, f32), to: (usize, f32), color: Hsla, dashed: bool| {
            let mut path = PathBuilder::stroke(px(stroke));
            if dashed {
                path = path.dash_array(&[px(stroke), px(stroke)]);
            }
            path.move_to(at(from.0, from.1));
            if from.0 == to.0 {
                path.line_to(at(to.0, to.1));
            } else {
                let half = (from.1 + to.1) / 2.;
                path.cubic_bezier_to(at(to.0, to.1), at(from.0, half), at(to.0, half));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        for (edge, color) in &edges {
            match *edge {
                Edge::Past { column, .. } => line((column, 0.), (column, height), *color, false),
                Edge::In { column: from, .. } => {
                    line((from, 0.), (column, middle), *color, false);
                }
                Edge::Out { column: to, .. } => {
                    line((column, middle), (to, height), *color, is_loose);
                }
            }
        }
        let corner = at(column, middle) - point(px(radius), px(radius));
        let node = Bounds::new(corner, size(px(radius * 2.), px(radius * 2.)));
        let node = match is_loose {
            // Only its outline, in pieces.
            true => gpui_kit::quad(
                node,
                px(radius),
                background,
                px(stroke),
                color,
                gpui_kit::BorderStyle::Dashed,
            ),
            false => gpui_kit::fill(node, color).corner_radii(px(radius)),
        };
        window.paint_quad(node);
    };
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(bounds, window)).size_full()
}
