//! The files that Git could not join: the two sides on top, the result below, and the list of them.

mod content;
mod files;
mod result;
mod rows;
mod sides;
mod whole;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use gitatlas_core::{
    tools::Tool,
    vcs::git::{Change, ConflictFile, ConflictKind, Merge, MergeSide, RegionKind, Status},
};
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, UniformListScrollHandle,
    Window,
    component::{
        Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{self, EditorState},
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

pub use self::content::{ConflictContent, Note};
use self::{
    content::{Body, Text, fresh},
    result::ResultPane,
    rows::{Row, rows},
};
use crate::{
    actions::{NextConflict, PreviousConflict, Undo},
    assets::AppIcon,
    text::count,
    theme::{colors, ui},
    views::widgets::{card, empty, icon_button},
};

/// The width of the list of files.
const FILES: f32 = 256.;
/// Lines left above a conflict when going to it.
const LINES_ABOVE: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictsEvent {
    /// Show this file.
    Open(PathBuf),
    /// What was solved until now, with the markers of Git around the rest.
    Draft(Arc<ConflictFile>, String),
    /// The file is this, and has no conflicts any more.
    Solve(Arc<ConflictFile>, String),
    /// The whole file as this side has it.
    TakeSide(PathBuf, MergeSide),
    Delete(PathBuf),
    /// Solve it in this program.
    OpenIn(PathBuf, Tool),
    /// Choose the programs.
    Tools,
    /// Go back to the history.
    Leave,
}

struct Open {
    file: Arc<ConflictFile>,
    body: Body,
    rows: Vec<Row>,
    /// The region the arrows went to.
    at: Option<usize>,
    /// Something was picked or written since it was opened.
    is_touched: bool,
    /// Another program changed the file, and what was solved here is of the one before.
    is_outdated: bool,
}

pub struct ConflictsView {
    conflicted: Vec<Change>,
    others: Vec<Change>,
    notes: HashMap<PathBuf, Note>,
    selected: Option<PathBuf>,
    open: Option<Open>,
    /// Made when it is first drawn, because it needs the window.
    result: Option<ResultPane>,
    shows_base: bool,
    is_read_only: bool,
    is_solving: bool,
    /// The programs of the user that also solve conflicts.
    tools: Vec<Tool>,
    scroll: UniformListScrollHandle,
    /// How far the lines went to the left, in all of the sides.
    across: ScrollHandle,
    files_scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
}

impl EventEmitter<ConflictsEvent> for ConflictsView {}

impl ConflictsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            conflicted: Vec::new(),
            others: Vec::new(),
            notes: HashMap::new(),
            selected: None,
            open: None,
            result: None,
            shows_base: false,
            is_read_only: false,
            is_solving: false,
            tools: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            across: ScrollHandle::new(),
            files_scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_status(&mut self, status: &Status, cx: &mut Context<Self>) {
        let is_waiting = |change: &Change| status.conflicts.iter().any(|it| it.path == change.path);
        self.conflicted = status.conflicts.clone();
        let others = status.staged.iter().chain(&status.changes);
        self.others = others.filter(|it| !is_waiting(it)).cloned().collect();
        self.others.sort_by(|a, b| a.path.cmp(&b.path));
        self.others.dedup_by(|a, b| a.path == b.path);
        self.notes.retain(|path, _| status.conflicts.iter().any(|it| it.path == *path));
        cx.notify();
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.is_read_only = is_read_only;
        cx.notify();
    }

    pub fn set_tools(&mut self, tools: Vec<Tool>, cx: &mut Context<Self>) {
        self.tools = tools;
        cx.notify();
    }

    /// The files the list says nothing about yet.
    pub fn unknown(&self) -> Vec<PathBuf> {
        let paths = self.conflicted.iter().map(|it| &it.path);
        paths.filter(|path| !self.notes.contains_key(*path)).cloned().collect()
    }

    pub fn add_notes(&mut self, notes: Vec<(PathBuf, Note)>, cx: &mut Context<Self>) {
        for (path, note) in notes {
            self.notes.entry(path).or_insert(note);
        }
        cx.notify();
    }

    /// It is another operation, or another step of it: what is known about the files is old.
    pub fn forget_notes(&mut self) {
        self.notes.clear();
    }

    pub fn selected(&self) -> Option<&PathBuf> {
        self.selected.as_ref()
    }

    pub fn open_file(&self) -> Option<&Arc<ConflictFile>> {
        self.open.as_ref().map(|open| &open.file)
    }

    pub fn merge(&self) -> Option<&Merge> {
        self.text().map(|text| &text.merge)
    }

    pub fn result(&self) -> Option<&Entity<EditorState>> {
        self.result.as_ref().map(|pane| &pane.editor)
    }

    /// What was solved here goes beyond what the file has.
    pub fn has_progress(&self) -> bool {
        self.text().is_some_and(|text| text.merge != text.in_file)
    }

    /// What to show after the file on screen was solved. `None` when it still waits, or when
    /// there are no more.
    pub fn next_to_open(&self) -> Option<PathBuf> {
        let paths = || self.conflicted.iter().map(|it| &it.path);
        let selected = self.selected.as_ref();
        if paths().any(|path| Some(path) == selected) {
            return None;
        }
        paths().find(|path| Some(*path) > selected).or_else(|| paths().next()).cloned()
    }

    /// The one that is coming. The last one stays on screen until it arrives.
    pub fn select(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.selected = Some(path);
        cx.notify();
    }

    pub fn show(&mut self, content: ConflictContent, cx: &mut Context<Self>) {
        let ConflictContent { file, body } = content;
        let note = match &body {
            Body::Text(text) => Note::Conflicts(text.merge.pending()),
            _ => Note::new(&file, None),
        };
        self.notes.insert(file.path.clone(), note);
        self.selected = Some(file.path.clone());
        let mut open =
            Open { file, body, rows: Vec::new(), at: None, is_touched: false, is_outdated: false };
        open.arrange(self.shows_base);
        self.open = Some(open);
        self.result = None;
        self.is_solving = false;
        cx.notify();
    }

    /// There is no file to show.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        (self.open, self.result, self.selected) = (None, None, None);
        cx.notify();
    }

    pub fn set_outdated(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.is_outdated = true;
            cx.notify();
        }
    }

    /// It could not be solved.
    pub fn failed(&mut self, cx: &mut Context<Self>) {
        self.is_solving = false;
        cx.notify();
    }

    fn text(&self) -> Option<&Text> {
        match &self.open.as_ref()?.body {
            Body::Text(text) => Some(text),
            _ => None,
        }
    }

    fn text_mut(&mut self) -> Option<&mut Text> {
        match &mut self.open.as_mut()?.body {
            Body::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Changes the merge and writes its result.
    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Merge),
    ) {
        if self.is_read_only {
            return;
        }
        let Some(text) = self.text_mut() else { return };
        change(&mut text.merge);
        let written = text.merge.text();
        if let Some(pane) = &self.result {
            pane.write(&written, window, cx);
        }
        self.changed(cx);
    }

    /// The user wrote in the result.
    fn after_edit(&mut self, cx: &mut Context<Self>) {
        let Some(written) = self.result.as_ref().map(|it| it.editor.read(cx).value()) else {
            return;
        };
        let Some(text) = self.text_mut() else { return };
        if *written != text.merge.text() {
            text.merge.set_text(&written);
            self.changed(cx);
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let (Body::Text(text), ConflictKind::Text(_)) = (&open.body, &open.file.kind) else {
            return;
        };
        let names = &open.file.names;
        let draft = text.merge.marked_text(&names.current, "base", &names.incoming);
        open.is_touched = true;
        self.notes.insert(open.file.path.clone(), Note::Conflicts(text.merge.pending()));
        if let Some(pane) = &self.result {
            pane.mark(&text.merge, cx);
        }
        cx.emit(ConflictsEvent::Draft(open.file.clone(), draft));
        cx.notify();
    }

    /// Takes away all that was solved.
    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        if let ConflictKind::Text(versions) = &open.file.kind {
            let merge = fresh(versions);
            self.change(window, cx, |it| *it = merge);
        }
    }

    fn solve(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let Body::Text(text) = &open.body else { return };
        if text.merge.pending() > 0 || self.is_solving || self.is_read_only {
            return;
        }
        cx.emit(ConflictsEvent::Solve(open.file.clone(), text.merge.text()));
        self.is_solving = true;
        cx.notify();
    }

    fn set_shows_base(&mut self, shows: bool, cx: &mut Context<Self>) {
        self.shows_base = shows;
        if let Some(open) = &mut self.open {
            open.arrange(shows);
        }
        cx.notify();
    }

    /// Goes to the next or the previous conflict that waits, or to any when none does.
    pub fn step(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let Some(merge) = self.merge() else { return };
        let is_done = merge.pending() == 0;
        let places = merge.conflicts().filter(|(_, region)| is_done || region.is_pending());
        let places: Vec<_> = places.map(|(index, _)| index).collect();
        let at = open.at;
        let target = match next {
            true => places.iter().find(|index| at.is_none_or(|at| **index > at)).or(places.first()),
            false => {
                let before = |index: &&usize| at.is_some_and(|at| **index < at);
                places.iter().rev().find(before).or(places.last())
            }
        };
        if let Some(target) = target {
            self.go_to(*target, cx);
        }
    }

    fn go_to(&mut self, region: usize, cx: &mut Context<Self>) {
        let Some(line) = self.merge().map(|merge| merge.regions()[region].result.start) else {
            return;
        };
        let Some(open) = &mut self.open else { return };
        open.at = Some(region);
        let is_title = |row: &Row| matches!(row, Row::Title { region: it, .. } if *it == region);
        let row = open.rows.iter().position(is_title).unwrap_or_default();
        self.scroll.scroll_to_item_strict(row.saturating_sub(LINES_ABOVE), ScrollStrategy::Top);
        if let Some(pane) = &self.result {
            pane.go_to(line, cx);
        }
        cx.notify();
    }

    /// What was picked here goes back first, and then what was done to the repository.
    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_touched = self.open.as_ref().is_some_and(|open| open.is_touched);
        match &self.result {
            Some(pane) if is_touched => {
                let focus = pane.editor.focus_handle(cx);
                focus.dispatch_action(&input::Undo, window, cx);
            }
            _ => cx.propagate(),
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "f8" if !keystroke.modifiers.control => self.step(!keystroke.modifiers.shift, cx),
            "escape" => cx.emit(ConflictsEvent::Leave),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_result(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_new = self.result.is_none();
        if let (true, Some(open)) = (is_new, &self.open)
            && let Body::Text(text) = &open.body
        {
            let pane = ResultPane::new(&open.file.path, &text.merge, window, cx);
            self.result = Some(pane);
            // It has no size until it is drawn, and then it can go somewhere.
            let first = text.merge.conflicts().find(|(_, region)| region.is_pending());
            if let Some((region, _)) = first {
                cx.on_next_frame(window, move |this, _, cx| this.go_to(region, cx));
            }
        }
        let colors = colors(cx);
        let path = self.open_file().map(|file| file.path.display().to_string());
        let (all, pending) =
            self.merge().map_or((0, 0), |merge| (merge.conflicts().count(), merge.pending()));
        let solved = format!("{} de {}", all - pending, count(all, "resolvido", "resolvidos"));
        let is_read_only = self.is_read_only;
        card("conflict-result", "Resultado", cx)
            .child(
                pane_title("Resultado", path.unwrap_or_default(), cx)
                    .child(
                        div()
                            .id("solved-conflicts")
                            .aria_label(solved.clone())
                            .flex_none()
                            .text_color(if pending == 0 {
                                colors.success
                            } else {
                                colors.secondary
                            })
                            .child(solved)
                            .test_support(),
                    )
                    .child(
                        icon_button(
                            "previous-conflict",
                            crate::assets::AppIcon::ArrowUp,
                            "Conflito anterior (Alt+↑)",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
                    )
                    .child(
                        icon_button(
                            "next-conflict",
                            crate::assets::AppIcon::ArrowDown,
                            "Próximo conflito (Alt+↓)",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(colors.editor)
                    .children(self.result.as_ref().map(|pane| pane.render(is_read_only, cx))),
            )
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pending = self.merge().map_or(0, Merge::pending);
        let is_locked = self.is_read_only || self.is_solving;
        let missing = count(pending, "conflito espera", "conflitos esperam");
        card("conflict-actions", "Ações do arquivo", cx).flex_none().h(ui(46.)).child(
            h_flex()
                .size_full()
                .px(ui(12.))
                .gap(ui(8.))
                .child(
                    Checkbox::new("shows-base")
                        .label("Mostrar a base")
                        .checked(self.shows_base)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_shows_base(*checked, cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(colors(cx).secondary)
                        .child("Marque o trecho inteiro ou só as linhas que quer"),
                )
                .children(self.render_tools(is_locked, cx))
                .child(
                    Button::new("restart-file")
                        .ghost()
                        .small()
                        .label("Recomeçar arquivo")
                        .disabled(is_locked)
                        .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx))),
                )
                .child(
                    Button::new("mark-solved")
                        .primary()
                        .small()
                        .label("Marcar como resolvido")
                        .disabled(is_locked || pending > 0)
                        .when(pending > 0, |it| it.tooltip(format!("{missing} uma escolha")))
                        .on_click(cx.listener(|this, _, _, cx| this.solve(cx))),
                ),
        )
    }

    fn render_tools(
        &self,
        is_locked: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let path = self.open.as_ref()?.file.path.clone();
        let (tools, this) = (self.tools.clone(), cx.weak_entity());
        let button = Button::new("open-in").ghost().small().label("Abrir em…").disabled(is_locked);
        Some(button.dropdown_menu(move |menu, _, _| {
            let item = |icon: AppIcon, label: String, event: ConflictsEvent| {
                let this = this.clone();
                PopupMenuItem::new(label).icon(icon).on_click(move |_, _, cx| {
                    this.update(cx, |_, cx| cx.emit(event.clone())).ok();
                })
            };
            let menu = tools.iter().fold(menu, |menu, tool| {
                let event = ConflictsEvent::OpenIn(path.clone(), tool.clone());
                menu.item(item(AppIcon::WindowNew, tool.name().to_owned(), event))
            });
            let menu = if tools.is_empty() { menu } else { menu.separator() };
            let label = "Escolher a ferramenta".to_owned();
            menu.item(item(AppIcon::Wrench, label, ConflictsEvent::Tools))
        }))
    }

    /// Another program changed the file, so what is on screen can't be saved.
    fn render_outdated(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let open = self.open.as_ref().filter(|open| open.is_outdated)?;
        let path = open.file.path.clone();
        let text = "Este arquivo mudou fora do GitAtlas. O que você resolveu aqui é do anterior.";
        let color = colors(cx).warning;
        Some(
            h_flex()
                .flex_none()
                .px(ui(12.))
                .py(ui(6.))
                .gap(ui(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(color)
                .bg(colors(cx).panel)
                .child(div().id("outdated").aria_label(text).flex_1().child(text).test_support())
                .child(
                    Button::new("read-again")
                        .outline()
                        .small()
                        .label("Usar o arquivo de agora")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ConflictsEvent::Open(path.clone()));
                        })),
                ),
        )
    }
}

impl Open {
    fn arrange(&mut self, shows_base: bool) {
        if let Body::Text(text) = &self.body {
            self.rows = rows(&text.merge, shows_base);
        }
    }
}

/// What the lines of a region say by their color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// A conflict that waits.
    Pending,
    Solved,
    /// Changed by one side only, or the same way by both.
    Joined,
}

impl Mark {
    fn of(region: &gitatlas_core::vcs::git::Region) -> Option<Self> {
        match region.kind {
            RegionKind::Same => None,
            RegionKind::Conflict if region.is_pending() => Some(Self::Pending),
            RegionKind::Conflict => Some(Self::Solved),
            _ => Some(Self::Joined),
        }
    }

    fn color(self, cx: &App) -> gpui_kit::Hsla {
        let colors = colors(cx);
        match self {
            Self::Pending => colors.conflict.opacity(0.16),
            Self::Solved => colors.success.opacity(0.16),
            Self::Joined => colors.info.opacity(0.1),
        }
    }
}

/// The strip over a pane: what it is and where it comes from.
fn pane_title(title: &'static str, about: String, cx: &App) -> gpui_kit::Div {
    let colors = colors(cx);
    h_flex()
        .flex_none()
        .h(ui(40.))
        .w_full()
        .px(ui(12.))
        .gap(ui(6.))
        .border_b_1()
        .border_color(colors.border)
        .child(div().flex_none().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
        .child(div().flex_1().min_w_0().truncate().text_color(colors.secondary).child(about))
}

impl Render for ConflictsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let gap = ui(6.);
        let content = match self.open.as_ref().map(|open| &open.body) {
            None => {
                let text = match self.conflicted.is_empty() {
                    true => "Nenhum arquivo em conflito.",
                    false => "Escolha um arquivo em conflito.",
                };
                card("conflict", "Conflito", cx).child(empty(text, cx)).into_any_element()
            }
            Some(Body::Text(_)) => v_flex()
                .size_full()
                .gap(gap)
                .children(self.render_outdated(cx))
                .child(div().flex_1().min_h_0().child(self.render_sides(cx)))
                .child(div().flex_1().min_h_0().child(self.render_result(window, cx)))
                .child(self.render_footer(cx))
                .into_any_element(),
            Some(_) => self.render_whole(cx).into_any_element(),
        };
        h_flex()
            .size_full()
            .items_stretch()
            .gap(gap)
            .key_context("Conflicts")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &NextConflict, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousConflict, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_key_down(cx.listener(Self::on_key))
            .child(div().flex_none().w(ui(FILES)).child(self.render_files(cx)))
            .child(div().flex_1().min_w_0().child(content))
    }
}
