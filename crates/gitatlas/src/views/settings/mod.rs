//! Settings: how the app looks, which Git it uses and what it is.

mod tools;

use gitatlas_core::{
    config::{AutoFetch, Settings, ThemeChoice},
    tools::{Purpose, ToolSetting, Toolbox},
};
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _, button::Button, h_flex,
        scroll::ScrollableElement as _, switch::Switch, v_flex,
    },
    div, img,
    prelude::FluentBuilder as _,
    px,
};

use self::tools::Commands;
use super::{accounts::AccountsView, widgets::choice};
use crate::{
    assets::{AppIcon, SYMBOL},
    theme::{colors, ui},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsEvent {
    Theme(ThemeChoice),
    ReduceMotion(bool),
    AuthorPhotos(bool),
    Tool(Purpose, ToolSetting),
    AutoFetch(AutoFetch),
    /// The user wants to pick another `git` program.
    ChooseGit,
    /// Copy what a problem report needs.
    CopyReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Git,
    Accounts,
    Tools,
    About,
}

impl Section {
    const ALL: [Self; 5] = [Self::Appearance, Self::Git, Self::Accounts, Self::Tools, Self::About];

    fn name(self) -> &'static str {
        match self {
            Self::Appearance => "Aparência",
            Self::Git => "Git",
            Self::Tools => "Ferramentas externas",
            Self::Accounts => "Contas",
            Self::About => "Sobre",
        }
    }

    fn icon(self) -> AppIcon {
        match self {
            Self::Appearance => AppIcon::Moon,
            Self::Git => AppIcon::Branch,
            Self::Tools => AppIcon::Wrench,
            Self::Accounts => AppIcon::Person,
            Self::About => AppIcon::Info,
        }
    }

    /// Where what is here is used, when it is not plain.
    fn about(self) -> Option<&'static str> {
        (self == Self::Tools)
            .then_some("Usadas em Abrir em…, no editor de conflitos e no menu de cada arquivo.")
    }
}

pub struct SettingsView {
    section: Section,
    settings: Settings,
    /// The Git in use, such as `Git 2.43.0, em /usr/bin/git`.
    git: SharedString,
    /// The other programs. `None` until they are found.
    tools: Option<Toolbox>,
    /// Made when they are first drawn, because they need the window.
    commands: Option<Commands>,
    accounts: Entity<AccountsView>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl SettingsView {
    pub fn new(settings: Settings, git: SharedString, accounts: Entity<AccountsView>) -> Self {
        Self { section: Section::Appearance, settings, git, tools: None, commands: None, accounts }
    }

    pub fn accounts(&self) -> &Entity<AccountsView> {
        &self.accounts
    }

    pub fn show_accounts(&mut self, cx: &mut Context<Self>) {
        self.section = Section::Accounts;
        cx.notify();
    }

    pub fn update(&mut self, settings: Settings, git: SharedString, cx: &mut Context<Self>) {
        self.settings = settings;
        self.git = git;
        cx.notify();
    }

    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    fn render_section(&self, section: Section, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_active = self.section == section;
        let colors = colors(cx);
        h_flex()
            .id(section.name())
            .role(Role::Tab)
            .aria_label(section.name())
            .aria_selected(is_active)
            .tab_index(0)
            .h(ui(36.))
            .px(ui(12.))
            .gap(ui(12.))
            .rounded(px(6.))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .cursor_pointer()
            .map(|row| match is_active {
                true => row.bg(colors.selected),
                false => row.hover(|row| row.bg(colors.hover)),
            })
            .focus_visible(|row| row.border_color(colors.focus))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.show(section, cx);
            }))
            .child(Icon::new(section.icon()).size(ui(16.)).text_color(colors.secondary))
            .child(section.name())
            .test_support()
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> Div {
        let themes = [
            (ThemeChoice::System, "Do sistema"),
            (ThemeChoice::Light, "Claro"),
            (ThemeChoice::Dark, "Escuro"),
        ];
        let theme = choice("Tema", &themes, self.settings.theme, cx, |theme, cx| {
            cx.emit(SettingsEvent::Theme(theme));
        });
        let reduced = self.settings.reduce_motion;
        let motion = Switch::new("reduce-motion")
            .checked(reduced)
            .accessibility_label("Reduzir movimento")
            .on_click(cx.listener(|_, reduce: &bool, _, cx| {
                cx.emit(SettingsEvent::ReduceMotion(*reduce));
            }));
        let note = "Os ícones dos botões param de se mover.";
        let photos = Switch::new("author-photos")
            .checked(self.settings.author_photos)
            .accessibility_label("Fotos dos autores")
            .on_click(cx.listener(|_, allowed: &bool, _, cx| {
                cx.emit(SettingsEvent::AuthorPhotos(*allowed));
            }));
        let sent = "Procura no Gravatar e no GitHub, que recebem um código que identifica cada autor. \
                    Desligado, aparecem só as iniciais e nada é enviado.";
        group(cx)
            .child(row("Tema", "Vale para todas as janelas.", false, theme, cx))
            .child(row("Reduzir movimento", note, false, motion.into_any_element(), cx))
            .child(row("Fotos dos autores", sent, true, photos.into_any_element(), cx))
    }

    fn render_git(&self, cx: &mut Context<Self>) -> Div {
        let choose = Button::new("choose-git")
            .label("Escolher outro")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ChooseGit)));
        let times = [
            (AutoFetch::Never, "Nunca"),
            (AutoFetch::FiveMinutes, "5 min"),
            (AutoFetch::FifteenMinutes, "15 min"),
        ];
        let fetch = choice("Buscar sozinho", &times, self.settings.auto_fetch, cx, |every, cx| {
            cx.emit(SettingsEvent::AutoFetch(every));
        });
        let note = "Procura novidades nos remotos enquanto o app está aberto. Nunca pede senha.";
        group(cx)
            .child(row("Programa", self.git.clone(), false, choose.into_any_element(), cx))
            .child(row("Buscar sozinho", note, true, fetch, cx))
    }

    fn render_about(&self, cx: &mut Context<Self>) -> Div {
        let copy = Button::new("copy-report")
            .label("Copiar")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::CopyReport)));
        let app = h_flex()
            .p(ui(16.))
            .gap(ui(16.))
            .border_b_1()
            .border_color(colors(cx).border)
            .child(img(SYMBOL).size(ui(48.)))
            .child(
                v_flex()
                    .child(
                        div()
                            .font_semibold()
                            .child(concat!("GitAtlas ", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(
                        div()
                            .text_color(colors(cx).secondary)
                            .child("O cliente Git livre para Linux"),
                    ),
            );
        let note = "Versões do GitAtlas, do Git e do sistema. Nada dos seus repositórios.";
        group(cx).child(app).child(row(
            "Dados para relatar um problema",
            note,
            true,
            copy.into_any_element(),
            cx,
        ))
    }
}

/// The box around the settings of a section.
fn group(cx: &App) -> Div {
    let colors = colors(cx);
    v_flex().max_w(ui(720.)).rounded(px(8.)).border_1().border_color(colors.border).bg(colors.panel)
}

/// One setting: its name, what it does and the control that changes it.
pub(super) fn row(
    name: &'static str,
    note: impl Into<SharedString>,
    is_last: bool,
    control: AnyElement,
    cx: &App,
) -> Div {
    let (colors, note) = (colors(cx), note.into());
    h_flex()
        .min_h(ui(66.))
        .px(ui(16.))
        .py(ui(12.))
        .gap(ui(16.))
        .when(!is_last, |row| row.border_b_1().border_color(colors.border))
        .child(
            v_flex().flex_1().min_w_0().child(div().font_semibold().child(name)).child(
                div()
                    .id(name)
                    .aria_label(note.clone())
                    .text_color(colors.secondary)
                    .child(note)
                    .test_support(),
            ),
        )
        .child(div().flex_none().child(control))
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sections = Section::ALL.map(|section| self.render_section(section, cx));
        let content = match self.section {
            Section::Appearance => self.render_appearance(cx),
            Section::Git => self.render_git(cx),
            Section::Tools => self.render_tools(window, cx),
            Section::Accounts => div().child(self.accounts.clone()),
            Section::About => self.render_about(cx),
        };
        // The way to connect an account has a title of its own.
        let is_flow = self.section == Section::Accounts && self.accounts.read(cx).flow().is_some();
        let border = cx.theme().border;
        h_flex()
            .size_full()
            .items_start()
            .border_t_1()
            .border_color(border)
            .child(
                v_flex()
                    .id("settings-sections")
                    .role(Role::TabList)
                    .flex_none()
                    .w(ui(240.))
                    .h_full()
                    .px(ui(8.))
                    .py(ui(16.))
                    .gap(ui(2.))
                    .border_r_1()
                    .border_color(border)
                    .bg(colors(cx).panel)
                    .children(sections),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(ui(48.))
                    .py(ui(40.))
                    .gap(ui(20.))
                    .overflow_y_scrollbar()
                    .when(!is_flow, |it| {
                        it.child(
                            v_flex()
                                .child(
                                    div()
                                        .text_size(ui(28.))
                                        .line_height(ui(36.))
                                        .font_semibold()
                                        .child(self.section.name()),
                                )
                                .children(self.section.about().map(|about| {
                                    div().text_color(colors(cx).secondary).child(about)
                                })),
                        )
                    })
                    .child(content),
            )
    }
}
