//! The field on the toolbar that finds commits.

use gitatlas_core::vcs::git::filters;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Escape, Input, InputEvent, InputState},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    div,
    prelude::FluentBuilder as _,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::{icon_button, keys},
};

/// What each filter does, and how it starts.
const FILTERS: [(&str, &str); 4] = [
    ("Autor", filters::AUTHOR),
    ("Arquivo ou pasta", filters::FILE),
    ("Desde uma data", filters::SINCE),
    ("Até uma data", filters::UNTIL),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchEvent {
    Changed(SharedString),
    /// Go to the next one found, or to the previous one.
    Step(bool),
    /// Back to the history.
    Leave,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchStatus {
    pub is_searching: bool,
    pub found: usize,
    /// Which one is selected, counted from 1.
    pub current: Option<usize>,
    /// Why there is nothing to look for.
    pub problem: Option<SharedString>,
}

impl SearchStatus {
    fn text(&self) -> String {
        match (self.current, self.found) {
            (Some(current), found) => format!("{current} de {found}"),
            (None, 0) if self.is_searching => "Buscando...".into(),
            (None, 0) => "Nenhum".into(),
            (None, 1) => "1 commit".into(),
            (None, found) => format!("{found} commits"),
        }
    }
}

#[derive(Default)]
pub struct SearchView {
    /// Made when it is first needed, because it needs the window.
    input: Option<Entity<InputState>>,
    /// `None` when there is no search.
    status: Option<SearchStatus>,
}

impl EventEmitter<SearchEvent> for SearchView {}

impl SearchView {
    pub fn text(&self, cx: &App) -> SharedString {
        self.input.as_ref().map(|input| input.read(cx).value()).unwrap_or_default()
    }

    pub fn status(&self) -> Option<&SearchStatus> {
        self.status.as_ref()
    }

    pub fn set_status(&mut self, status: Option<SearchStatus>, cx: &mut Context<Self>) {
        if status != self.status {
            self.status = status;
            cx.notify();
        }
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input(window, cx).update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = &self.input {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar commits"));
        cx.subscribe(&input, |_, input, event: &InputEvent, cx| match event {
            InputEvent::Change => cx.emit(SearchEvent::Changed(input.read(cx).value())),
            InputEvent::PressEnter { shift, .. } => cx.emit(SearchEvent::Step(!shift)),
            _ => {}
        })
        .detach();
        self.input = Some(input.clone());
        input
    }

    /// Writes the start of a filter for the user to finish.
    fn add_filter(&mut self, filter: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input(window, cx).update(cx, |input, cx| {
            let before = input.value();
            let space = if before.is_empty() || before.ends_with(' ') { "" } else { " " };
            let text = format!("{before}{space}{filter}");
            let end = text.len();
            input.set_value(text, window, cx);
            input.focus(window, cx);
            input.set_selected_range(end..end, cx);
        });
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input(window, cx).update(cx, |input, cx| input.set_value("", window, cx));
        cx.emit(SearchEvent::Changed(SharedString::default()));
        cx.emit(SearchEvent::Leave);
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "f3" {
            cx.emit(SearchEvent::Step(!event.keystroke.modifiers.shift));
            cx.stop_propagation();
        }
    }

    fn render_filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        Button::new("search-filters")
            .ghost()
            .xsmall()
            .icon(Icon::new(AppIcon::Filter).size(ui(14.)))
            .accessibility_label("Filtros da busca")
            .tooltip("Filtros da busca")
            .dropdown_menu(move |menu, _, _| {
                FILTERS.into_iter().fold(menu, |menu, (name, filter)| {
                    let this = this.clone();
                    let add = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                        this.update(cx, |this, cx| this.add_filter(filter, window, cx)).ok();
                    };
                    menu.item(PopupMenuItem::new(name).on_click(add))
                })
            })
    }

    fn render_end(&self, is_focused: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let row = h_flex().flex_none().gap(ui(2.));
        let Some(status) = &self.status else {
            return row
                .when(!is_focused, |row| row.child(keys(&["Ctrl", "K"], colors.secondary)))
                .child(self.render_filters(cx));
        };
        let text = status.problem.clone().unwrap_or_else(|| status.text().into());
        let shown = div()
            .id("search-status")
            .role(Role::Status)
            .aria_label(text.clone())
            .px(ui(4.))
            .text_size(ui(12.))
            .text_color(if status.problem.is_some() { colors.danger } else { colors.secondary })
            .child(if status.problem.is_some() { "Data inválida".into() } else { text })
            .test_support();
        let step = |id, icon, label, next| {
            icon_button(id, icon, label)
                .icon_size(14.)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::Step(next))))
        };
        row.child(shown)
            .when(status.found > 0, |row| {
                row.child(step("found-previous", AppIcon::ArrowUp, "Resultado anterior", false))
                    .child(step("found-next", AppIcon::ArrowDown, "Próximo resultado", true))
            })
            .child(self.render_filters(cx))
            .child(
                icon_button("search-clear", AppIcon::Dismiss, "Limpar busca")
                    .icon_size(14.)
                    .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx))),
            )
    }
}

impl Render for SearchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = self.input(window, cx);
        let is_focused = input.focus_handle(cx).is_focused(window);
        div()
            .flex_1()
            .min_w_0()
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.leave(window, cx)))
            .child(
                Input::new(&input)
                    .id("search")
                    .aria_label("Buscar commits")
                    .h(ui(28.))
                    .pr(ui(4.))
                    .bg(colors(cx).editor)
                    .prefix(Icon::new(AppIcon::Search).size(ui(16.)))
                    .suffix(self.render_end(is_focused, cx)),
            )
    }
}
