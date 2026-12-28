//! A list of files that changed, in sections, one after the other or as a tree of folders.

mod rows;

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use gitatlas_core::vcs::git::{Change, ChangeKind};
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, UniformListScrollHandle,
    Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _, h_flex, scroll::ScrollableElement as _,
        tooltip::Tooltip,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use self::rows::{Row, rows};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

const ROW: f32 = 28.;

/// What the files of a section are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionKind {
    /// What a commit changed.
    Commit,
    Conflicts,
    Unstaged,
    Staged,
}

impl SectionKind {
    fn title(self) -> &'static str {
        match self {
            Self::Commit => "Arquivos",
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
}

pub struct FilesView {
    sections: Vec<Section>,
    as_tree: bool,
    closed: HashSet<(SectionKind, PathBuf)>,
    rows: Vec<Row>,
    selected: Option<(SectionKind, PathBuf)>,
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
            selected: None,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn selected(&self) -> Option<&(SectionKind, PathBuf)> {
        self.selected.as_ref()
    }

    pub fn set(&mut self, sections: Vec<Section>, cx: &mut Context<Self>) {
        if sections != self.sections {
            self.sections = sections;
            self.update_rows(cx);
        }
    }

    pub fn set_as_tree(&mut self, as_tree: bool, cx: &mut Context<Self>) {
        if as_tree != self.as_tree {
            self.as_tree = as_tree;
            self.update_rows(cx);
        }
    }

    pub fn unselect(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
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

    fn open(&mut self, section: usize, index: usize, cx: &mut Context<Self>) {
        if let Some((kind, change)) = self.file(section, index) {
            let change = change.clone();
            self.selected = Some((kind, change.path.clone()));
            cx.emit(FilesEvent::Open(kind, change));
            cx.notify();
        }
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
        self.selected.as_ref().is_some_and(|(section, it)| *section == kind && it == path)
    }

    /// The arrows go from file to file, over the titles and the folders.
    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let goes_down = match event.keystroke.key.as_str() {
            "up" => false,
            "down" => true,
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
            file.is_some_and(|(kind, change)| self.is_selected(kind, &change.path))
        });
        let to = match (current, goes_down) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(files.len() - 1),
            (Some(at), false) => at.saturating_sub(1),
        };
        if let Some((at, section, index)) = files.get(to) {
            self.open(*section, *index, cx);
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
        let Some(section) = self.sections.get(section) else { return div().into_any_element() };
        let colors = colors(cx);
        h_flex()
            .h(ui(ROW))
            .w_full()
            .px(ui(12.))
            .gap(ui(8.))
            .text_size(ui(12.))
            .font_semibold()
            .text_color(colors.secondary)
            .child(section.kind.title())
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    .child(section.files.len().to_string()),
            )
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
        let chevron = if is_open { AppIcon::ChevronDown } else { AppIcon::ChevronRight };
        self.row(at, depth, false, cx)
            .aria_label(format!("Pasta {name}"))
            .aria_expanded(is_open)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(section, &path, cx)))
            .child(Icon::new(chevron).size(ui(12.)).text_color(colors.secondary))
            .child(Icon::new(AppIcon::Folder).size(ui(14.)).text_color(colors.secondary))
            .child(div().min_w_0().truncate().child(name.to_owned()))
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
        let name = change.path.file_name().unwrap_or(change.path.as_os_str()).to_string_lossy();
        let name = SharedString::from(name.into_owned());
        let folder = change.path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let folder = folder.filter(|_| !self.as_tree).map(|it| it.display().to_string());
        let full = match &change.original {
            Some(original) => format!("{} → {}", original.display(), change.path.display()),
            None => change.path.display().to_string(),
        };
        self.row(at, depth, self.is_selected(kind, &change.path), cx)
            .aria_label(format!("{} {name}", kind_name(change.kind)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.open(section, index, cx);
            }))
            .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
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
            .children(folder.map(|folder| {
                div().flex_1().min_w_0().truncate().text_color(secondary).child(folder)
            }))
            .test_support()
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

/// The letter of a change is short, so its name goes to who listens to the screen.
fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Modified => "Modificado",
        ChangeKind::Added | ChangeKind::Untracked => "Novo",
        ChangeKind::Deleted => "Apagado",
        ChangeKind::Renamed => "Renomeado",
        ChangeKind::Conflicted => "Conflito",
    }
}

fn kind_color(kind: ChangeKind, cx: &App) -> Hsla {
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
