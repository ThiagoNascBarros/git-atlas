//! Wiring: carries screen events to the backend and its answers back.

mod saver;
mod start;

use gitatlas_core::{
    config::{AppDirs, Layout, RecentStore, Settings, Startup, ThemeChoice},
    vcs::git::{Git, GitVersion},
};
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window,
    component::{TitleBar, WindowExt as _, notification::NotificationType, v_flex},
    div,
};

use crate::{
    actions::{OpenFolder, Quit},
    theme::{self, colors, ui},
    views::{
        repository::{RepositoryEvent, RepositoryView},
        start::StartView,
        widgets::toast,
    },
};

#[derive(Debug, Clone)]
pub enum Screen {
    Start,
    Repository(Entity<RepositoryView>),
}

pub struct Workspace {
    dirs: AppDirs,
    settings: Settings,
    layout: Layout,
    recents: RecentStore,
    git: Git,
    /// `None` until it answers.
    git_version: Option<GitVersion>,
    screen: Screen,
    start: Entity<StartView>,
    focus_handle: FocusHandle,
    opening: Task<()>,
    reading_recents: Task<()>,
    watching: Option<Subscription>,
    /// Problems waiting for the window to show them.
    problems: Vec<SharedString>,
    saving: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(startup: Startup, git: Git, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Startup { dirs, settings, layout, open, problems } = startup;
        theme::apply(settings.theme, window, cx);
        let start = cx.new(|cx| StartView::new(dirs.home.clone(), window, cx));
        let subscriptions = vec![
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
            screen: Screen::Start,
            start,
            focus_handle: cx.focus_handle(),
            opening: Task::ready(()),
            reading_recents: Task::ready(()),
            watching: None,
            problems: problems.into_iter().map(Into::into).collect(),
            saving: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.check_git(cx);
        this.read_recents(cx);
        if let Some(path) = open {
            this.open(path, window, cx);
        }
        this
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn start(&self) -> &Entity<StartView> {
        &self.start
    }

    /// The repository on screen.
    pub fn repository(&self) -> Option<&Entity<RepositoryView>> {
        match &self.screen {
            Screen::Start => None,
            Screen::Repository(view) => Some(view),
        }
    }

    /// An old Git can only read.
    fn update_read_only(&mut self, cx: &mut Context<Self>) {
        let old = self.git_version.filter(|version| !version.can_write());
        if let Screen::Repository(view) = &self.screen {
            view.update(cx, |view, cx| view.set_read_only(old, cx));
        }
    }

    /// Shows a problem in the next frame, since most of them come from outside the window.
    fn report(&mut self, problem: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.problems.push(problem.into());
        cx.notify();
    }

    /// The start screen has the name of the app in it, so its title bar is empty.
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = self.repository().map(|view| view.read(cx).name());
        TitleBar::new().children(name)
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
                let file = self.dirs.layout_file();
                self.save(move || layout.save(&file), cx);
            }
            RepositoryEvent::Theme(choice) => self.set_theme(choice, window, cx),
        }
    }

    fn set_theme(&mut self, choice: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = choice;
        theme::apply(choice, window, cx);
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
        let colors = colors(cx);
        let screen = match &self.screen {
            Screen::Start => self.start.clone().into_any_element(),
            Screen::Repository(view) => view.clone().into_any_element(),
        };
        v_flex()
            .id("workspace")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| {
                this.choose_folder(window, cx);
            }))
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .size_full()
            .bg(colors.window)
            .text_color(colors.text)
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(self.render_title_bar(cx))
            .child(div().flex_1().min_h_0().child(screen))
    }
}
