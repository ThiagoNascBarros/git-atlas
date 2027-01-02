//! A list of files that changed, in sections, one after the other or as a tree of folders.

mod menu;
mod rows;
mod selection;

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use gitatlas_core::tools::Toolbox;
use gitatlas_core::vcs::{
    engine::Ignore,
    git::{Change, ChangeKind, MergeSide},
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Render, Role,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, UniformListScrollHandle, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
        tooltip::Tooltip,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

pub(super) use self::selection::Reach;
use self::{
    rows::{Row, rows},
    selection::Selection,
};
use super::file::FileTab;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::icon_button,
};

const ROW: f32 = 28.;

/// What the files of a section are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionKind {
    /// What a commit changed.
    Commit,
    /// What is different between two points.
    Compared,
    Conflicts,
    Unstaged,
    Staged,
}

impl SectionKind {
    /// Of the files as they are now, and not of the history.
    fn is_local(self) -> bool {
        !matches!(self, Self::Commit | Self::Compared)
    }

    fn title(self) -> &'static str {
        match self {
            Self::Commit => "Arquivos",
            Self::Compared => "Arquivos diferentes",
            Self::Conflicts => "Com conflito",
            Self::Unstaged => "Não preparados",
            Self::Staged => "Preparados",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub kind: SectionKind,
    pub files: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// Show what changed in this file.
    Open(SectionKind, Change),
    /// Put these in the next commit.
    Stage(Vec<Change>),
    /// Take these out of it.
    Unstage(Vec<Change>),
    /// Leave these as they are staged.
    Discard(Vec<Change>),
    /// Git should not see these.
    Ignore(Vec<Ignore>),
    /// Take these out of the repository, but not out of the folder.
    Untrack(Vec<Change>),
    /// Solve the conflicts of this file.
    Resolve(PathBuf),
    /// These files, whole, as this side has them.
    TakeSide(Vec<Change>, MergeSide),
    /// Show the whole `.gitignore`.
    EditIgnore,
    /// Show the commits that changed this file, or who wrote each of its lines.
    Look(FileTab, SectionKind, Change),
    /// Solve the conflicts of this file in the program for that.
    Merge(PathBuf),
    /// Compare its versions in the program for that.
    Compare(SectionKind, Change),
    /// Open it as it is in the folder, in the editor of the user.
    Edit(PathBuf),
}

pub struct FilesView {
    sections: Vec<Section>,
    as_tree: bool,
    closed: HashSet<(SectionKind, PathBuf)>,
    rows: Vec<Row>,
    selection: Selection,
    is_read_only: bool,
    /// The other programs of the user.
    tools: Toolbox,
    /// The tooltip of a row would be over its menu.
    has_menu: bool,
    scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
}

impl EventEmitter<FilesEvent> for FilesView {}

impl FilesView {
    pub fn new(as_tree: bool, cx: &mut Context<Self>) -> Self {
        Self {
            sections: Vec::new(),
            as_tree,
            closed: HashSet::new(),
            rows: Vec::new(),
            selection: Selection::default(),
            is_read_only: false,
            tools: Toolbox::default(),
            has_menu: false,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn selected(&self) -> Option<&(SectionKind, PathBuf)> {
        self.selection.lead()
    }

    pub fn set(&mut self, sections: Vec<Section>, cx: &mut Context<Self>) {
        if sections != self.sections {
            self.sections = sections;
            self.selection.keep_existing(&self.sections);
            self.update_rows(cx);
        }
    }

    pub fn set_as_tree(&mut self, as_tree: bool, cx: &mut Context<Self>) {
        if as_tree != self.as_tree {
            self.as_tree = as_tree;
            self.update_rows(cx);
        }
    }

    pub fn set_tools(&mut self, tools: Toolbox, cx: &mut Context<Self>) {
        self.tools = tools;
        cx.notify();
    }

    pub fn unselect(&mut self, cx: &mut Context<Self>) {
        self.selection.clear();
        cx.notify();
    }

    fn update_rows(&mut self, cx: &mut Context<Self>) {
        self.rows = rows(&self.sections, self.as_tree, &self.closed);
        cx.notify();
    }

    fn file(&self, section: usize, index: usize) -> Option<(SectionKind, &Change)> {
        let section = self.sections.get(section)?;
        Some((section.kind, section.files.get(index)?))
    }

    fn open(&mut self, section: usize, index: usize, reach: Reach, cx: &mut Context<Self>) {
        let Some(content) = self.sections.get(section) else { return };
        let Some(change) = content.files.get(index).cloned() else { return };
        let shown = self.rows.iter().filter_map(|row| match row {
            Row::File { section: of, index, .. } if *of == section => {
                Some(content.files.get(*index)?.path.as_path())
            }
            _ => None,
        });
        let shown: Vec<_> = shown.collect();
        if self.selection.pick(content.kind, &change.path, reach, &shown) {
            cx.emit(FilesEvent::Open(content.kind, change));
        }
        cx.notify();
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.is_read_only = is_read_only;
        cx.notify();
    }

    /// Whether the files of this section can go to the other one.
    fn can_move(&self, kind: SectionKind) -> bool {
        kind.is_local() && !self.is_read_only
    }

    /// Stages what is not, and the other way around.
    fn move_files(&self, kind: SectionKind, files: Vec<Change>, cx: &mut Context<Self>) {
        if files.is_empty() || !self.can_move(kind) {
            return;
        }
        cx.emit(match kind {
            SectionKind::Staged => FilesEvent::Unstage(files),
            _ => FilesEvent::Stage(files),
        });
    }

    /// Only what is not staged: of what is, there would be nothing left to go back to.
    fn can_discard(&self, kind: SectionKind) -> bool {
        kind == SectionKind::Unstaged && !self.is_read_only
    }

    fn discard(&self, kind: SectionKind, files: Vec<Change>, cx: &mut Context<Self>) {
        if !files.is_empty() && self.can_discard(kind) {
            cx.emit(FilesEvent::Discard(files));
        }
    }

    /// The first of them is what shows.
    fn resolve(&self, kind: SectionKind, files: &[Change], cx: &mut Context<Self>) {
        if let (SectionKind::Conflicts, Some(file)) = (kind, files.first()) {
            cx.emit(FilesEvent::Resolve(file.path.clone()));
        }
    }

    /// The selected files and where they are.
    pub fn selected_files(&self) -> Option<(SectionKind, Vec<Change>)> {
        let (kind, _) = self.selection.lead()?;
        let section = self.sections.iter().find(|it| it.kind == *kind)?;
        let files = section.files.iter().filter(|it| self.selection.has(*kind, &it.path));
        Some((*kind, files.cloned().collect()))
    }

    fn toggle(&mut self, section: usize, folder: &Path, cx: &mut Context<Self>) {
        let Some(section) = self.sections.get(section) else { return };
        let key = (section.kind, folder.to_path_buf());
        if !self.closed.remove(&key) {
            self.closed.insert(key);
        }
        self.update_rows(cx);
    }

    fn is_selected(&self, kind: SectionKind, path: &Path) -> bool {
        self.selection.has(kind, path)
    }

    /// The arrows go from file to file, over the titles and the folders.
    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let goes_down = match event.keystroke.key.as_str() {
            "up" => false,
            "down" => true,
            key @ ("space" | "delete" | "enter") => {
                cx.stop_propagation();
                let Some((kind, files)) = self.selected_files() else { return };
                return match key {
                    "enter" => self.resolve(kind, &files, cx),
                    "space" => self.move_files(kind, files, cx),
                    _ => self.discard(kind, files, cx),
                };
            }
            _ => return,
        };
        cx.stop_propagation();
        let files = self.rows.iter().enumerate().filter_map(|(at, row)| match row {
            Row::File { section, index, .. } => Some((at, *section, *index)),
            _ => None,
        });
        let files: Vec<_> = files.collect();
        let current = files.iter().position(|(_, section, index)| {
            let file = self.file(*section, *index);
            let lead = self.selection.lead();
            let is_lead =
                |kind, path: &PathBuf| lead.is_some_and(|it| it.0 == kind && it.1 == *path);
            file.is_some_and(|(kind, change)| is_lead(kind, &change.path))
        });
        let to = match (current, goes_down) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(files.len() - 1),
            (Some(at), false) => at.saturating_sub(1),
        };
        if let Some((at, section, index)) = files.get(to) {
            let reach = if event.keystroke.modifiers.shift { Reach::UpTo } else { Reach::Alone };
            self.open(*section, *index, reach, cx);
            self.scroll.scroll_to_item(*at, ScrollStrategy::Nearest);
        }
    }

    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = match self.rows.get(at) {
            Some(Row::Title(section)) => return self.render_title(*section, cx),
            Some(Row::Folder { section, path, name, depth, is_open }) => {
                self.render_folder(at, *section, path, name, *depth, *is_open, cx)
            }
            Some(Row::File { section, index, depth }) => {
                self.render_file(at, *section, *index, *depth, cx)
            }
            None => div().h(ui(ROW)).into_any_element(),
        };
        // The margins, so that the row itself can fill the rest.
        div().w_full().px(ui(6.)).child(row).into_any_element()
    }

    fn render_title(&self, section: usize, cx: &mut Context<Self>) -> AnyElement {
        let is_first = section == 0;
        let Some(section) = self.sections.get(section) else { return div().into_any_element() };
        let (colors, kind) = (colors(cx), section.kind);
        // A conflict needs someone to look at it, so there is no button for all of them.
        let can_move = self.can_move(kind) && kind != SectionKind::Conflicts;
        let button = (can_move && !section.files.is_empty()).then(|| {
            let label = format!("{} tudo", verb(kind));
            Button::new(("move-all", kind as usize))
                .ghost()
                .small()
                .h(ui(24.))
                .accessibility_label(label.clone())
                .child(
                    div()
                        .text_size(ui(12.))
                        .font_weight(gpui_kit::FontWeight::NORMAL)
                        .text_color(colors.text)
                        .child(label),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let content = this.sections.iter().find(|section| section.kind == kind);
                    let files = content.map(|content| content.files.clone());
                    this.move_files(kind, files.unwrap_or_default(), cx);
                }))
        });
        h_flex()
            .h(ui(ROW))
            .w_full()
            .px(ui(12.))
            .gap(ui(8.))
            .text_size(ui(12.))
            .font_semibold()
            .text_color(colors.secondary)
            .when(!is_first, |title| title.border_t_1().border_color(colors.border))
            .child(div().when(can_move, |it| it.flex_1()).child(section.kind.title()))
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    .child(section.files.len().to_string()),
            )
            .children(button)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments, reason = "the fields of the row")]
    fn render_folder(
        &self,
        at: usize,
        section: usize,
        path: &Path,
        name: &str,
        depth: usize,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let path = path.to_path_buf();
        let kind = self.sections.get(section).map_or(SectionKind::Commit, |section| section.kind);
        let label = format!("{} a pasta {name}", verb(kind));
        let can_move = self.can_move(kind) && kind != SectionKind::Conflicts;
        let button = can_move.then(|| {
            let path = path.clone();
            icon_button(("move", at), move_icon(kind), label).on_click(cx.listener(
                move |this, _, _, cx| {
                    let Some(content) = this.sections.get(section) else { return };
                    let files = content.files.iter().filter(|it| it.path.starts_with(&path));
                    this.move_files(content.kind, files.cloned().collect(), cx);
                },
            ))
        });
        let chevron = if is_open { AppIcon::ChevronDown } else { AppIcon::ChevronRight };
        self.row(at, depth, false, cx)
            .aria_label(format!("Pasta {name}"))
            .aria_expanded(is_open)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(section, &path, cx)))
            .child(Icon::new(chevron).size(ui(12.)).text_color(colors.secondary))
            .child(Icon::new(AppIcon::Folder).size(ui(14.)).text_color(colors.secondary))
            .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
            .children(button)
            .test_support()
            .into_any_element()
    }

    fn render_file(
        &self,
        at: usize,
        section: usize,
        index: usize,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((kind, change)) = self.file(section, index) else {
            return div().h(ui(ROW)).into_any_element();
        };
        let secondary = colors(cx).secondary;
        let name = SharedString::from(file_name(&change.path));
        let folder = change.path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let folder = folder.filter(|_| !self.as_tree).map(|it| it.display().to_string());
        let full = match &change.original {
            Some(original) => format!("{} → {}", original.display(), change.path.display()),
            None => change.path.display().to_string(),
        };
        // The button of a selected file is for all of them, and says so.
        let others = match self.is_selected(kind, &change.path) {
            true if self.selection.len() > 1 => format!(" e mais {}", self.selection.len() - 1),
            _ => String::new(),
        };
        let label = match kind {
            SectionKind::Conflicts => format!("Marcar {name}{others} como resolvido"),
            _ => format!("{} {name}{others}", verb(kind)),
        };
        let button = self.can_move(kind).then(|| {
            icon_button(("move", at), move_icon(kind), label).on_click(cx.listener(
                move |this, _, _, cx| {
                    let Some(content) = this.sections.get(section) else { return };
                    let Some(change) = content.files.get(index) else { return };
                    let files = this.selection.with(content, change);
                    this.move_files(content.kind, files, cx);
                },
            ))
        });
        let is_selected = self.is_selected(kind, &change.path);
        let group = SharedString::from(format!("file-{at}"));
        let discard = self.can_discard(kind).then(|| {
            let button =
                icon_button(("discard", at), AppIcon::Undo, format!("Descartar {name}{others}"));
            let button = button.on_click(cx.listener(move |this, _, _, cx| {
                let Some(content) = this.sections.get(section) else { return };
                let Some(change) = content.files.get(index) else { return };
                this.discard(content.kind, this.selection.with(content, change), cx);
            }));
            // Only with the pointer or the selection there, or else the list would be all buttons.
            div()
                .flex_none()
                .when(!is_selected, |it| {
                    it.opacity(0.).group_hover(group.clone(), |it| it.opacity(1.))
                })
                .child(button)
        });
        let row = self
            .row(at, depth, is_selected, cx)
            .group(group)
            .aria_label(format!("{} {name}", kind_name(change.kind)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.focus_handle.focus(window, cx);
                this.open(section, index, event.modifiers().into(), cx);
                // The arrows only show the differences: this is another screen.
                let selected = this.selected_files().filter(|(_, files)| files.len() == 1);
                if let Some((kind, files)) = selected {
                    this.resolve(kind, &files, cx);
                }
            }))
            .when(!self.has_menu, |row| {
                row.tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
            })
            .child(
                div()
                    .flex_none()
                    .w(ui(12.))
                    .text_center()
                    .text_size(ui(11.))
                    .font_semibold()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(kind_color(change.kind, cx))
                    .child(change.kind.letter()),
            )
            .child(div().flex_none().max_w_full().truncate().child(name))
            .child(div().flex_1().min_w_0().truncate().text_color(secondary).children(folder))
            .children(discard)
            .children(button)
            .test_support();
        let Some(content) = self.sections.get(section) else { return row.into_any_element() };
        let (this, files) = (cx.weak_entity(), self.selection.with(content, change));
        let (tools, can_write) = (self.tools.clone(), !self.is_read_only);
        if menu::items(kind, &files, &tools, can_write).is_empty() {
            return row.into_any_element();
        }
        row.context_menu(move |menu, _, _| {
            menu::build(menu, menu::items(kind, &files, &tools, can_write), &this)
        })
        .into_any_element()
    }

    fn row(
        &self,
        at: usize,
        depth: usize,
        is_selected: bool,
        cx: &App,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let colors = colors(cx);
        h_flex()
            .id(("file", at))
            .role(Role::Row)
            .aria_selected(is_selected)
            .h(ui(ROW))
            .w_full()
            .pl(ui(6. + depth as f32 * 16.))
            .pr(ui(6.))
            .gap(ui(6.))
            .rounded(px(6.))
            .overflow_hidden()
            .when(is_selected, |row| row.bg(colors.selected))
            .when(!is_selected, |row| row.hover(|row| row.bg(colors.hover)))
    }
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn verb(kind: SectionKind) -> &'static str {
    if kind == SectionKind::Staged { "Retirar" } else { "Preparar" }
}

fn move_icon(kind: SectionKind) -> AppIcon {
    match kind {
        SectionKind::Staged => AppIcon::Dismiss,
        SectionKind::Conflicts => AppIcon::Checkmark,
        _ => AppIcon::Add,
    }
}

/// The letter of a change is short, so its name goes to who listens to the screen.
pub fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Modified => "Modificado",
        ChangeKind::Added | ChangeKind::Untracked => "Novo",
        ChangeKind::Deleted => "Apagado",
        ChangeKind::Renamed => "Renomeado",
        ChangeKind::Conflicted => "Conflito",
    }
}

pub fn kind_color(kind: ChangeKind, cx: &App) -> Hsla {
    let colors = colors(cx);
    match kind {
        ChangeKind::Modified => colors.warning,
        ChangeKind::Added | ChangeKind::Untracked => colors.success,
        ChangeKind::Deleted => colors.danger,
        ChangeKind::Renamed => colors.info,
        ChangeKind::Conflicted => colors.conflict,
    }
}

impl Render for FilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("files")
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .on_key_down(cx.listener(Self::on_key))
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
            .child(
                uniform_list(
                    "file-rows",
                    self.rows.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        range.map(|at| this.render_row(at, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
    }
}
