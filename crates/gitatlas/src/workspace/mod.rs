//! Wiring: carries screen events to the backend and its answers back.

mod photos;
mod saver;
mod session;
mod settings;
mod start;
mod tabs;

use gitatlas_core::{
    config::{AppDirs, Layout, RecentStore, Settings, Startup, ThemeChoice},
    vcs::git::{Git, GitVersion},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window,
    component::{
        StyledExt as _, TitleBar, WindowExt as _, h_flex, notification::NotificationType, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};

use self::tabs::{Content, Tab};
use crate::{
    actions::{
        CloseSettings, CloseTab, FindCommit, NewTab, NextTab, OpenFolder, OpenSettings,
        PreviousTab, Quit,
    },
    assets::AppIcon,
    theme::{self, colors, ui},
    views::{
        repository::{RepositoryEvent, RepositoryView},
        settings::SettingsView,
        start::StartView,
        tabs::TabsView,
        widgets::{icon_button, toast},
    },
};

pub struct Workspace {
    dirs: AppDirs,
    settings: Settings,
    layout: Layout,
    recents: RecentStore,
    git: Git,
    /// `None` until it answers.
    git_version: Option<GitVersion>,
    tabs: Vec<Tab>,
    /// The tab in front. `None` is the start screen.
    active: Option<usize>,
    strip: Entity<TabsView>,
    start: Entity<StartView>,
    /// Over the tabs while it is open.
    settings_view: Option<Entity<SettingsView>>,
    focus_handle: FocusHandle,
    opening: Task<()>,
    reading_recents: Task<()>,
    /// Problems waiting for the window to show them.
    problems: Vec<SharedString>,
    saving: Task<()>,
    finding_photos: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(startup: Startup, git: Git, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Startup { dirs, settings, layout, session, open, problems } = startup;
        theme::apply(settings.theme, window, cx);
        cx.set_reduce_motion(settings.reduce_motion);
        let git = settings.git_program.as_ref().map_or(git, Git::new);
        let start = cx.new(|cx| StartView::new(dirs.home.clone(), window, cx));
        let strip = cx.new(|_| TabsView::default());
        let subscriptions = vec![
            cx.subscribe_in(&strip, window, Self::on_tabs),
            cx.subscribe_in(&start, window, Self::on_start),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.settings.theme == ThemeChoice::System {
                    theme::apply(ThemeChoice::System, window, cx);
                }
            }),
            cx.on_app_quit(|this, _| this.finish_saving()),
        ];
        let mut this = Self {
            recents: RecentStore::new(dirs.recent_file()),
            dirs,
            settings,
            layout,
            git,
            git_version: None,
            tabs: Vec::new(),
            active: None,
            strip,
            start,
            settings_view: None,
            focus_handle: cx.focus_handle(),
            opening: Task::ready(()),
            reading_recents: Task::ready(()),
            problems: problems.into_iter().map(Into::into).collect(),
            saving: Task::ready(()),
            finding_photos: Vec::new(),
            _subscriptions: subscriptions,
        };
        this.update_photos(cx);
        this.check_git(cx);
        this.restore(session, window, cx);
        if let Some(path) = open {
            this.open(path, window, cx);
        }
        this
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    pub fn strip(&self) -> &Entity<TabsView> {
        &self.strip
    }

    pub fn start(&self) -> &Entity<StartView> {
        &self.start
    }

    /// The repository on screen.
    pub fn repository<'a>(&self, cx: &'a App) -> Option<&'a Entity<RepositoryView>> {
        match &self.active_tab()?.content {
            Content::Ready(session) => Some(session.read(cx).view()),
            _ => None,
        }
    }

    /// An old Git can only read.
    fn update_read_only(&mut self, cx: &mut Context<Self>) {
        let old = self.git_version.filter(|version| !version.can_write());
        for tab in &self.tabs {
            if let Content::Ready(session) = &tab.content {
                let view = session.read(cx).view().clone();
                view.update(cx, |view, cx| view.set_read_only(old, cx));
            }
        }
    }

    /// Shows a problem in the next frame, since most of them come from outside the window.
    fn report(&mut self, problem: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.problems.push(problem.into());
        cx.notify();
    }

    /// The tabs are in the title bar. With none open, it only moves the window.
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = TitleBar::new().h(ui(40.)).pl(ui(14.)).border_0().bg(colors(cx).window);
        if self.settings_view.is_some() {
            let back = icon_button("back", AppIcon::ArrowLeft, "Voltar")
                .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)));
            let title = h_flex()
                .gap(ui(12.))
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(back),
                )
                .child(div().font_semibold().child("Configurações"));
            return bar.bg(colors(cx).panel).pl(ui(10.)).child(title);
        }
        bar.when(!self.tabs.is_empty(), |bar| bar.child(self.strip.clone()))
    }

    fn on_repository(
        &mut self,
        _: &Entity<RepositoryView>,
        event: &RepositoryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            RepositoryEvent::Layout(layout) => {
                self.layout = layout;
                for tab in &self.tabs {
                    if let Content::Ready(session) = &tab.content {
                        let view = session.read(cx).view().clone();
                        view.update(cx, |view, cx| view.set_layout(layout, cx));
                    }
                }
                let file = self.dirs.layout_file();
                self.save(move || layout.save(&file), cx);
            }
            RepositoryEvent::Settings => self.open_settings(window, cx),
            RepositoryEvent::Theme(choice) => self.set_theme(choice, window, cx),
        }
    }

    fn set_theme(&mut self, choice: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = choice;
        theme::apply(choice, window, cx);
        self.settings_changed(cx);
        self.save_settings(cx);
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let (settings, file) = (self.settings.clone(), self.dirs.settings_file());
        self.save(move || settings.save(&file), cx);
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for problem in std::mem::take(&mut self.problems) {
            window.defer(cx, move |window, cx| {
                window
                    .push_notification(toast(NotificationType::Error, problem).autohide(false), cx);
            });
        }
        // Without this, shortcuts stop working once the focused element leaves the screen.
        if window.focused(cx).is_none() {
            self.focus_handle.focus(window, cx);
        }
        let content = match &self.settings_view {
            Some(view) => view.clone().into_any_element(),
            None => self.render_content(cx),
        };
        let colors = colors(cx);
        v_flex()
            .id("workspace")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| {
                this.choose_folder(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.show(None, window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                if let Some(active) = this.active {
                    this.close_tab(active, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.step_tab(-1, window, cx);
            }))
            .when(self.settings_view.is_some(), |it| it.key_context("Settings"))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseSettings, _, cx| this.close_settings(cx)))
            .on_action(cx.listener(|this, _: &FindCommit, window, cx| {
                if this.settings_view.is_none()
                    && let Some(repository) = this.repository(cx)
                {
                    let search = repository.read(cx).search().clone();
                    search.update(cx, |search, cx| search.focus(window, cx));
                }
            }))
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .size_full()
            .bg(colors.window)
            .text_color(colors.text)
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(self.render_title_bar(cx))
            .child(div().flex_1().min_h_0().child(content))
    }
}
