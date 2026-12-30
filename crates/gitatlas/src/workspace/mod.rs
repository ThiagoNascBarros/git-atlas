//! Wiring: carries screen events to the backend and its answers back.

mod accounts;
mod branches;
mod commits;
mod create;
mod flow;
mod large_files;
mod merge;
mod notice;
mod photos;
mod push;
mod questions;
mod rebase;
mod refused;
mod remake;
mod remotes;
mod saver;
mod session;
mod settings;
mod start;
mod submodules;
mod tabs;
mod tags;
mod templates;
mod worktrees;

use std::cell::Cell;

use gitatlas_core::{
    accounts::{AccountStore, Computer},
    config::{AppDirs, Layout, RecentStore, Settings, Startup, ThemeChoice},
    vcs::{
        engine::Direction,
        git::{Cancel, Git, GitVersion, PullMode},
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window,
    component::{StyledExt as _, TitleBar, WindowExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};

use self::{
    accounts::Connecting,
    notice::Notice,
    questions::{Asker, Askings},
    session::RepositorySession,
    tabs::{Content, Tab},
};
use crate::{
    actions::{
        CloseSettings, CloseTab, CreateBranch, CreateTag, FindCommit, NewTab, NextTab, OpenFolder,
        OpenSettings, PreviousTab, PutAway, Quit, Redo, Undo,
    },
    assets::AppIcon,
    theme::{self, colors, ui, ui_px},
    views::{
        ignore_form::{IgnoreForm, IgnoreFormEvent},
        journal::JournalView,
        repository::{RepositoryEvent, RepositoryView, menu::Request},
        settings::{Section, SettingsView},
        start::StartView,
        stash_form::{StashForm, StashFormEvent},
        tabs::TabsView,
        widgets::icon_button,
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
    reading_tools: Task<()>,
    focus_handle: FocusHandle,
    opening: Task<()>,
    reading_recents: Task<()>,
    /// For what talks to a server.
    asker: Asker,
    askings: Askings,
    /// The SSH of the user.
    computer: Computer,
    accounts: AccountStore,
    connecting: Option<Connecting>,
    /// Stops the clone that is running.
    cloning: Option<Cancel>,
    /// Waiting for the window to show them.
    notices: Vec<Notice>,
    saving: Task<()>,
    finding_photos: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(startup: Startup, git: Git, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Startup { dirs, settings, layout, session, computer, program, open, problems } =
            startup;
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
            // Without this, shortcuts stop working when what had the keyboard leaves the screen.
            cx.on_focus_lost(window, |this, window, cx| this.focus_handle.focus(window, cx)),
            cx.on_app_quit(|this, _| {
                // Git cleans up what did not finish.
                this.cloning.iter().for_each(Cancel::cancel);
                this.finish_saving()
            }),
        ];
        let (asker, heard) = Asker::new(program, computer.vault.clone());
        Self::listen_to_questions(heard, window, cx);
        let mut this = Self {
            recents: RecentStore::new(dirs.recent_file()),
            accounts: AccountStore::new(dirs.accounts_file()),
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
            reading_tools: Task::ready(()),
            focus_handle: cx.focus_handle(),
            opening: Task::ready(()),
            reading_recents: Task::ready(()),
            asker,
            askings: Askings::new(),
            computer,
            connecting: None,
            cloning: None,
            notices: problems.into_iter().map(|it| Notice::Problem(it.into())).collect(),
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
        Some(self.session()?.read(cx).view())
    }

    fn session(&self) -> Option<&Entity<RepositorySession>> {
        match &self.active_tab()?.content {
            Content::Ready(session) => Some(session),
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
        self.notices.push(Notice::Problem(problem.into()));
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
        match event.clone() {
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
            RepositoryEvent::Tools => {
                self.open_settings(window, cx);
                if let Some(view) = &self.settings_view {
                    view.update(cx, |view, cx| view.show(Section::Tools, cx));
                }
            }
            RepositoryEvent::Undo => self.go(Direction::Back, cx),
            RepositoryEvent::Redo => self.go(Direction::Forward, cx),
            RepositoryEvent::Stash => self.ask_stash(window, cx),
            RepositoryEvent::EditIgnore => self.edit_ignore(window, cx),
            RepositoryEvent::Templates => self.show_templates(window, cx),
            RepositoryEvent::Journal => self.show_journal(window, cx),
            RepositoryEvent::PullMode(mode) => self.set_pull(mode, cx),
            // For the session of the repository.
            RepositoryEvent::Fetch
            | RepositoryEvent::Pull
            | RepositoryEvent::PullAll
            | RepositoryEvent::Push
            | RepositoryEvent::Cancel
            | RepositoryEvent::StopHook
            | RepositoryEvent::Reflog => {}
            RepositoryEvent::Theme(choice) => self.set_theme(choice, window, cx),
            RepositoryEvent::Ask(request) => self.on_request(request, window, cx),
            RepositoryEvent::CreateBranch { name, from, switch } => {
                if let Some(session) = self.session().cloned() {
                    session.update(cx, |it, cx| it.create_branch(name, from, switch, cx));
                }
            }
            // For the session.
            RepositoryEvent::Abort => self.ask_abort(window, cx),
            RepositoryEvent::CloseComparison
            | RepositoryEvent::BackToComparison
            | RepositoryEvent::Resolve
            | RepositoryEvent::LeaveConflicts
            | RepositoryEvent::Continue
            | RepositoryEvent::Skip => {}
        }
    }

    /// Undoes or redoes in the repository on screen.
    fn go(&mut self, direction: Direction, cx: &mut Context<Self>) {
        if self.settings_view.is_none()
            && let Some(session) = self.session()
        {
            session.clone().update(cx, |it, cx| it.go(direction, cx));
        }
    }

    fn ask_stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session().cloned() else { return };
        let selected = session.read(cx).selected_files(cx);
        let form = cx.new(|cx| StashForm::new(selected, window, cx));
        cx.subscribe_in(&form, window, move |_, _, event, window, cx| {
            let StashFormEvent::Stash { message, new_files, chosen } = event.clone();
            session.update(cx, |it, cx| it.stash(message, new_files, chosen, cx));
            window.close_dialog(cx);
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            // Enter is for the form. Without motion, the dialog would leave before the form tells.
            let dialog = dialog.on_ok(|_, _, _| false);
            dialog.w(ui_px(440., cx)).title("Guardar alterações para depois").child(form.clone())
        });
    }

    fn edit_ignore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session().cloned() else { return };
        let content = session.read(cx).ignore_file(cx);
        cx.spawn_in(window, async move |this, cx| {
            let content = content.await;
            this.update_in(cx, |this, window, cx| match content {
                Ok(content) => Self::open_ignore(session, content, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_ignore(
        session: Entity<RepositorySession>,
        content: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = cx.new(|cx| IgnoreForm::new(content, window, cx));
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let IgnoreFormEvent::Save { shown, text } = event.clone() else {
                return window.close_dialog(cx);
            };
            let (form, window) = (form.clone(), window.window_handle());
            let then = move |is_saved: bool, cx: &mut Context<RepositorySession>| match is_saved {
                true => cx.defer(move |cx| {
                    window.update(cx, |_, window, cx| window.close_dialog(cx)).ok();
                }),
                false => form.update(cx, |form, cx| form.failed(cx)),
            };
            session.update(cx, |it, cx| it.save_ignore_file(shown, text, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            dialog.w(ui_px(560., cx)).title(".gitignore").child(form.clone())
        });
    }

    fn show_journal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else { return };
        let entries = session.read(cx).journal(cx);
        cx.spawn_in(window, async move |this, cx| {
            let entries = entries.await;
            this.update_in(cx, |this, window, cx| match entries {
                Ok(entries) => {
                    let journal = cx.new(|_| JournalView::new(entries));
                    window.open_dialog(cx, move |dialog, _, cx| {
                        let title = "Diário de operações";
                        dialog.w(ui_px(680., cx)).title(title).child(journal.clone())
                    });
                }
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    fn set_pull(&mut self, mode: PullMode, cx: &mut Context<Self>) {
        self.settings.pull = Some(mode);
        for tab in &self.tabs {
            if let Content::Ready(session) = &tab.content {
                let view = session.read(cx).view().clone();
                view.update(cx, |view, cx| view.set_pull(Some(mode), cx));
            }
        }
        self.save_settings(cx);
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

/// The keyboard is in a text field, which has its own way back. Without anything left to undo there,
/// the shortcut must not go on to the repository.
fn is_writing(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("Input"))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for notice in std::mem::take(&mut self.notices) {
            window.defer(cx, move |window, cx| window.push_notification(notice.toast(), cx));
        }
        // The same when nothing has it yet.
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
            .key_context(match self.settings_view {
                Some(_) => "Workspace Settings",
                None => "Workspace",
            })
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
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                if !is_writing(window) {
                    this.go(Direction::Back, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Redo, window, cx| {
                if !is_writing(window) {
                    this.go(Direction::Forward, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PutAway, window, cx| {
                this.on_shortcut(Request::PutAway, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CreateBranch, window, cx| {
                this.on_shortcut(Request::CreateBranch(None), window, cx);
            }))
            .on_action(cx.listener(|this, _: &CreateTag, window, cx| {
                this.on_shortcut(Request::CreateTag(None), window, cx);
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
