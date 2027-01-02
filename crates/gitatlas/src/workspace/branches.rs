//! What the menus ask for, and the questions that come before some of it.

use std::{cell::Cell, path::PathBuf};

use gitatlas_core::vcs::{engine::Carry, git::References};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, ParentElement as _, SharedString,
    Window,
    component::{WindowExt as _, notification::NotificationType},
};

use super::{
    Workspace,
    session::{ArrangeAt, RepositorySession, SessionEvent, Trip},
};
use crate::{
    theme::ui_px,
    views::{
        abort_form::{AbortForm, AbortFormEvent},
        branch_form::{RenameForm, RenameFormEvent},
        delete_form::{DeleteForm, DeleteFormEvent},
        repository::{comparison::Sides, menu::Request},
        switch_form::{SwitchForm, SwitchFormEvent},
        widgets::toast,
    },
};

impl Workspace {
    /// From the keyboard, wherever it is.
    pub(super) fn on_shortcut(
        &mut self,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Behind the settings or a question, nobody sees what would happen.
        let is_covered = self.settings_view.is_some() || window.has_active_dialog(cx);
        let is_read_only = self.git_version.is_some_and(|version| !version.can_write());
        if !is_covered && !is_read_only {
            self.on_request(request, window, cx);
        }
    }

    pub(super) fn on_request(
        &mut self,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session().cloned() else { return };
        match request {
            Request::Switch(place) => {
                session.update(cx, |it, cx| it.travel(Trip::Switch(place), Carry::IfItFits, cx));
            }
            Request::Pull(branch) => session.update(cx, |it, cx| it.pull(branch, cx)),
            Request::Push(branch) => session.update(cx, |it, cx| it.push(branch, cx)),
            Request::FetchFrom(remote) => session.update(cx, |it, cx| it.fetch_from(remote, cx)),
            Request::CopyAddress(remote) => Self::copy_address(&session, remote, window, cx),
            Request::Remotes => self.show_remotes(session, false, window, cx),
            Request::CreateBranch(from) => {
                let view = session.read(cx).view().clone();
                view.update(cx, |view, cx| view.ask_branch(from, window, cx));
            }
            Request::Rebase(onto) => Self::ask_rebase(session, onto, window, cx),
            Request::Arrange(onto) => {
                Self::arrange(session, ArrangeAt::Onto(onto), window, cx);
            }
            Request::ArrangeFrom(commit) => {
                Self::arrange(session, ArrangeAt::From(commit), window, cx);
            }
            Request::CreateTag(target) => Self::ask_tag(&session, target, window, cx),
            Request::SendTag { remote, name } => {
                session.update(cx, |it, cx| it.send_tag(remote, name, cx));
            }
            Request::DeleteTag(name) => Self::ask_delete_tag(session, name, window, cx),
            Request::Rename(name) => Self::ask_rename(&session, name, window, cx),
            Request::Reword(commit) => Self::ask_message(session, vec![commit], window, cx),
            Request::JoinCommits(commits) => Self::ask_message(session, commits, window, cx),
            Request::Split(commit) => Self::ask_split(session, commit, window, cx),
            Request::Delete(name) => Self::ask_delete(session, name, window, cx),
            Request::DeleteRemote { remote, name } => {
                Self::ask_delete_remote(session, remote, name, window, cx);
            }
            Request::Merge { from, into } => Self::ask_merge(session, from, into, window, cx),
            Request::Finish(branch) => Self::ask_finish(session, branch, window, cx),
            Request::FlowNames => Self::ask_flow_names(session, window, cx),
            Request::Join(joining) => {
                let told = session.downgrade();
                let then = move |problem: Option<String>, cx: &mut App| {
                    let Some(problem) = problem else { return };
                    told.update(cx, |_, cx| cx.emit(SessionEvent::Problem(problem.into()))).ok();
                };
                session.update(cx, |it, cx| it.merge(joining, then, cx));
            }
            Request::Apply(commits) => session.update(cx, |it, cx| it.apply(commits, cx)),
            Request::Revert(commits) => session.update(cx, |it, cx| it.revert(commits, cx)),
            Request::Reset(target, how) => Self::ask_reset(session, target, how, window, cx),
            Request::Drop { from, into, at } => {
                Self::ask_dropped(session, from, into, at, window, cx);
            }
            Request::Compare { old, new } => {
                session.update(cx, |it, cx| it.compare(Sides { old, new }, cx));
            }
            Request::CompareWith(from) => {
                session.update(cx, |it, cx| it.compare_with(from, cx));
            }
            Request::Open(menu) => {
                let view = session.read(cx).view().clone();
                view.update(cx, |view, cx| view.open_menu(menu, window, cx));
            }
            Request::Stash(action, hash) => {
                session.update(cx, |it, cx| it.on_stash(action, hash, cx));
            }
            Request::StageAll => session.update(cx, RepositorySession::stage_all),
            Request::DiscardAll => session.update(cx, RepositorySession::discard_all),
            Request::PutAway => {
                if session.read(cx).view().read(cx).can_put_away() {
                    self.ask_stash(window, cx);
                }
            }
            Request::Graph(change) => {
                session.update(cx, |it, cx| it.change_graph(change, cx));
            }
            Request::CreateWorktree(branch) => self.ask_worktree(&session, branch, window, cx),
            Request::RemoveWorktree(path) => self.ask_leave(session, path, window, cx),
            Request::AddSubmodule => self.ask_submodule(&session, window, cx),
            Request::UpdateSubmodules(paths) => {
                session.update(cx, |it, cx| it.update_submodules(paths, cx));
            }
            Request::UseSubmodule(path) => session.update(cx, |it, cx| it.use_submodule(path, cx)),
            Request::RemoveSubmodule(path) => {
                self.ask_remove_submodule(session, path, window, cx);
            }
            Request::OpenSubmodule(path) => {
                let folder = session.read(cx).root().join(path);
                self.open(folder, window, cx);
            }
            Request::LargeFiles => self.ask_large_files(session, window, cx),
            Request::OpenTab(path) => self.open(path, window, cx),
            Request::OpenFolder(path) => cx.open_with_system(&path),
            Request::Bisect(step) => session.update(cx, |it, cx| it.on_bisect(step, cx)),
            Request::Copied(text) => {
                window.push_notification(toast(NotificationType::Success, text), cx);
            }
        }
    }

    fn ask_rename(
        session: &Entity<RepositorySession>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = cx.new(|cx| RenameForm::new(name.clone(), window, cx));
        let title = format!("Renomear {name}");
        let session = session.clone();
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let RenameFormEvent::Rename(to) = event.clone() else {
                return window.close_dialog(cx);
            };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            session.update(cx, |it, cx| it.rename_branch(name.clone(), to, then, cx));
        })
        .detach();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if is_first.replace(false) {
                form.update(cx, |form, cx| form.focus(window, cx));
            }
            let title = SharedString::from(title.clone());
            // Enter is for the form, that only closes once it is done.
            dialog.w(ui_px(440., cx)).title(title).child(form.clone()).on_ok(|_, _, _| false)
        });
    }

    fn ask_delete(
        session: Entity<RepositorySession>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lonely = session.read(cx).only_in_branch(name.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let lonely = lonely.await;
            this.update_in(cx, |this, window, cx| match lonely {
                Ok(lonely) => Self::open_delete(session, name, lonely, window, cx),
                Err(error) => this.report(error.to_string(), cx),
            })
            .ok();
        })
        .detach();
    }

    /// `lonely` is how many commits only this branch has.
    fn open_delete(
        session: Entity<RepositorySession>,
        name: String,
        lonely: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = session.read(cx).view().read(cx);
        let there = on_server(view.references().read(cx).references(), &name);
        let lost = match lonely {
            0 => "Os commits dela também estão em outra branch ou tag.".to_owned(),
            1 => "1 commit desta branch não está em nenhuma outra.".to_owned(),
            number => format!("{number} commits desta branch não estão em nenhuma outra."),
        };
        let about = format!("{lost} Você pode desfazer enquanto o GitAtlas guardar a cópia.");
        let server = there.as_ref().map(|(remote, _)| {
            format!("Excluir também do {remote}. Isto não dá para desfazer.").into()
        });
        let title = format!("Excluir {name}?");
        let form = cx.new(|_| DeleteForm::new(about, server, "Excluir branch"));
        Self::open_question(form, title, window, cx, move |also_there, then, cx| {
            let server = there.clone().filter(|_| also_there);
            session.update(cx, |it, cx| it.delete_branch(name.clone(), server, then, cx));
        });
    }

    fn ask_delete_remote(
        session: Entity<RepositorySession>,
        remote: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let about = format!(
            "A branch sai do {remote} para todos que usam este repositório. Isto não dá para \
             desfazer."
        );
        let title = format!("Excluir {name} do {remote}?");
        let form = cx.new(|_| DeleteForm::new(about, None, format!("Excluir do {remote}")));
        Self::open_question(form, title, window, cx, move |_, then, cx| {
            let (remote, name) = (remote.clone(), name.clone());
            session.update(cx, |it, cx| it.delete_remote_branch(remote, name, then, cx));
        });
    }

    pub(super) fn open_question(
        form: Entity<DeleteForm>,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        delete: impl Fn(bool, Box<Then>, &mut App) + 'static,
    ) {
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            let DeleteFormEvent::Delete { also_there } = *event else {
                return window.close_dialog(cx);
            };
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            delete(also_there, Box::new(then), cx);
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (title, submits) = (SharedString::from(title.clone()), form.clone());
            dialog.w(ui_px(480., cx)).title(title).child(form.clone()).on_ok(move |_, _, cx| {
                submits.update(cx, |form, cx| form.submit(cx));
                false
            })
        });
    }

    /// Whether to throw away what stopped halfway.
    pub(super) fn ask_abort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session().cloned() else { return };
        let Some((kind, branch)) = session.read(cx).halfway(cx) else { return };
        let title = SharedString::from(format!("Abortar o {}?", kind.name()));
        let form = cx.new(|_| AbortForm::new(kind.name(), &branch));
        cx.subscribe_in(&form, window, move |_, form, event, window, cx| {
            if *event == AbortFormEvent::Close {
                return window.close_dialog(cx);
            }
            let form = form.clone();
            let then = close_or(window.window_handle(), move |problem, cx| {
                form.update(cx, |form, cx| form.failed(problem, cx));
            });
            session.update(cx, |it, cx| it.abort_operation(then, cx));
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            let submits = form.clone();
            dialog.w(ui_px(480., cx)).title(title.clone()).child(form.clone()).on_ok(
                move |_, _, cx| {
                    submits.update(cx, |form, cx| form.submit(cx));
                    false
                },
            )
        });
    }

    /// Some changes are in the way of a trip.
    pub(super) fn ask_carry(
        session: &Entity<RepositorySession>,
        trip: Trip,
        files: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = trip.question();
        let form = cx.new(|_| SwitchForm::new(trip.place(), files));
        let session = session.clone();
        cx.subscribe_in(&form, window, move |_, _, event, window, cx| {
            if let SwitchFormEvent::Go(carry) = *event {
                session.update(cx, |it, cx| it.travel(trip.clone(), carry, cx));
            }
            window.close_dialog(cx);
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (title, submits) = (SharedString::from(title.clone()), form.clone());
            dialog.w(ui_px(480., cx)).title(title).child(form.clone()).on_ok(move |_, _, cx| {
                submits.update(cx, |form, cx| form.submit(cx));
                false
            })
        });
    }
}

/// Gets the problem, if there is one.
pub(super) type Then = dyn FnOnce(Option<String>, &mut App);

/// Closes the question once it is done. With a problem, the question stays and shows it.
pub(super) fn close_or(
    window: AnyWindowHandle,
    failed: impl FnOnce(String, &mut App) + 'static,
) -> impl FnOnce(Option<String>, &mut App) + 'static {
    move |problem, cx| match problem {
        Some(problem) => failed(problem, cx),
        // Not now: the window may be busy with what led here.
        None => cx.defer(move |cx| {
            window.update(cx, |_, window, cx| window.close_dialog(cx)).ok();
        }),
    }
}

/// The server and the name there of the branch that this one follows.
pub(super) fn on_server(references: &References, name: &str) -> Option<(String, String)> {
    let branch = references.local.iter().find(|branch| branch.name == name)?;
    let upstream = branch.upstream.as_ref()?;
    let there = references.remote.iter().find(|it| it.full_name() == *upstream)?;
    Some((there.remote.clone(), there.name.clone()))
}
