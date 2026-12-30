//! Choosing what goes to each of the two commits that one becomes.

mod files;
mod parts;
mod pieces;

use gitatlas_core::vcs::{
    engine::Part,
    git::{Change, Message, Pieces, RemakePlan, SplitDraft},
};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, ListAlignment, ListState,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    UniformListScrollHandle, Window,
    component::{
        Disableable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{InputEvent, InputState},
        v_flex,
    },
    div, px,
};

use self::{parts::FilePart, pieces::Row};
use crate::theme::{colors, ui};

/// Rows that are ready out of sight, for a scroll without gaps.
const OVERDRAW: f32 = 200.;
const FILES: f32 = 380.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitEvent {
    /// Someone looks at this file of the commit.
    Load(Change),
    Split {
        first: Vec<Part>,
        messages: [Message; 2],
    },
    Leave,
}

pub struct SplitView {
    plan: RemakePlan,
    files: Vec<FilePart>,
    titles: [Entity<InputState>; 2],
    /// Stays with the second commit.
    body: String,
    selected: usize,
    is_busy: bool,
    /// The keyboard goes to the files as soon as there is a window.
    wants_focus: bool,
    /// What is on the right, for the selected file.
    rows: Vec<Row>,
    list: ListState,
    scrolls: [UniformListScrollHandle; 2],
    focus_handle: FocusHandle,
}

impl EventEmitter<SplitEvent> for SplitView {}

impl SplitView {
    pub fn new(draft: SplitDraft, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message = draft.plan.messages[0].clone();
        let mut title = |placeholder: &'static str, value: String| {
            let title = cx.new(|cx| {
                InputState::new(window, cx).placeholder(placeholder).default_value(value)
            });
            cx.subscribe(&title, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            title
        };
        let titles =
            [title("Título do primeiro", String::new()), title("Título do segundo", message.title)];
        Self {
            plan: draft.plan,
            files: draft.files.into_iter().map(FilePart::new).collect(),
            titles,
            body: message.body,
            selected: 0,
            is_busy: false,
            wants_focus: true,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            scrolls: Default::default(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn plan(&self) -> &RemakePlan {
        &self.plan
    }

    /// Nothing changed.
    pub fn failed(&mut self, cx: &mut Context<Self>) {
        self.is_busy = false;
        cx.notify();
    }

    /// The pieces of a file came.
    pub fn loaded(&mut self, change: &Change, pieces: Pieces, cx: &mut Context<Self>) {
        let Some(at) = self.files.iter().position(|it| it.change == *change) else { return };
        self.files[at].loaded(pieces);
        if at == self.selected {
            self.show_pieces();
        }
        cx.notify();
    }

    fn show_pieces(&mut self) {
        let pieces = self.files.get(self.selected).and_then(|it| it.pieces.as_ref());
        self.rows = pieces.map(pieces::rows).unwrap_or_default();
        self.list.reset(self.rows.len());
    }

    /// Opens a file on the right.
    pub fn select(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = at.min(self.files.len().saturating_sub(1));
        if let Some(file) = self.files.get(self.selected).filter(|it| it.pieces.is_none()) {
            cx.emit(SplitEvent::Load(file.change.clone()));
        }
        self.show_pieces();
        cx.notify();
    }

    fn toggle_file(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.files.get_mut(at).filter(|_| !self.is_busy) {
            file.toggle_all();
            cx.notify();
        }
    }

    fn toggle_piece(&mut self, piece: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.files.get_mut(self.selected).filter(|_| !self.is_busy) {
            file.toggle(piece);
            cx.notify();
        }
    }

    fn title(&self, at: usize, cx: &Context<Self>) -> String {
        self.titles[at].read(cx).value().trim().to_owned()
    }

    fn can_submit(&self, cx: &Context<Self>) -> bool {
        !self.is_busy
            && !self.files.iter().all(FilePart::is_all)
            && !self.files.iter().all(FilePart::is_none)
            && [0, 1].iter().all(|at| !self.title(*at, cx).is_empty())
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.can_submit(cx) {
            self.is_busy = true;
            let first = self.files.iter().filter_map(FilePart::part).collect();
            let messages = [
                Message { title: self.title(0, cx), body: String::new() },
                Message { title: self.title(1, cx), body: self.body.clone() },
            ];
            cx.emit(SplitEvent::Split { first, messages });
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let is_in_files = self.focus_handle.is_focused(window);
        match keystroke.key.as_str() {
            _ if keystroke.modifiers.modified() => return,
            "escape" => {
                let is_writing =
                    self.titles.iter().any(|it| it.focus_handle(cx).is_focused(window));
                match is_writing {
                    true => self.focus_handle.focus(window, cx),
                    false => cx.emit(SplitEvent::Leave),
                }
            }
            "up" if is_in_files => self.go(self.selected.saturating_sub(1), cx),
            "down" if is_in_files => self.go(self.selected + 1, cx),
            "space" if is_in_files => self.toggle_file(self.selected, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn go(&mut self, at: usize, cx: &mut Context<Self>) {
        if at != self.selected {
            self.select(at, cx);
            self.scrolls[0].scroll_to_item(self.selected, gpui_kit::ScrollStrategy::Nearest);
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let commit = &self.plan.commits[0];
        let about = format!("{} · {}", commit.short_hash(), commit.subject);
        h_flex()
            .flex_none()
            .px(ui(8.))
            .gap(ui(8.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(ui(18.)).font_semibold().child("Dividir commit"))
                    .child(
                        div()
                            .id("split-about")
                            .aria_label(about.clone())
                            .truncate()
                            .text_color(colors(cx).secondary)
                            .child(format!(
                                "{about}. Marque o que vai no primeiro; o resto vai no segundo. \
                                 Nada muda até você confirmar."
                            ))
                            .test_support(),
                    ),
            )
            .child(
                Button::new("split-cancel")
                    .outline()
                    .label("Cancelar")
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SplitEvent::Leave))),
            )
            .child(
                Button::new("split-submit")
                    .primary()
                    .label(if self.is_busy { "Dividindo..." } else { "Dividir em 2" })
                    .accessibility_label("Dividir em 2")
                    .disabled(!self.can_submit(cx))
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            )
    }
}

impl Render for SplitView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.wants_focus) {
            self.focus_handle.focus(window, cx);
        }
        v_flex()
            .size_full()
            .gap(ui(10.))
            .key_context("Split")
            .on_key_down(cx.listener(Self::on_key))
            .child(self.render_header(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(ui(6.))
                    .child(
                        v_flex()
                            .flex_none()
                            .w(ui(FILES))
                            .h_full()
                            .gap(ui(6.))
                            .child(div().flex_1().min_h_0().child(self.render_first(cx)))
                            .child(div().flex_1().min_h_0().child(self.render_second(cx))),
                    )
                    .child(div().h_full().flex_1().min_w_0().child(self.render_pieces(cx))),
            )
    }
}
