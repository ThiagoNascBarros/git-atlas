//! What the user chooses, and the Git in use.

use std::path::PathBuf;

use gitatlas_core::{
    config::AutoFetch,
    system,
    tools::{Purpose, Toolbox},
    vcs::git::Git,
};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, PathPromptOptions, SharedString, Window,
    component::{WindowExt as _, notification::NotificationType},
};

use super::{Workspace, tabs::Content};
use crate::views::{
    accounts::AccountsView,
    settings::{SettingsEvent, SettingsView},
    widgets::toast,
};

impl Workspace {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_view.is_some() {
            return;
        }
        let (settings, git) = (self.settings.clone(), self.describe_git());
        let accounts = cx.new(|_| AccountsView::new(self.computer.clone()));
        cx.subscribe_in(&accounts, window, Self::on_accounts).detach();
        let view = cx.new(|_| SettingsView::new(settings, git, accounts));
        cx.subscribe_in(&view, window, Self::on_settings).detach();
        self.settings_view = Some(view);
        // Some may have been installed since the last time.
        self.read_tools(cx);
        self.read_accounts(cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_view = None;
        self.connecting = None;
        cx.notify();
    }

    /// Shows what changed in the settings screen, if it is open.
    pub(super) fn settings_changed(&mut self, cx: &mut Context<Self>) {
        let (settings, git) = (self.settings.clone(), self.describe_git());
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.update(settings, git, cx));
        }
    }

    fn describe_git(&self) -> SharedString {
        let version = match self.git_version {
            Some(version) => format!("Git {version}"),
            None => "Git não encontrado".to_owned(),
        };
        match self.git.path() {
            Some(path) => format!("{version}, em {}", path.display()).into(),
            None => version.into(),
        }
    }

    fn on_settings(
        &mut self,
        _: &Entity<SettingsView>,
        event: &SettingsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            SettingsEvent::Theme(choice) => self.set_theme(choice, window, cx),
            SettingsEvent::ReduceMotion(reduce) => {
                self.settings.reduce_motion = reduce;
                cx.set_reduce_motion(reduce);
                self.settings_changed(cx);
                self.save_settings(cx);
            }
            SettingsEvent::AuthorPhotos(allowed) => {
                self.settings.author_photos = allowed;
                self.update_photos(cx);
                self.settings_changed(cx);
                self.save_settings(cx);
            }
            SettingsEvent::Tool(purpose, ref setting) => {
                let tools = &mut self.settings.tools;
                match purpose {
                    Purpose::Merge => tools.merge = setting.clone(),
                    Purpose::Compare => tools.compare = setting.clone(),
                }
                self.settings_changed(cx);
                self.save_settings(cx);
                self.read_tools(cx);
            }
            SettingsEvent::AutoFetch(every) => self.set_auto_fetch(every, cx),
            SettingsEvent::ChooseGit => self.choose_git(window, cx),
            SettingsEvent::CopyReport => self.copy_report(window, cx),
        }
    }

    /// Finds the other programs again, for the open repositories and for the settings.
    fn read_tools(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let Content::Ready(session) = &tab.content {
                let settings = self.settings.tools.clone();
                session.update(cx, |it, cx| it.read_tools(settings, cx));
            }
        }
        // A repository can have its own.
        let folder = self.session().map(|it| it.read(cx).root().to_path_buf());
        let folder = folder.unwrap_or_else(|| self.dirs.home.clone());
        let (git, settings) = (self.git.clone(), self.settings.tools.clone());
        let tools = cx.background_spawn(async move { Toolbox::read(&git, &folder, &settings) });
        self.reading_tools = cx.spawn(async move |this, cx| {
            let tools = tools.await;
            this.update(cx, |this, cx| {
                if let Some(view) = &this.settings_view {
                    view.update(cx, |view, cx| view.set_tools(tools, cx));
                }
            })
            .ok();
        });
    }

    fn set_auto_fetch(&mut self, every: AutoFetch, cx: &mut Context<Self>) {
        self.settings.auto_fetch = every;
        for tab in &self.tabs {
            if let Content::Ready(session) = &tab.content {
                session.update(cx, |it, cx| it.set_auto_fetch(every, cx));
            }
        }
        self.settings_changed(cx);
        self.save_settings(cx);
    }

    fn choose_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Usar este Git".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            if let Some(path) = paths.into_iter().next() {
                this.update_in(cx, |this, window, cx| this.use_git(path, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Changes the Git in use, but only to one that answers.
    pub fn use_git(&mut self, program: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let git = Git::new(&program);
        let version = cx.background_spawn({
            let git = git.clone();
            async move { git.version() }
        });
        cx.spawn_in(window, async move |this, cx| {
            let version = version.await;
            this.update_in(cx, |this, window, cx| {
                if version.is_err() {
                    let name = program.display();
                    let problem = format!("{name} não é um Git que funcione. O de antes continua.");
                    return this.report(problem, cx);
                }
                this.git = git;
                this.settings.git_program = Some(program);
                this.save_settings(cx);
                this.check_git(cx);
                // The open repositories are read again with it.
                for tab in &mut this.tabs {
                    tab.content = Content::Waiting;
                }
                this.show(this.active, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn copy_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let version = self.git_version.map_or("não encontrado".to_owned(), |it| it.to_string());
        let app = env!("CARGO_PKG_VERSION");
        let system = cx.background_spawn(async { system::describe() });
        cx.spawn_in(window, async move |_, cx| {
            let text = format!("GitAtlas {app}\nGit {version}\nSistema: {}", system.await);
            cx.update(|window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                window.push_notification(toast(NotificationType::Success, "Copiado"), cx);
            })
            .ok();
        })
        .detach();
    }
}
