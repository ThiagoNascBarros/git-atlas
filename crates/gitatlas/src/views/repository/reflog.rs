//! Where a reference has been, in the place of the graph. What no branch has any more is here.

use std::ops::Range;

use gitatlas_core::vcs::git::{References, ReflogEntry, Step};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement as _, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, UniformListScrollHandle,
    Window,
    component::{
        ActiveTheme as _, Icon, IndexPath, Sizable as _, StyledExt as _, h_flex,
        menu::ContextMenuExt as _,
        scroll::ScrollableElement as _,
        searchable_list::SearchableListItem,
        select::{SearchableVec, Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use jiff::Timestamp;

use super::menu::{self, Around, Request, Shortcut, Target};
use crate::{
    assets::AppIcon,
    text::ago,
    theme::{colors, ui},
    views::widgets::{empty, icon_button},
};

const ROW: f32 = 40.;
/// What is checked out, wherever it is.
const HEAD: &str = "HEAD";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReflogEvent {
    Close,
    /// Read where this reference has been.
    Read(String),
    /// Tell about the commit of the one that was chosen.
    Chosen,
    Ask(Request),
}

/// A reference to choose. Two of them may have the same name for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Name {
    full: String,
    shown: SharedString,
}

impl SearchableListItem for Name {
    type Value = String;

    fn title(&self) -> SharedString {
        self.shown.clone()
    }

    fn value(&self) -> &String {
        &self.full
    }
}

type Names = SearchableVec<Name>;

pub struct ReflogView {
    /// The whole name of what is on screen. `None` while the graph is.
    reference: Option<String>,
    names: Vec<Name>,
    /// Its names are not the ones above yet.
    is_stale: bool,
    select: Option<Entity<SelectState<Names>>>,
    /// `None` while they are not read.
    entries: Option<Vec<ReflogEntry>>,
    chosen: Option<usize>,
    around: Around,
    scroll: UniformListScrollHandle,
    focus_handle: FocusHandle,
    wants_focus: bool,
}

impl EventEmitter<ReflogEvent> for ReflogView {}

impl ReflogView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            reference: None,
            names: names(&References::default()),
            is_stale: true,
            select: None,
            entries: None,
            chosen: None,
            around: Around::default(),
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            wants_focus: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.reference.is_some()
    }

    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub fn chosen(&self) -> Option<&ReflogEntry> {
        self.entries.as_ref()?.get(self.chosen?)
    }

    pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
        self.around.is_read_only = is_read_only;
        cx.notify();
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.show(HEAD.to_owned(), cx);
        self.wants_focus = true;
    }

    fn show(&mut self, reference: String, cx: &mut Context<Self>) {
        (self.entries, self.chosen) = (None, None);
        self.is_stale = true;
        self.reference = Some(reference.clone());
        cx.emit(ReflogEvent::Read(reference));
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.reference.take().is_some() {
            (self.entries, self.chosen) = (None, None);
            cx.notify();
        }
    }

    /// Something changed in the repository: reads it again, with what is on screen staying there
    /// until then.
    pub fn set_references(&mut self, references: &References, cx: &mut Context<Self>) {
        self.around.set_references(references);
        let names = names(references);
        if names != self.names {
            (self.names, self.is_stale) = (names, true);
        }
        let Some(reference) = self.reference.clone() else { return };
        if self.names.iter().any(|name| name.full == reference) {
            cx.emit(ReflogEvent::Read(reference));
        } else {
            self.show(HEAD.to_owned(), cx);
        }
    }

    pub fn set(&mut self, entries: Vec<ReflogEntry>, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        // There may be others before it now.
        self.chosen = self.chosen().and_then(|chosen| {
            let is_it = |it: &ReflogEntry| {
                (&it.hash, it.time, &it.step) == (&chosen.hash, chosen.time, &chosen.step)
            };
            entries.iter().position(is_it)
        });
        self.entries = Some(entries);
        cx.notify();
    }

    pub fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let count = self.entries.as_ref().map_or(0, Vec::len);
        if at < count && self.chosen != Some(at) {
            self.chosen = Some(at);
            cx.emit(ReflogEvent::Chosen);
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.entries.as_ref().map_or(0, Vec::len).saturating_sub(1);
        let to = match (event.keystroke.key.as_str(), self.chosen) {
            ("up", at) => at.map_or(0, |at| at.saturating_sub(1)),
            ("down", at) => at.map_or(0, |at| (at + 1).min(last)),
            ("home", _) => 0,
            ("end", _) => last,
            ("escape", _) => {
                cx.stop_propagation();
                return cx.emit(ReflogEvent::Close);
            }
            _ => return,
        };
        cx.stop_propagation();
        self.choose(to, cx);
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
    }

    /// Whether the shortcut does something with the commit that was chosen.
    fn on_shortcut(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.target() else { return false };
        let request = menu::request_for(shortcut, &target, &self.around, cx);
        let is_done = request.is_some();
        if let Some(request) = request {
            cx.emit(ReflogEvent::Ask(request));
        }
        is_done
    }

    fn target(&self) -> Option<Target> {
        self.chosen().map(|entry| Target::Commit(entry.hash.clone()))
    }

    /// The list of references needs the window, so it only changes when it is drawn.
    fn update_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.is_stale) {
            return;
        }
        let names = SearchableVec::new(self.names.clone());
        let select = match &self.select {
            Some(select) => {
                select.update(cx, |it, cx| it.set_items(names, window, cx));
                select.clone()
            }
            None => {
                let first = Some(IndexPath::default());
                let select =
                    cx.new(|cx| SelectState::new(names, first, window, cx).searchable(true));
                cx.subscribe(&select, |this, _, event: &SelectEvent<Names>, cx| {
                    let SelectEvent::Confirm(Some(name)) = event else { return };
                    if this.reference.as_ref().is_some_and(|it| it != name) {
                        this.wants_focus = true;
                        this.show(name.clone(), cx);
                    }
                })
                .detach();
                self.select = Some(select.clone());
                select
            }
        };
        if let Some(reference) = &self.reference {
            select.update(cx, |it, cx| it.set_selected_value(reference, window, cx));
        }
    }

    fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let select = self.select.as_ref().map(|select| {
            Select::new(select)
                .id("reflog-reference")
                .small()
                .accessibility_label("Referência")
                .search_placeholder("Procurar")
                .menu_width(ui(280.))
        });
        h_flex()
            .flex_none()
            .h(ui(36.))
            .px(ui(6.))
            .gap(ui(6.))
            .bg(colors.panel)
            .border_b_1()
            .border_color(colors.border)
            .child(
                icon_button("close-reflog", AppIcon::ArrowLeft, "Voltar ao grafo (Esc)")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ReflogEvent::Close))),
            )
            .child(Icon::new(AppIcon::History).size(ui(16.)).text_color(colors.secondary))
            .child(div().flex_none().font_semibold().child("Reflog"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.secondary)
                    .child("Por onde cada referência passou"),
            )
            .child(div().flex_none().w(ui(200.)).children(select))
    }

    fn render_entry(&self, at: usize, now: Timestamp, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.entries.as_ref().and_then(|entries| entries.get(at)) else {
            return div().h(ui(ROW)).into_any_element();
        };
        let colors = colors(cx);
        let (icon, title, about) = describe(&entry.step);
        let is_chosen = self.chosen == Some(at);
        let lost = if entry.is_lost { ", fora das branches" } else { "" };
        let press = move |this: &mut Self,
                          _: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<Self>| {
            this.focus_handle.focus(window, cx);
            this.choose(at, cx);
        };
        let chip = entry.is_lost.then(|| {
            h_flex()
                .flex_none()
                .h(ui(20.))
                .px(ui(6.))
                .gap(ui(4.))
                .rounded(px(4.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.panel)
                .text_size(ui(12.))
                .font_semibold()
                .text_color(colors.warning)
                .child(Icon::new(AppIcon::Warning).size(ui(12.)))
                .child("fora das branches")
        });
        h_flex()
            .id(("reflog-entry", at))
            .role(Role::Row)
            .aria_label(format!("{title}, {about}{lost}"))
            .aria_selected(is_chosen)
            .w_full()
            .h(ui(ROW))
            .px(ui(12.))
            .gap(ui(8.))
            .border_b_1()
            .border_color(colors.border)
            .when(is_chosen, |row| row.bg(colors.selected))
            .when(!is_chosen, |row| row.hover(|row| row.bg(colors.hover)))
            .on_mouse_down(MouseButton::Left, cx.listener(press))
            .on_mouse_down(MouseButton::Right, cx.listener(press))
            .child(Icon::new(icon).size(ui(16.)).text_color(colors.secondary))
            .child(div().flex_none().font_semibold().child(title))
            .child(div().flex_1().min_w_0().truncate().text_color(colors.secondary).child(about))
            .children(chip)
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(colors.secondary)
                    .child(entry.hash.get(..7).unwrap_or(&entry.hash).to_owned()),
            )
            .child(
                div()
                    .flex_none()
                    .w(ui(64.))
                    .text_right()
                    .text_color(colors.secondary)
                    .child(ago(entry.time, now)),
            )
            .test_support()
            .into_any_element()
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = match self.entries.as_deref() {
            None => return empty("Lendo o reflog...", cx).into_any_element(),
            Some([]) => {
                let text = "Não há registro desta referência.";
                let notice = div().id("reflog-notice").aria_label(text).child(empty(text, cx));
                return notice.test_support().into_any_element();
            }
            Some(entries) => entries.len(),
        };
        let list = uniform_list(
            "reflog-entries",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                let now = Timestamp::now();
                range.map(|at| this.render_entry(at, now, cx)).collect::<Vec<_>>()
            }),
        );
        let this = cx.weak_entity();
        div()
            .size_full()
            .relative()
            .child(list.track_scroll(&self.scroll).size_full())
            .vertical_scrollbar(&self.scroll)
            .context_menu(move |menu, window, cx| {
                let Some(view) = this.upgrade() else { return menu };
                let view = view.read(cx);
                let Some(target) = view.target() else { return menu };
                let groups = menu::items(&target, &view.around);
                let this = this.clone();
                let ask = move |request, cx: &mut App| {
                    this.update(cx, |_, cx| cx.emit(ReflogEvent::Ask(request))).ok();
                };
                menu::build(menu, &groups, true, ask, window, cx)
            })
            .into_any_element()
    }
}

impl Render for ReflogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.reference.is_none() {
            return div().into_any_element();
        }
        self.update_select(window, cx);
        if std::mem::take(&mut self.wants_focus) {
            self.focus_handle.focus(window, cx);
        }
        let list = self.render_list(cx);
        // Without entries too, or else there would be no way out from the keyboard.
        let list = menu::with_shortcuts(div(), cx, Self::on_shortcut)
            .id("reflog")
            .key_context("History")
            .role(Role::Table)
            .aria_label("Por onde a referência passou")
            .flex_1()
            .min_h_0()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .on_key_down(cx.listener(Self::on_key))
            .child(list);
        v_flex().size_full().child(self.render_bar(cx)).child(list).into_any_element()
    }
}

/// What has a reflog of its own. Tags do not move.
fn names(references: &References) -> Vec<Name> {
    let name = |full: String, shown: String| Name { full, shown: shown.into() };
    let local = references.local.iter().map(|it| {
        let full = format!("refs/heads/{}", it.name);
        name(full, it.name.clone())
    });
    let remote = references.remote.iter().map(|it| {
        let shown = it.full_name();
        name(format!("refs/remotes/{shown}"), shown)
    });
    [name(HEAD.to_owned(), HEAD.to_owned())].into_iter().chain(local).chain(remote).collect()
}

/// What happened, in the user's words.
fn describe(step: &Step) -> (AppIcon, &'static str, String) {
    let own = str::to_owned;
    match step {
        Step::First(subject) => (AppIcon::Add, "Primeiro commit", own(subject)),
        Step::Commit(subject) => (AppIcon::Add, "Commit", own(subject)),
        Step::Amend(subject) => (AppIcon::Edit, "Corrigiu o commit", own(subject)),
        Step::Merge { what, forward: false } => (AppIcon::Merge, "Mesclou", own(what)),
        Step::Merge { what, forward: true } => {
            (AppIcon::Merge, "Mesclou", format!("{what}, sem commit de merge"))
        }
        Step::Switch { from, to } => {
            (AppIcon::Branch, "Mudou de branch", format!("de {from} para {to}"))
        }
        Step::Reset(to) => (AppIcon::History, "Voltou a branch", format!("reset até {to}")),
        Step::Pull { forward: true } => (AppIcon::ArrowDown, "Puxou", own("fast-forward")),
        Step::Pull { forward: false } => (AppIcon::ArrowDown, "Puxou", own("com merge")),
        Step::Fetch => (AppIcon::CloudArrowDown, "Buscou", own("do servidor")),
        Step::Push => (AppIcon::ArrowUp, "Enviou", own("para o servidor")),
        Step::RebaseStart(onto) => (AppIcon::ArrowSwap, "Rebase", format!("começou em {onto}")),
        Step::Rebase(subject) => (AppIcon::ArrowSwap, "Rebase", own(subject)),
        Step::RebaseEnd(name) => (AppIcon::ArrowSwap, "Rebase", format!("concluído em {name}")),
        Step::CherryPick(subject) => (AppIcon::Copy, "Cherry-pick", own(subject)),
        Step::Revert(subject) => (AppIcon::Undo, "Reverteu", own(subject)),
        Step::Create(from) => (AppIcon::Branch, "Criou a branch", format!("a partir de {from}")),
        Step::Rename(to) => (AppIcon::Rename, "Renomeou a branch", format!("para {to}")),
        Step::Clone(from) => (AppIcon::CloudArrowDown, "Clonou", format!("de {from}")),
        Step::Undo => (AppIcon::Undo, "Desfez ou refez", own("pelo GitAtlas")),
        Step::Other(text) if text.is_empty() => (AppIcon::Info, "Mudou", own("sem descrição")),
        Step::Other(text) => (AppIcon::Info, "Mudou", own(text)),
    }
}
