//! Arranging the commits of a rebase before it starts: what to do with each one, in which order, and
//! what comes out.

mod list;
mod preview;
mod rows;

use std::collections::HashMap;

use gitatlas_core::vcs::{
    engine::Step,
    git::{Commit, Message, RebaseDraft, RebasePlan},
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
        input::{InputEvent, InputState, TextareaState},
        v_flex,
    },
    div, px,
};

use self::list::{Action, Arrangement, Change, Made};
use crate::{
    text::count,
    theme::{colors, ui},
};

/// Rows that are ready out of sight, for a scroll without gaps.
const OVERDRAW: f32 = 200.;
/// How much of the width goes to the commits. The rest is for what comes out.
const COMMITS: f32 = 1.6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrangeEvent {
    Rebase {
        steps: Vec<Step>,
        /// How many commits are made or made again.
        number: usize,
    },
    Leave,
}

/// Where a message is written.
struct Fields {
    title: Entity<InputState>,
    body: Entity<TextareaState>,
}

pub struct ArrangeView {
    plan: RebasePlan,
    base: Commit,
    /// Where the commits go, as the user knows it.
    onto: String,
    list: Arrangement,
    /// By the hash of the commit.
    fields: HashMap<String, Fields>,
    selected: usize,
    is_busy: bool,
    /// The keyboard goes to the list as soon as there is a window.
    wants_focus: bool,
    rows: ListState,
    preview_scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
}

impl EventEmitter<ArrangeEvent> for ArrangeView {}

impl ArrangeView {
    pub fn new(draft: RebaseDraft, onto: String, cx: &mut Context<Self>) -> Self {
        let list = Arrangement::new(&draft);
        Self {
            rows: ListState::new(list.items().len(), ListAlignment::Top, px(OVERDRAW)),
            list,
            plan: draft.plan,
            base: draft.base,
            onto,
            fields: HashMap::new(),
            selected: 0,
            is_busy: false,
            wants_focus: true,
            preview_scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn plan(&self) -> &RebasePlan {
        &self.plan
    }

    /// The commit that everything goes on top of.
    pub fn base(&self) -> &Commit {
        &self.base
    }

    pub fn onto(&self) -> &str {
        &self.onto
    }

    /// Nothing changed.
    pub fn failed(&mut self, cx: &mut Context<Self>) {
        self.is_busy = false;
        cx.notify();
    }

    fn can_submit(&self) -> bool {
        !self.is_busy && !self.list.is_useless() && self.list.has_titles()
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.can_submit() {
            self.is_busy = true;
            let is_made = |it: &&Made| it.change != Change::None;
            let number = self.list.result().iter().filter(is_made).count();
            cx.emit(ArrangeEvent::Rebase { steps: self.list.steps(), number });
            cx.notify();
        }
    }

    fn select(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = at.min(self.list.items().len().saturating_sub(1));
        self.rows.scroll_to_reveal_item(self.selected);
        cx.notify();
    }

    fn set(&mut self, at: usize, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        self.list.set(at, action);
        self.rows.remeasure();
        self.select(at, cx);
        match action {
            Action::Reword => self.write(at, window, cx),
            _ => self.focus_handle.focus(window, cx),
        }
    }

    /// Takes the keyboard to the message of a commit.
    fn write(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = &self.list.items()[at];
        let (hash, message) = (item.hash().to_owned(), item.message.clone());
        let fields = self.fields.entry(hash.clone()).or_insert_with(|| {
            let title = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Título do commit")
                    .default_value(message.title)
            });
            let body = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 6)
                    .placeholder("Descrição")
                    .default_value(message.body)
            });
            let of = hash.clone();
            cx.subscribe_in(&title, window, {
                let body = body.clone();
                move |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { secondary: false, .. } => {
                        body.update(cx, |body, cx| body.focus(window, cx));
                    }
                    InputEvent::Change => this.written(&of, cx),
                    _ => {}
                }
            })
            .detach();
            cx.subscribe(&body, move |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.written(&hash, cx);
                }
            })
            .detach();
            Fields { title, body }
        });
        fields.title.update(cx, |it, cx| it.focus(window, cx));
    }

    fn written(&mut self, hash: &str, cx: &mut Context<Self>) {
        let (Some(fields), Some(at)) = (self.fields.get(hash), self.list.find(hash)) else {
            return;
        };
        let message = Message {
            title: fields.title.read(cx).value().trim().to_owned(),
            body: fields.body.read(cx).value().trim().to_owned(),
        };
        self.list.write(at, message);
        self.rows.remeasure_items(at..at + 1);
        cx.notify();
    }

    fn take(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if !self.is_busy && from != to && to < self.list.items().len() {
            self.list.take(from, to);
            self.rows.remeasure();
            self.select(to, cx);
        }
    }

    /// The keyboard is on a message, and what is typed is for it.
    fn is_writing(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.fields.values().any(|it| {
            it.title.focus_handle(cx).is_focused(window)
                || it.body.focus_handle(cx).is_focused(window)
        })
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let (at, modifiers) = (self.selected, keystroke.modifiers);
        if self.is_writing(window, cx) {
            if keystroke.key == "escape" {
                self.focus_handle.focus(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if modifiers.control || modifiers.platform || modifiers.shift {
            return;
        }
        match (keystroke.key.as_str(), modifiers.alt) {
            ("up", false) => self.select(at.saturating_sub(1), cx),
            ("down", false) => self.select(at + 1, cx),
            ("up", true) if at > 0 => self.take(at, at - 1, cx),
            ("down", true) => self.take(at, at + 1, cx),
            ("m", false) => self.set(at, Action::Keep, window, cx),
            ("r", false) => self.set(at, Action::Reword, window, cx),
            ("j", false) => self.set(at, Action::Join, window, cx),
            ("delete" | "backspace", false) => self.set(at, Action::Drop, window, cx),
            ("escape", false) => cx.emit(ArrangeEvent::Leave),
            _ => return,
        }
        // `R` would be the first letter of the title.
        window.prevent_default();
        cx.stop_propagation();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let branch = self.plan.branch.as_deref().unwrap_or("HEAD");
        let about = format!("{branch} sobre {}", self.onto);
        let commits = count(self.list.items().len(), "commit", "commits");
        let submit = Button::new("arrange-submit")
            .primary()
            .label(if self.is_busy {
                "Rebaseando...".into()
            } else {
                format!("Rebasear {commits}")
            })
            .disabled(!self.can_submit())
            .on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        h_flex()
            .flex_none()
            .px(ui(8.))
            .gap(ui(8.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(ui(18.)).font_semibold().child("Rebase interativo"))
                    .child(
                        div()
                            .id("arrange-about")
                            .aria_label(about.clone())
                            .truncate()
                            .text_color(colors(cx).secondary)
                            .child(format!(
                                "{about}. Arraste ou use o teclado para mudar a ordem. Nada muda \
                                 até você confirmar."
                            ))
                            .test_support(),
                    ),
            )
            .child(
                Button::new("arrange-cancel")
                    .outline()
                    .label("Cancelar")
                    .disabled(self.is_busy)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ArrangeEvent::Leave))),
            )
            .child(submit)
    }
}

impl Render for ArrangeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.wants_focus) {
            self.focus_handle.focus(window, cx);
        }
        let gap = ui(6.);
        let mut commits = div().h_full().min_w_0().child(self.render_commits(cx));
        commits.style().flex_grow = Some(COMMITS);
        commits.style().flex_basis = Some(px(0.).into());
        v_flex()
            .size_full()
            .gap(ui(10.))
            .key_context("Arrange")
            .on_key_down(cx.listener(Self::on_key))
            .child(self.render_header(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(gap)
                    .child(commits)
                    .child(div().h_full().flex_1().min_w_0().child(self.render_preview(cx))),
            )
    }
}
