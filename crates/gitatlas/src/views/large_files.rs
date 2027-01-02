//! What Git LFS takes care of, with the content that has to come or go.

use gitatlas_core::vcs::git::{Large, LargePattern};
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        progress::Progress,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{
    forms::{labeled, problem},
    repository::{Work, WorkKind},
    widgets::icon_button,
};
use crate::{
    assets::AppIcon,
    text::{count, size},
    theme::{colors, ui},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LargeFilesEvent {
    Track(String),
    Untrack(String),
    Download,
    Upload,
    /// What is coming or going.
    Stop,
    /// It may have changed.
    Look,
    Close,
}

pub struct LargeFilesView {
    large: Large,
    pattern: Entity<InputState>,
    /// What is talking to a server now, whatever it is.
    work: Option<Work>,
    /// Something was asked, and has not ended.
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<LargeFilesEvent> for LargeFilesView {}

impl LargeFilesView {
    pub fn new(large: Large, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pattern = cx.new(|cx| InputState::new(window, cx).placeholder("*.zip"));
        cx.subscribe_in(&pattern, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.track(window, cx),
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        Self { large, pattern, work: None, is_busy: false, problem: None }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.pattern.focus_handle(cx).focus(window, cx);
    }

    /// What was asked ended, and this is how it is now.
    pub fn ended(&mut self, problem: Option<String>, large: Option<Large>, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = problem.map(SharedString::from);
        if let Some(large) = large {
            self.large = large;
        }
        cx.notify();
    }

    pub fn set_work(&mut self, work: Option<Work>, cx: &mut Context<Self>) {
        if work != self.work {
            let is_large =
                |work: &Option<Work>| work.as_ref().is_some_and(|it| it.kind == WorkKind::Large);
            if !self.is_busy && is_large(&self.work) && !is_large(&work) {
                cx.emit(LargeFilesEvent::Look);
            }
            self.work = work;
            cx.notify();
        }
    }

    fn can_act(&self) -> bool {
        self.large.is_installed && !self.is_busy && self.work.is_none()
    }

    fn ask(&mut self, event: LargeFilesEvent, cx: &mut Context<Self>) {
        if self.can_act() {
            self.is_busy = true;
            self.problem = None;
            cx.emit(event);
            cx.notify();
        }
    }

    fn track(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = self.pattern.read(cx).value().trim().to_owned();
        if !pattern.is_empty() && self.can_act() {
            self.pattern.update(cx, |it, cx| it.set_value("", window, cx));
            self.ask(LargeFilesEvent::Track(pattern), cx);
        }
    }

    fn render_pattern(
        &self,
        at: usize,
        pattern: &LargePattern,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = colors(cx);
        let files = match pattern.files {
            0 => "nenhum arquivo".to_owned(),
            files => count(files, "arquivo", "arquivos"),
        };
        let total = if pattern.files > 0 { size(pattern.size) } else { String::new() };
        let label = [pattern.pattern.as_str(), &files, &total];
        let label = label.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
        let name = pattern.pattern.clone();
        let source = (!pattern.is_of_root()).then(|| pattern.source.display().to_string());
        let stop = pattern.is_of_root().then(|| {
            let label = format!("Parar de rastrear {name}");
            icon_button(("untrack", at), AppIcon::Delete, label).disabled(!self.can_act()).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ask(LargeFilesEvent::Untrack(name.clone()), cx);
                }),
            )
        });
        h_flex()
            .id(("large", at))
            .role(Role::ListItem)
            .aria_label(label)
            .h(ui(40.))
            .px(ui(12.))
            .gap(ui(12.))
            .when(at > 0, |row| row.border_t_1().border_color(palette.border))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(ui(8.))
                    .child(
                        div()
                            .truncate()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(pattern.pattern.clone()),
                    )
                    .children(source.map(|source| {
                        div().truncate().text_color(palette.secondary).child(source)
                    })),
            )
            .child(div().flex_none().text_color(palette.secondary).child(files))
            .child(
                h_flex()
                    .flex_none()
                    .w(ui(72.))
                    .justify_end()
                    .text_color(palette.secondary)
                    .child(total),
            )
            .child(div().flex_none().size(ui(24.)).children(stop))
            .test_support()
    }

    fn render_work(&self, cx: &mut Context<Self>) -> Option<Div> {
        let work = self.work.as_ref().filter(|work| work.kind == WorkKind::Large)?;
        let text = match work.detail.as_str() {
            "" => work.what.to_string(),
            detail => {
                let verb = work.what.split(' ').next().unwrap_or_default();
                format!("{verb} {detail}")
            }
        };
        let bar = Progress::new("large-progress")
            .h(ui(4.))
            .value(f32::from(work.percent.unwrap_or_default()));
        let line = h_flex()
            .child(
                div()
                    .id("large-work")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .flex_1()
                    .text_color(colors(cx).secondary)
                    .child(text)
                    .test_support(),
            )
            .child(
                Button::new("stop-large")
                    .ghost()
                    .label("Cancelar")
                    .accessibility_label("Cancelar")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LargeFilesEvent::Stop))),
            );
        Some(v_flex().gap(ui(6.)).child(bar).child(line))
    }
}

fn notice(id: &'static str, icon: AppIcon, text: String, cx: &App) -> impl IntoElement + use<> {
    let color = colors(cx).warning;
    h_flex()
        .id(id)
        .role(Role::Status)
        .aria_label(text.clone())
        .items_start()
        .gap(ui(8.))
        .child(Icon::new(icon).flex_none().size(ui(20.)).text_color(color))
        .child(div().flex_1().min_w_0().child(text))
        .test_support()
}

impl Render for LargeFilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = colors(cx);
        let Large { is_installed, missing, missing_size, .. } = self.large;
        let patterns = self.large.patterns.clone();
        let rows: Vec<_> = patterns
            .iter()
            .enumerate()
            .map(|(at, pattern)| self.render_pattern(at, pattern, cx).into_any_element())
            .collect();
        let empty = rows.is_empty().then(|| {
            const EMPTY: &str = "Nenhum arquivo vai para o Git LFS ainda.";
            div()
                .id("no-large")
                .aria_label(EMPTY)
                .p(ui(12.))
                .text_color(palette.secondary)
                .child(EMPTY)
                .test_support()
        });
        let list = v_flex()
            .id("large-patterns")
            .max_h(ui(240.))
            .overflow_y_scroll()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .children(empty)
            .children(rows);
        let without = (!is_installed).then(|| {
            let text = "O Git LFS não está instalado neste computador. Instale o pacote git-lfs \
                        para usar estes arquivos.";
            notice("lfs-missing", AppIcon::Warning, text.to_owned(), cx)
        });
        let waiting = (missing > 0).then(|| {
            let text = match missing {
                1 => "1 arquivo ainda não foi baixado".to_owned(),
                _ => format!("{missing} arquivos ainda não foram baixados"),
            };
            notice("large-missing", AppIcon::Info, format!("{text}, {}", size(missing_size)), cx)
        });
        let can_act = self.can_act();
        let has_pattern = !self.pattern.read(cx).value().trim().is_empty();
        let track = h_flex()
            .gap(ui(8.))
            .child(
                Input::new(&self.pattern)
                    .id("large-pattern")
                    .aria_label("Rastrear também")
                    .disabled(!is_installed)
                    .bg(palette.editor)
                    .flex_1(),
            )
            .child(
                Button::new("track-large")
                    .icon(AppIcon::Add)
                    .label("Rastrear")
                    .accessibility_label("Rastrear")
                    .disabled(!can_act || !has_pattern)
                    .on_click(cx.listener(|this, _, window, cx| this.track(window, cx))),
            );
        let server = |id, icon, label: &'static str, about: &'static str| {
            let is_disabled = !can_act || patterns.is_empty();
            let button = Button::new(id).icon(icon).label(label).accessibility_label(about);
            button.disabled(is_disabled)
        };
        let buttons = h_flex()
            .gap(ui(8.))
            .justify_end()
            .child(
                server("download-large", AppIcon::ArrowDown, "Baixar", "Baixar arquivos grandes")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ask(LargeFilesEvent::Download, cx);
                    })),
            )
            .child(
                server("upload-large", AppIcon::ArrowUp, "Enviar", "Enviar arquivos grandes")
                    .on_click(cx.listener(|this, _, _, cx| this.ask(LargeFilesEvent::Upload, cx))),
            )
            .child(
                Button::new("close-large")
                    .primary()
                    .label("Concluir")
                    .accessibility_label("Concluir")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LargeFilesEvent::Close))),
            );
        let about = "O Git guarda só uma referência a estes arquivos. O conteúdo fica no servidor.";
        v_flex()
            .gap(ui(12.))
            .child(div().text_color(palette.secondary).child(about))
            .children(without)
            .child(list)
            .children(waiting)
            .child(labeled("Rastrear também", track))
            .children(self.render_work(cx))
            .children(problem(self.problem.as_ref(), cx))
            .child(buttons)
    }
}
