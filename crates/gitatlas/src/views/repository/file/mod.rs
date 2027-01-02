//! One file in the place of the graph: who wrote each line, and the commits that changed it.

mod blame;
mod menu;
mod revisions;

use std::{
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use gitatlas_core::vcs::git::{Blame, FileRevision, FileVersion};
use gpui_kit::{
    AnyElement, Context, EventEmitter, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, UniformListScrollHandle, Window,
    component::{
        Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

pub use self::blame::BlameText;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::{choice, empty, icon_button},
};

/// The menu of revisions shows the newest ones. The history has them all.
const MOST_IN_MENU: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileTab {
    Blame,
    #[default]
    History,
}

/// Which file, and from where to look back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    pub start: FileVersion,
    /// In the last commit it had this other name.
    pub original: Option<PathBuf>,
    /// The folder has something that no commit has yet.
    pub is_changed: bool,
}

impl Subject {
    /// The name in the commit the history starts at.
    pub fn path_in_history(&self) -> &Path {
        self.original.as_ref().unwrap_or(&self.start.path)
    }
}

/// Lines of a version, that start at 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinesOf {
    pub version: FileVersion,
    pub lines: RangeInclusive<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileEvent {
    Close,
    /// Read who wrote this version.
    ReadBlame(FileVersion),
    /// Read the commits that changed the file.
    ReadHistory(Subject),
    /// Read only the ones that changed these lines.
    ReadLines(Subject, LinesOf),
    /// Tell about this commit, by its hash.
    Commit(String),
    /// And what it did to the file.
    Revision(Box<FileRevision>),
    /// Leave the file and find this commit in the graph.
    GoTo(String),
    CopyHash(String),
}

pub struct FileView {
    subject: Option<Subject>,
    tab: FileTab,
    /// What the blame is about.
    shown: FileVersion,
    /// `None` while it is not read.
    text: Option<BlameText>,
    /// The first one that was picked and the last one, from 0.
    picked: Option<(usize, usize)>,
    /// How far the code is to the left, as long lines go on.
    shift: f32,
    revisions: Option<Vec<FileRevision>>,
    /// With these, the history is only about them.
    lines: Option<(LinesOf, Option<Vec<FileRevision>>)>,
    chosen: Option<usize>,
    blame_scroll: UniformListScrollHandle,
    history_scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
    wants_focus: bool,
}

impl EventEmitter<FileEvent> for FileView {}

impl FileView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            subject: None,
            tab: FileTab::default(),
            shown: FileVersion::now(""),
            text: None,
            picked: None,
            shift: 0.,
            revisions: None,
            lines: None,
            chosen: None,
            blame_scroll: UniformListScrollHandle::new(),
            history_scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            wants_focus: false,
        }
    }

    pub fn subject(&self) -> Option<&Subject> {
        self.subject.as_ref()
    }

    pub fn tab(&self) -> FileTab {
        self.tab
    }

    pub fn shown(&self) -> &FileVersion {
        &self.shown
    }

    pub fn open(&mut self, subject: Subject, tab: FileTab, cx: &mut Context<Self>) {
        self.shown = subject.start.clone();
        (self.text, self.picked, self.shift) = (None, None, 0.);
        (self.revisions, self.lines, self.chosen) = (None, None, None);
        (self.tab, self.wants_focus) = (tab, true);
        cx.emit(FileEvent::ReadHistory(subject.clone()));
        if tab == FileTab::Blame {
            cx.emit(FileEvent::ReadBlame(self.shown.clone()));
        }
        self.subject = Some(subject);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.subject.take().is_some() {
            (self.text, self.revisions, self.lines) = (None, None, None);
            cx.notify();
        }
    }

    /// Something changed in the repository: reads again what depends on it, with what is on screen
    /// staying there until then.
    pub fn refresh(&mut self, is_changed: bool, cx: &mut Context<Self>) {
        let Some(subject) = &mut self.subject else { return };
        // A commit does not change.
        if subject.start.commit.is_some() {
            return;
        }
        subject.is_changed = is_changed;
        cx.emit(FileEvent::ReadHistory(subject.clone()));
        if self.tab == FileTab::Blame && self.shown.commit.is_none() {
            cx.emit(FileEvent::ReadBlame(self.shown.clone()));
        }
    }

    /// `version` is the last one that changed the file, up to the one that was asked for.
    pub fn set_blame(&mut self, version: FileVersion, text: BlameText, cx: &mut Context<Self>) {
        let last = text.len().saturating_sub(1);
        self.picked = self.picked.map(|(from, to)| (from.min(last), to.min(last)));
        self.shown = version;
        self.text = Some(text);
        cx.notify();
    }

    pub fn set_history(&mut self, revisions: Vec<FileRevision>, cx: &mut Context<Self>) {
        // The one that is chosen may have others before it now.
        if self.lines.is_none() {
            let hash = self.revision().map(|it| it.commit.hash.clone());
            self.chosen =
                hash.and_then(|hash| revisions.iter().position(|it| it.commit.hash == hash));
        }
        self.revisions = Some(revisions);
        cx.notify();
    }

    pub fn set_lines(&mut self, revisions: Vec<FileRevision>, cx: &mut Context<Self>) {
        if let Some((_, read)) = &mut self.lines {
            *read = Some(revisions);
            self.chosen = None;
            // What someone asked to see.
            self.choose(0, cx);
        }
    }

    pub fn show_tab(&mut self, tab: FileTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.wants_focus = true;
        if tab == FileTab::Blame && self.text.is_none() {
            cx.emit(FileEvent::ReadBlame(self.shown.clone()));
        }
        cx.notify();
    }

    /// Goes to who wrote the file as it was at another moment.
    pub fn show_version(&mut self, version: FileVersion, cx: &mut Context<Self>) {
        (self.text, self.picked) = (None, None);
        self.shown = version;
        self.show_tab(FileTab::Blame, cx);
    }

    /// The history of only the lines that are picked.
    pub fn show_lines(&mut self, cx: &mut Context<Self>) {
        let (Some(subject), Some(lines)) = (&self.subject, self.picked_lines()) else { return };
        let lines = LinesOf { version: self.shown.clone(), lines };
        cx.emit(FileEvent::ReadLines(subject.clone(), lines.clone()));
        self.lines = Some((lines, None));
        self.chosen = None;
        self.show_tab(FileTab::History, cx);
    }

    /// Back to the history of the whole file.
    pub fn show_every_line(&mut self, cx: &mut Context<Self>) {
        (self.lines, self.chosen) = (None, None);
        cx.notify();
    }

    /// The version that came before the one on screen, if the history has it.
    fn older(&self) -> Option<FileVersion> {
        let (subject, revisions) = (self.subject.as_ref()?, self.revisions.as_ref()?);
        let next = match &self.shown.commit {
            None if subject.is_changed => 0,
            None => 1,
            Some(hash) => 1 + revisions.iter().position(|it| it.commit.hash == *hash)?,
        };
        revisions.get(next).map(version_of)
    }

    fn render_bar(&self, subject: &Subject, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let path = &self.shown.path;
        let path = if path.as_os_str().is_empty() { &subject.start.path } else { path };
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let name = SharedString::from(name);
        let folder = path.parent().filter(|it| !it.as_os_str().is_empty());
        let is_blame = self.tab == FileTab::Blame;
        let tabs = choice(
            "O que ver do arquivo",
            &[(FileTab::Blame, "Blame"), (FileTab::History, "Histórico")],
            self.tab,
            cx,
            Self::show_tab_from_bar,
        );
        h_flex()
            .flex_none()
            .h(ui(36.))
            .px(ui(6.))
            .gap(ui(6.))
            .bg(colors.panel)
            .border_b_1()
            .border_color(colors.border)
            .child(
                icon_button("close-file", AppIcon::ArrowLeft, "Voltar ao grafo (Esc)")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FileEvent::Close))),
            )
            .child(Icon::new(AppIcon::Document).size(ui(16.)).text_color(colors.secondary))
            .child(
                div()
                    .id("file-name")
                    .role(Role::Heading)
                    .aria_label(format!("Arquivo {name}"))
                    .flex_none()
                    .font_semibold()
                    .child(name)
                    .test_support(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.secondary)
                    .children(folder.map(|folder| folder.display().to_string())),
            )
            .children(self.render_lines_chip(cx))
            .when(is_blame, |bar| {
                let older = self.older();
                bar.child(self.render_versions(cx)).child(
                    Button::new("older")
                        .ghost()
                        .small()
                        .icon(Icon::new(AppIcon::History).size(ui(14.)))
                        .label("Revisão anterior")
                        .accessibility_label("Revisão anterior")
                        .tooltip("Ver o arquivo antes da última mudança (Backspace)")
                        .map(|it| gpui_kit::component::Disableable::disabled(it, older.is_none()))
                        .on_click(cx.listener(|this, _, _, cx| this.show_older(cx))),
                )
            })
            .child(tabs)
    }

    fn show_tab_from_bar(tab: FileTab, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            this.update(cx, |this, cx| this.show_tab(tab, cx)).ok();
        });
    }

    pub(super) fn show_older(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = self.older() {
            self.show_version(version, cx);
        }
    }

    fn render_lines_chip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (of, _) = self.lines.as_ref().filter(|_| self.tab == FileTab::History)?;
        let colors = colors(cx);
        let label = lines_name(&of.lines);
        let chip = h_flex()
            .id("lines")
            .aria_label(format!("Só {}", label.to_lowercase()))
            .flex_none()
            .h(ui(24.))
            .pl(ui(8.))
            .gap(ui(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(colors.accent)
            .bg(colors.selected)
            .child(Icon::new(AppIcon::List).size(ui(14.)))
            .child(label)
            .child(
                icon_button("every-line", AppIcon::Dismiss, "Ver o histórico do arquivo todo")
                    .on_click(cx.listener(|this, _, _, cx| this.show_every_line(cx))),
            );
        Some(chip.test_support())
    }

    fn render_versions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = match &self.shown.commit {
            None => "Agora".to_owned(),
            Some(hash) => hash.chars().take(7).collect(),
        };
        let this = cx.weak_entity();
        let now = self.subject.as_ref().map(|it| it.start.clone()).filter(|it| it.commit.is_none());
        let revisions = self.revisions.iter().flatten().filter(|it| {
            // There is nothing to see in it.
            it.change.kind != gitatlas_core::vcs::git::ChangeKind::Deleted
        });
        let revisions = revisions.take(MOST_IN_MENU).map(|it| {
            let label = format!("{}  {}", it.commit.short_hash(), it.commit.subject);
            (label, version_of(it))
        });
        let versions = now.map(|now| ("Agora".to_owned(), now)).into_iter().chain(revisions);
        let versions: Vec<_> = versions.collect();
        let shown = self.shown.clone();
        Button::new("version")
            .outline()
            .small()
            .label(label.clone())
            .dropdown_caret(true)
            .accessibility_label(format!("Revisão: {label}"))
            .tooltip("Escolher a revisão")
            .dropdown_menu(move |menu, _, _| {
                versions.iter().fold(menu.max_w(px(420.)), |menu, (label, version)| {
                    let (this, to) = (this.clone(), version.clone());
                    let item = PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.show_version(to.clone(), cx)).ok();
                    });
                    menu.item(item.checked(*version == shown))
                })
            })
    }
}

fn version_of(revision: &FileRevision) -> FileVersion {
    FileVersion::at(revision.commit.hash.clone(), revision.change.path.clone())
}

/// `Linha 3`, `Linhas 3 a 9`.
fn lines_name(lines: &RangeInclusive<usize>) -> String {
    match (lines.start(), lines.end()) {
        (first, last) if first == last => format!("Linha {first}"),
        (first, last) => format!("Linhas {first} a {last}"),
    }
}

impl FileView {
    /// What is there while there are no lines. It holds the keyboard, that would go elsewhere if
    /// what has it left the screen.
    pub(super) fn waiting(&self, text: impl IntoElement) -> AnyElement {
        div().size_full().track_focus(&self.focus_handle).child(text).into_any_element()
    }
}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(subject) = self.subject.clone() else { return div().into_any_element() };
        if std::mem::take(&mut self.wants_focus) {
            self.focus_handle.focus(window, cx);
        }
        let content = match self.tab {
            FileTab::Blame => match self.text.as_ref().map(BlameText::problem) {
                None => self.waiting(empty("Lendo o arquivo...", cx)),
                Some(Some(problem)) => self.waiting(notice(problem, cx)),
                Some(None) => self.render_blame(cx),
            },
            FileTab::History => self.render_history(cx),
        };
        v_flex()
            .size_full()
            .child(self.render_bar(&subject, cx))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }
}

fn notice(text: &'static str, cx: &gpui_kit::App) -> AnyElement {
    div()
        .id("file-notice")
        .aria_label(text)
        .child(empty(text, cx))
        .test_support()
        .into_any_element()
}

/// Ready to be drawn.
pub fn prepare(blame: Blame, path: &Path) -> BlameText {
    BlameText::new(blame, path)
}
