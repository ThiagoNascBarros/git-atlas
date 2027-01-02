//! What changed in the file that is selected.

mod blocks;

use std::{path::Path, sync::Arc};

use gitatlas_core::vcs::git::{
    Block, ChangeKind, ChangedWords, DiffSource, FileDiff, LineAction, Lines, OnlyChange, blocks,
    changed_words,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Image, ImageFormat,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, Window,
    component::{
        Selectable as _, StyledExt as _,
        diff::{
            Diff, DiffFile, DiffHunkSeparator, DiffLinePosition, DiffMode, DiffSide,
            DiffSpanHighlight, DiffState,
        },
        h_flex, v_flex,
    },
    div, img,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    text::size,
    theme::{colors, ui},
    views::widgets::{empty, icon_button},
};

/// Lines around a change that show before someone asks for more.
const CONTEXT: usize = 3;
/// With more than this, everything changed, and marking each word says nothing.
const MOST_WORDS: usize = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffPanelEvent {
    Close,
    /// Show the commits that changed this file.
    History(DiffSource),
    /// Compare again, with or without the spaces.
    IgnoreSpaces(bool),
    /// Side by side, and not one below the other.
    Split(bool),
    /// Do it only to these lines of the patch that is on screen.
    Apply {
        source: DiffSource,
        action: LineAction,
        shown: String,
        lines: Lines,
    },
}

/// A comparison ready to be drawn. Making one takes time: do it in the background.
pub enum DiffContent {
    Lines { patch: String, files: Vec<DiffFile>, words: Vec<ChangedWords>, blocks: Vec<Block> },
    Images { old: Option<Picture>, new: Option<Picture> },
    Notice(SharedString),
}

pub struct Picture {
    image: Arc<Image>,
    bytes: u64,
}

impl DiffContent {
    pub fn new(diff: FileDiff, path: &Path) -> Self {
        let text = match diff {
            FileDiff::Lines(patch) => match DiffFile::parse(&patch) {
                Ok(files) => {
                    let (words, blocks) = (changed_words(&patch), blocks(&patch));
                    return Self::Lines { patch, files, words, blocks };
                }
                Err(error) => {
                    format!("Não foi possível ler as diferenças: {}", error.message())
                }
            },
            FileDiff::Image { old, new } => {
                let format = image_format(path);
                let picture = |bytes: Vec<u8>| Picture {
                    bytes: bytes.len() as u64,
                    image: Arc::new(Image::from_bytes(format, bytes)),
                };
                return Self::Images { old: old.map(picture), new: new.map(picture) };
            }
            FileDiff::Binary { old, new } => {
                let sizes = match (old, new) {
                    (Some(old), Some(new)) if old != new => {
                        format!("Foi de {} para {}.", size(old), size(new))
                    }
                    (_, Some(new)) => format!("Tem {}.", size(new)),
                    (Some(old), None) => format!("Tinha {}.", size(old)),
                    (None, None) => String::new(),
                };
                format!("Arquivo binário, sem linhas para comparar. {sizes}").trim().to_owned()
            }
            FileDiff::TooLarge => "A mudança é grande demais para aparecer aqui.".into(),
            FileDiff::Only(only) => match only {
                OnlyChange::Name => "O arquivo só mudou de nome ou de pasta.",
                OnlyChange::Permissions => "Só as permissões do arquivo mudaram.",
                OnlyChange::Empty => "O arquivo está vazio.",
                OnlyChange::Spaces => "Só os espaços mudaram, e eles estão sendo ignorados.",
                OnlyChange::Repository => "Esta pasta é outro repositório Git.",
                OnlyChange::Nothing => "Nenhuma linha mudou.",
            }
            .into(),
        };
        Self::Notice(text.into())
    }
}

fn image_format(path: &Path) -> ImageFormat {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match &*extension {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        "tif" | "tiff" => ImageFormat::Tiff,
        _ => ImageFormat::Png,
    }
}

pub struct DiffView {
    source: Option<DiffSource>,
    content: DiffContent,
    ignore_spaces: bool,
    is_read_only: bool,
    state: Entity<DiffState>,
}

impl EventEmitter<DiffPanelEvent> for DiffView {}

fn mode(split: bool) -> DiffMode {
    if split { DiffMode::Split } else { DiffMode::Unified }
}

impl DiffView {
    pub fn new(split: bool, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            DiffState::new([], cx)
                .with_mode(mode(split))
                .with_context_lines(Some(CONTEXT))
                // It compares lines by their place. `changed_words` finds the one it became.
                .with_inline_unit(None)
        });
        let content = DiffContent::Notice(SharedString::default());
        Self { source: None, content, ignore_spaces: false, is_read_only: false, state }
    }

    /// What is on screen. `None` when the panel is closed.
    pub fn source(&self) -> Option<&DiffSource> {
        self.source.as_ref()
    }

    pub fn ignores_spaces(&self) -> bool {
        self.ignore_spaces
    }

    pub fn is_split(&self, cx: &App) -> bool {
        self.state.read(cx).mode() == DiffMode::Split
    }

    /// The patch or the text shown in its place.
    pub fn text(&self) -> &str {
        match &self.content {
            DiffContent::Lines { patch, .. } => patch,
            DiffContent::Notice(text) => text,
            DiffContent::Images { .. } => "",
        }
    }

    pub fn show(&mut self, source: DiffSource, content: DiffContent, cx: &mut Context<Self>) {
        let is_same = self.source.as_ref() == Some(&source)
            && matches!((&self.content, &content),
                (DiffContent::Lines { patch: old, .. }, DiffContent::Lines { patch: new, .. })
                    if old == new);
        if is_same {
            return;
        }
        let files = match &content {
            DiffContent::Lines { files, .. } => files.clone(),
            _ => Vec::new(),
        };
        self.state.update(cx, |state, cx| state.set_files(files, cx));
        self.source = Some(source);
        self.content = content;
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.source.take().is_some() {
            self.content = DiffContent::Notice(SharedString::default());
            self.state.update(cx, |state, cx| state.set_files([], cx));
            cx.notify();
        }
    }

    pub fn set_ignore_spaces(&mut self, ignore_spaces: bool, cx: &mut Context<Self>) {
        self.ignore_spaces = ignore_spaces;
        cx.notify();
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.is_read_only = is_read_only;
        cx.notify();
    }

    pub fn set_split(&mut self, split: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.set_mode(mode(split), cx));
        cx.notify();
    }

    /// Goes to the next or to the previous block of changes.
    pub fn step(&self, next: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| match next {
            true => state.next_change(cx),
            false => state.previous_change(cx),
        });
    }

    fn render_bar(&self, source: &DiffSource, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let path = &source.change().path;
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let name = SharedString::from(name);
        let folder = path.parent().filter(|it| !it.as_os_str().is_empty());
        let has_lines = matches!(self.content, DiffContent::Lines { .. });
        let (ignores, split) = (self.ignore_spaces, self.is_split(cx));
        let (split_icon, split_label) = match split {
            true => (AppIcon::SplitHorizontal, "Ver em linha"),
            false => (AppIcon::SplitVertical, "Ver lado a lado"),
        };
        let spaces = if ignores { "Mostrar espaços" } else { "Ignorar espaços" };
        h_flex()
            .flex_none()
            .h(ui(36.))
            .px(ui(12.))
            .gap(ui(6.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .id("diff-file")
                    .role(Role::Heading)
                    .aria_label(format!("Diferenças de {name}"))
                    .relative()
                    .flex_none()
                    .h_full()
                    .flex()
                    .items_center()
                    .font_semibold()
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(3.))
                            .rounded_t(px(3.))
                            .bg(colors.accent),
                    )
                    .child(name)
                    .test_support(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(ui(4.))
                    .truncate()
                    .text_color(colors.secondary)
                    .children(folder.map(|folder| folder.display().to_string())),
            )
            .children(self.render_selection(cx))
            .when(has_lines, |bar| {
                bar.child(
                    icon_button("previous-change", AppIcon::ArrowUp, "Mudança anterior (Shift+F8)")
                        .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
                )
                .child(
                    icon_button("next-change", AppIcon::ArrowDown, "Próxima mudança (F8)")
                        .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
                )
            })
            .when(has_lines || ignores, |bar| {
                bar.child(
                    icon_button("ignore-spaces", AppIcon::Whitespace, spaces)
                        .style(move |button| button.selected(ignores))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(DiffPanelEvent::IgnoreSpaces(!ignores));
                        })),
                )
            })
            .when(has_lines, |bar| {
                bar.child(icon_button("split", split_icon, split_label).on_click(cx.listener(
                    move |_, _, _, cx| {
                        cx.emit(DiffPanelEvent::Split(!split));
                    },
                )))
            })
            .when(source.change().kind != ChangeKind::Untracked, |bar| {
                let source = source.clone();
                bar.child(
                    icon_button("file-history", AppIcon::History, "Histórico e blame do arquivo")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(DiffPanelEvent::History(source.clone()));
                        })),
                )
            })
            .child(
                icon_button("close-diff", AppIcon::Dismiss, "Fechar diferenças")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DiffPanelEvent::Close))),
            )
    }
}

fn highlights(files: &[DiffFile], words: &[ChangedWords], cx: &App) -> Vec<DiffSpanHighlight> {
    let Some(file) = files.first() else { return Vec::new() };
    if words.len() > MOST_WORDS {
        return Vec::new();
    }
    let colors = colors(cx);
    let place = |word: &ChangedWords| {
        let (side, color) = match word.is_new {
            true => (DiffSide::Modified, colors.added_words),
            false => (DiffSide::Original, colors.removed_words),
        };
        let line = DiffLinePosition::new(file.path().clone(), side, word.line);
        DiffSpanHighlight::new(line, word.range.clone()).with_background(color)
    };
    words.iter().map(place).collect()
}

fn render_picture(label: &'static str, picture: &Picture, cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let about = format!("{label}: {}", size(picture.bytes));
    let secondary = colors.secondary;
    let drawn = img(picture.image.clone())
        .size_full()
        .object_fit(ObjectFit::ScaleDown)
        .with_fallback(move || {
            let text = "Não foi possível abrir esta imagem.";
            div().text_color(secondary).child(text).into_any_element()
        });
    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .gap(ui(8.))
        .child(
            div()
                .id(label)
                .aria_label(about.clone())
                .flex_none()
                .text_color(secondary)
                .child(about)
                .test_support(),
        )
        .child(div().flex_1().min_h_0().child(drawn))
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(source) = self.source.clone() else { return div().into_any_element() };
        let content = match &self.content {
            DiffContent::Lines { files, words, .. } => self
                .with_buttons(Diff::new(&self.state), cx)
                .span_highlights(highlights(files, words, cx))
                .border_0()
                .bg(colors(cx).editor)
                .header_visible(false)
                .hunk_separator(DiffHunkSeparator::LineInfo)
                .size_full()
                .into_any_element(),
            DiffContent::Images { old, new } => {
                let sides = [("Antes", old), ("Depois", new)].into_iter();
                let sides = sides.filter_map(|(label, side)| Some((label, side.as_ref()?)));
                let sides: Vec<_> =
                    sides.map(|(label, side)| render_picture(label, side, cx)).collect();
                h_flex().size_full().p(ui(12.)).gap(ui(12.)).children(sides).into_any_element()
            }
            DiffContent::Notice(text) => div()
                .id("diff-notice")
                .aria_label(text.clone())
                .child(empty(text.clone(), cx))
                .test_support()
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .child(self.render_bar(&source, cx))
            .child(div().flex_1().min_h_0().bg(colors(cx).editor).child(content))
            .into_any_element()
    }
}
