//! Start screen: ways to open a repository and the recent ones.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gitatlas_core::{config::RecentEntry, vcs::git::Status};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, EventEmitter,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::ButtonVariants as _,
        h_flex,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement as _,
        v_flex,
    },
    div, img,
    prelude::FluentBuilder as _,
    px,
};

use super::{
    motion::IconButton,
    widgets::{icon_button, keys},
};
use crate::{
    assets::{AppIcon, SYMBOL},
    text::{branch, short_path, situation},
    theme::{colors, ui},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartEvent {
    OpenFolder,
    Clone,
    Create,
    Settings,
    Open(PathBuf),
    SetPinned(PathBuf, bool),
    Remove(PathBuf),
}

/// What is known about a recent repository without opening it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Situation {
    pub branch: SharedString,
    pub text: SharedString,
}

impl Situation {
    pub fn of(status: &Status) -> Self {
        Self { branch: branch(status).into(), text: situation(status).into() }
    }

    /// The folder is not there or is no longer a repository.
    pub fn missing() -> Self {
        Self { branch: "".into(), text: "não encontrado".into() }
    }
}

pub struct StartView {
    home: PathBuf,
    entries: Vec<RecentEntry>,
    situations: HashMap<PathBuf, Situation>,
    /// Something wrong with the Git of the system, which stops everything else.
    problem: Option<SharedString>,
    query: Entity<InputState>,
    _subscription: Subscription,
}

impl EventEmitter<StartEvent> for StartView {}

impl StartView {
    pub fn new(home: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filtrar recentes"));
        let subscription = cx.subscribe(&query, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => {
                if let Some(first) = this.matching(cx).first() {
                    cx.emit(StartEvent::Open(first.path.clone()));
                }
            }
            _ => {}
        });
        Self {
            home,
            entries: Vec::new(),
            situations: HashMap::new(),
            problem: None,
            query,
            _subscription: subscription,
        }
    }

    pub fn entries(&self) -> &[RecentEntry] {
        &self.entries
    }

    pub fn set_entries(&mut self, entries: Vec<RecentEntry>, cx: &mut Context<Self>) {
        self.entries = entries;
        cx.notify();
    }

    pub fn set_situation(&mut self, path: &Path, situation: Situation, cx: &mut Context<Self>) {
        self.situations.insert(path.to_path_buf(), situation);
        cx.notify();
    }

    pub fn set_problem(&mut self, problem: Option<SharedString>, cx: &mut Context<Self>) {
        self.problem = problem;
        cx.notify();
    }

    fn matching(&self, cx: &App) -> Vec<RecentEntry> {
        let query = self.query.read(cx).value().trim().to_lowercase();
        let matches =
            |entry: &&RecentEntry| entry.path.to_string_lossy().to_lowercase().contains(&query);
        self.entries.iter().filter(matches).cloned().collect()
    }

    fn render_actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        v_flex()
            .flex_none()
            .w(ui(320.))
            .child(img(SYMBOL).size(ui(96.)))
            .child(
                div()
                    .pt(ui(20.))
                    .pb(ui(28.))
                    .text_size(ui(36.))
                    .line_height(ui(44.))
                    .font_semibold()
                    .child("GitAtlas"),
            )
            .child(
                IconButton::new("open-folder", AppIcon::FolderOpen)
                    .style(|button| {
                        button
                            .primary()
                            .w_full()
                            .h(ui(44.))
                            .px(ui(16.))
                            .accessibility_label("Abrir pasta")
                    })
                    .on_click(emit(cx, StartEvent::OpenFolder))
                    .content(
                        8.,
                        h_flex()
                            .flex_1()
                            .justify_between()
                            .font_semibold()
                            .child("Abrir pasta")
                            .child(keys(&["Ctrl", "O"], colors(cx).on_fill)),
                    ),
            )
            .child(
                IconButton::new("clone", AppIcon::CloudArrowDown)
                    .style(|button| {
                        button
                            .w_full()
                            .h(ui(44.))
                            .mt(ui(8.))
                            .px(ui(16.))
                            .accessibility_label("Clonar repositório")
                    })
                    .on_click(emit(cx, StartEvent::Clone))
                    .content(8., "Clonar repositório"),
            )
            .child(
                IconButton::new("create", AppIcon::Add)
                    .style(|button| {
                        button
                            .w_full()
                            .h(ui(44.))
                            .mt(ui(8.))
                            .px(ui(16.))
                            .accessibility_label("Criar repositório")
                    })
                    .on_click(emit(cx, StartEvent::Create))
                    .content(8., "Criar repositório"),
            )
            .child(
                IconButton::new("settings", AppIcon::Settings)
                    .style(|button| {
                        button
                            .ghost()
                            .w_full()
                            .h(ui(44.))
                            .mt(ui(8.))
                            .px(ui(16.))
                            .accessibility_label("Configurações")
                    })
                    .on_click(emit(cx, StartEvent::Settings))
                    .content(8., "Configurações"),
            )
    }

    fn render_recents(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entries = self.matching(cx);
        let message = match (self.entries.is_empty(), entries.is_empty()) {
            (true, _) => Some("Os repositórios que você abrir aparecem aqui."),
            (_, true) => Some("Nenhum recente com esse nome. Abra uma pasta para começar."),
            _ => None,
        };
        let colors = colors(cx);
        let last = entries.len().saturating_sub(1);
        let rows: Vec<_> = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| self.render_entry(index, index == last, entry, cx))
            .collect();
        v_flex()
            .flex_1()
            .min_w_0()
            .max_w(ui(640.))
            .max_h_full()
            .gap(ui(12.))
            .child(
                h_flex()
                    .flex_none()
                    .justify_between()
                    .gap(ui(12.))
                    .child(
                        div()
                            .text_size(ui(18.))
                            .line_height(ui(24.))
                            .font_semibold()
                            .child("Recentes"),
                    )
                    .child(
                        div().w(ui(280.)).child(
                            Input::new(&self.query)
                                .id("recent-query")
                                .aria_label("Filtrar recentes")
                                .h(ui(36.))
                                .bg(colors.editor)
                                .cleanable(true)
                                .prefix(Icon::new(AppIcon::Search).size(ui(16.))),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .min_h_0()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel)
                    .overflow_y_scrollbar()
                    .when_some(message, |list, message| {
                        list.child(div().p(ui(16.)).text_color(colors.secondary).child(message))
                    })
                    .children(rows),
            )
    }

    fn render_entry(
        &self,
        index: usize,
        is_last: bool,
        entry: &RecentEntry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = colors(cx);
        let name = entry.path.file_name().unwrap_or(entry.path.as_os_str()).to_string_lossy();
        let name = SharedString::from(name.into_owned());
        let situation = self.situations.get(&entry.path).cloned();
        let (path, pinned) = (entry.path.clone(), entry.pinned);
        let group = SharedString::from(format!("recent-{index}"));
        let (pin, pin_label) = match pinned {
            true => (AppIcon::PinOff, format!("Desafixar {name}")),
            false => (AppIcon::Pin, format!("Fixar {name}")),
        };
        let open = StartEvent::Open(path.clone());
        let actions = h_flex()
            .flex_none()
            .gap(ui(2.))
            // Only the pointer or the keyboard brings them, but they always hold their place.
            .when(!pinned, |row| row.opacity(0.))
            .group_hover(group.clone(), |row| row.opacity(1.))
            .child(
                icon_button(("pin", index), pin, pin_label)
                    .on_click(emit(cx, StartEvent::SetPinned(path.clone(), !pinned))),
            )
            .child(
                icon_button(("remove", index), AppIcon::Dismiss, format!("Tirar {name} da lista"))
                    .on_click(emit(cx, StartEvent::Remove(path))),
            );
        h_flex()
            .id(("recent", index))
            .group(group)
            .flex_none()
            .w_full()
            .h(ui(66.))
            .px(ui(16.))
            .gap(ui(16.))
            .when(!is_last, |row| row.border_b_1().border_color(colors.border))
            .hover(|row| row.bg(colors.hover))
            .focus_visible(|row| row.border_1().border_color(colors.focus))
            .tab_index(0)
            .cursor_pointer()
            .aria_label(format!("Abrir {name}"))
            .on_click(emit(cx, open))
            .child(Icon::new(AppIcon::FolderOpen).size(ui(24.)).text_color(if pinned {
                colors.accent
            } else {
                colors.secondary
            }))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(ui(14.)).font_semibold().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_size(ui(12.))
                            .text_color(colors.secondary)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(short_path(&entry.path, &self.home)),
                    ),
            )
            .child(actions)
            .children(situation.map(|it| {
                v_flex()
                    .flex_none()
                    .max_w(ui(200.))
                    .items_end()
                    .child(div().max_w_full().truncate().child(it.branch))
                    .child(div().text_color(colors.secondary).child(it.text))
            }))
            .test_support()
            .into_any_element()
    }
}

fn emit(
    cx: &Context<StartView>,
    event: StartEvent,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |_, _, _, cx| {
        // A button of a row does not open the row.
        cx.stop_propagation();
        cx.emit(event.clone());
    })
}

impl Render for StartView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let problem = self.problem.clone().map(|problem| {
            h_flex()
                .id("git-problem")
                .aria_label(problem.clone())
                .gap(ui(8.))
                .px(ui(12.))
                .py(ui(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(colors.danger)
                .child(Icon::new(AppIcon::Error).size(ui(16.)).text_color(colors.danger))
                .child(problem)
                .test_support()
        });
        v_flex()
            .size_full()
            .p(ui(32.))
            .gap(ui(24.))
            .items_center()
            .justify_center()
            .children(problem)
            .child(
                h_flex()
                    .w_full()
                    .max_w(ui(1008.))
                    .min_h_0()
                    .gap(ui(48.))
                    .items_start()
                    .child(self.render_actions(cx))
                    .child(self.render_recents(cx)),
            )
    }
}
