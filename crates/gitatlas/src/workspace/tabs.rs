//! One tab for each open repository, and the session that brings them back.

use std::path::PathBuf;

use gitatlas_core::{
    config::Session,
    vcs::{
        engine::Engine,
        git::{Repository, Status},
    },
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, Window,
    component::{
        Icon,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
};
use jiff::Timestamp;

use super::{
    Workspace,
    notice::Notice,
    session::{RepositorySession, SessionEvent},
};
use crate::{
    assets::AppIcon,
    text::short_path,
    theme::{colors, ui},
    views::{
        tabs::{TabItem, TabsEvent, TabsView},
        widgets::empty,
    },
};

pub(super) struct Tab {
    pub path: PathBuf,
    pub content: Content,
}

pub(super) enum Content {
    /// From the last session: only read once it is in front.
    Waiting,
    Reading,
    Ready(Entity<RepositorySession>),
    Failed(SharedString),
}

/// What was read of a repository to show it.
pub(super) struct Opened {
    pub repository: Repository,
    pub status: Status,
}

impl Workspace {
    pub(super) fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active?)
    }

    pub(super) fn restore(
        &mut self,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = |path| Tab { path, content: Content::Waiting };
        self.tabs = session.tabs.into_iter().map(tab).collect();
        self.show(session.active, window, cx);
    }

    /// Brings a tab to the front, or the start screen.
    pub(super) fn show(
        &mut self,
        active: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active = active;
        // What had the keyboard may leave the screen, and the shortcuts would go with it.
        self.focus_handle.focus(window, cx);
        match active {
            None => self.read_recents(cx),
            Some(index) => self.read_tab(index, window, cx),
        }
        self.focus_history(window, cx);
        self.tabs_changed(cx);
    }

    /// The arrows go around the commits as soon as there is a repository, unless the user is
    /// already somewhere else.
    fn focus_history(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Tab { content: Content::Ready(session), .. }) = self.active_tab()
            && self.focus_handle.is_focused(window)
        {
            let history = session.read(cx).view().read(cx).history().clone();
            history.update(cx, |history, cx| history.focus(window, cx));
        }
    }

    /// Reads the repository of a tab that is not ready yet.
    fn read_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        if !matches!(tab.content, Content::Waiting | Content::Failed(_)) {
            return;
        }
        tab.content = Content::Reading;
        let (git, path) = (self.git.clone(), tab.path.clone());
        let opened = cx.background_spawn({
            let path = path.clone();
            async move { super::start::open(&git, &path) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            this.update_in(cx, |this, window, cx| {
                // Tabs may have moved or closed meanwhile.
                let Some(index) = this.tabs.iter().position(|tab| tab.path == path) else { return };
                let content = match opened {
                    Ok(opened) => this.ready(opened, window, cx),
                    Err(problem) => Content::Failed(problem.into()),
                };
                this.tabs[index].content = content;
                this.focus_history(window, cx);
                this.update_read_only(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn ready(&mut self, opened: Opened, window: &mut Window, cx: &mut Context<Self>) -> Content {
        let Opened { repository, status } = opened;
        let layout = self.layout;
        let engine = Engine::new(repository.clone(), self.dirs.journal_folder(repository.root()));
        let asker = self.asker.clone();
        let session =
            cx.new(|cx| RepositorySession::new(engine, asker, status, layout, window, cx));
        let tools = self.settings.tools.clone();
        session.update(cx, |it, cx| it.read_tools(tools, cx));
        let view = session.read(cx).view().clone();
        let pull = self.settings.pull;
        view.update(cx, |view, cx| view.set_pull(pull, cx));
        let every = self.settings.auto_fetch;
        session.update(cx, |it, cx| it.set_auto_fetch(every, cx));
        cx.subscribe_in(&view, window, Self::on_repository).detach();
        self.read_templates(&view, repository.root(), cx);
        cx.subscribe_in(&session, window, |this, session, event, window, cx| {
            let from = session.downgrade();
            this.notices.push(match event.clone() {
                SessionEvent::Problem(problem) => Notice::Problem(problem),
                SessionEvent::CommitFailed(problem) => {
                    Notice::CommitFailed { problem, session: from.entity_id() }
                }
                SessionEvent::CommitSolved => {
                    return Notice::take_back_commit(from.entity_id(), window, cx);
                }
                SessionEvent::Told(text) => Notice::Told(text),
                SessionEvent::Attention(text) => Notice::Attention(text),
                SessionEvent::Halfway(text) => Notice::Halfway { text, session: from.entity_id() },
                SessionEvent::OperationEnded => {
                    return Notice::take_back_halfway(from.entity_id(), window, cx);
                }
                SessionEvent::Done { text, entry } => Notice::Done { text, entry, session: from },
                SessionEvent::Rejected { branch, remote, commits } => {
                    let workspace = cx.weak_entity();
                    Notice::Rejected { branch, remote, commits, session: from, workspace }
                }
                SessionEvent::NoRemote => {
                    Notice::NoRemote { session: from, workspace: cx.weak_entity() }
                }
                SessionEvent::InTheWay { trip, files } => {
                    return Self::ask_carry(session, trip, files, window, cx);
                }
            });
            cx.notify();
        })
        .detach();
        Content::Ready(session)
    }

    /// Shows a repository that was just opened, in its tab if it already has one.
    pub(super) fn show_opened(
        &mut self,
        opened: Opened,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = opened.repository.root().to_path_buf();
        let index = self.tabs.iter().position(|tab| tab.path == path);
        let is_ready = index.is_some_and(|it| matches!(self.tabs[it].content, Content::Ready(_)));
        let index = index.unwrap_or_else(|| {
            self.tabs.push(Tab { path: path.clone(), content: Content::Waiting });
            self.tabs.len() - 1
        });
        if !is_ready {
            self.tabs[index].content = self.ready(opened, window, cx);
        }
        self.show(Some(index), window, cx);
        self.update_read_only(cx);
        self.change_recents(move |recents| recents.touch(&path, Timestamp::now()), cx);
    }

    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        let active = match self.active {
            // The one that takes its place, or the last one.
            Some(active) if active == index => {
                self.tabs.len().checked_sub(1).map(|it| it.min(index))
            }
            Some(active) if active > index => Some(active - 1),
            active => active,
        };
        self.show(active, window, cx);
    }

    /// Leaves everything, as when the window goes away.
    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.active = None;
        cx.notify();
    }

    /// Goes around the tabs.
    pub(super) fn step_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.len() as isize;
        if count > 0 {
            let from = self.active.map_or(if step > 0 { -1 } else { 0 }, |active| active as isize);
            self.show(Some((from + step).rem_euclid(count) as usize), window, cx);
        }
    }

    pub(super) fn on_tabs(
        &mut self,
        _: &Entity<TabsView>,
        event: &TabsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            TabsEvent::Activate(index) => self.show(Some(index), window, cx),
            TabsEvent::Close(index) => self.close_tab(index, window, cx),
            TabsEvent::New => self.show(None, window, cx),
        }
    }

    fn tabs_changed(&mut self, cx: &mut Context<Self>) {
        let items = self.tabs.iter().map(|tab| {
            let name = tab.path.file_name().unwrap_or(tab.path.as_os_str());
            TabItem {
                name: name.to_string_lossy().into_owned().into(),
                path: short_path(&tab.path, &self.dirs.home).into(),
            }
        });
        let (items, active) = (items.collect(), self.active);
        self.strip.update(cx, |strip, cx| strip.set(items, active, cx));
        let tabs = self.tabs.iter().map(|tab| tab.path.clone()).collect();
        let session = Session { tabs, active };
        let file = self.dirs.session_file();
        self.save(move || session.save(&file), cx);
        cx.notify();
    }

    pub(super) fn render_content(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((index, tab)) = self.active.zip(self.active_tab()) else {
            return self.start.clone().into_any_element();
        };
        let problem = match &tab.content {
            Content::Ready(session) => return session.read(cx).view().clone().into_any_element(),
            Content::Waiting | Content::Reading => {
                return empty("Lendo o repositório...", cx)
                    .size_full()
                    .bg(colors(cx).panel)
                    .into_any_element();
            }
            Content::Failed(problem) => problem.clone(),
        };
        let retry = cx.listener(move |this: &mut Self, _: &gpui_kit::ClickEvent, window, cx| {
            this.show(Some(index), window, cx);
        });
        let close = cx.listener(move |this: &mut Self, _: &gpui_kit::ClickEvent, window, cx| {
            this.close_tab(index, window, cx);
        });
        v_flex()
            .size_full()
            // The active tab joins it, as it joins the toolbar.
            .bg(colors(cx).panel)
            .items_center()
            .justify_center()
            .gap(ui(16.))
            .child(Icon::new(AppIcon::Warning).size(ui(32.)).text_color(colors(cx).warning))
            .child(div().max_w(ui(560.)).text_center().child(problem))
            .child(
                h_flex()
                    .gap(ui(8.))
                    .child(Button::new("retry").primary().label("Tentar de novo").on_click(retry))
                    .child(Button::new("close-failed").label("Fechar a aba").on_click(close)),
            )
            .into_any_element()
    }
}
