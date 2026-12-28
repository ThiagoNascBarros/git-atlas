//! Wiring: carries screen events to the backend and its answers back.

mod saver;

use gitatlas_core::{
    config::{AppDirs, Settings, Startup, ThemeChoice},
    vcs::git::Git,
};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Task, Window,
    component::{TitleBar, WindowExt as _, notification::Notification, v_flex},
    div,
};

use crate::{
    theme::{self, colors, ui},
    views::repository::{RepositoryEvent, RepositoryView},
};

pub struct Workspace {
    dirs: AppDirs,
    settings: Settings,
    repository: Entity<RepositoryView>,
    /// Problems waiting for the window to show them.
    problems: Vec<SharedString>,
    saving: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(startup: Startup, _: Git, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Startup { dirs, settings, layout, problems } = startup;
        theme::apply(settings.theme, window, cx);
        let repository = cx.new(|cx| RepositoryView::new(layout, cx));
        let subscriptions = vec![
            cx.subscribe_in(&repository, window, Self::on_repository),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.settings.theme == ThemeChoice::System {
                    theme::apply(ThemeChoice::System, window, cx);
                }
            }),
            cx.on_app_quit(|this, _| this.finish_saving()),
        ];
        Self {
            dirs,
            settings,
            repository,
            problems: problems.into_iter().map(Into::into).collect(),
            saving: Task::ready(()),
            _subscriptions: subscriptions,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn repository(&self) -> &Entity<RepositoryView> {
        &self.repository
    }

    /// Shows a problem in the next frame, since most of them come from outside the window.
    fn report(&mut self, problem: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.problems.push(problem.into());
        cx.notify();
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
                window.push_notification(Notification::error(problem).autohide(false), cx);
            });
        }
        let colors = colors(cx);
        v_flex()
            .size_full()
            .bg(colors.window)
            .text_color(colors.text)
            .text_size(ui(13.))
            .line_height(ui(20.))
            .child(TitleBar::new().child("GitAtlas"))
            .child(div().flex_1().min_h_0().child(self.repository.clone()))
    }
}
