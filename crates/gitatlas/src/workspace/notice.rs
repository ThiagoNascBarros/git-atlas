//! What the window tells over everything else.

use gitatlas_core::vcs::git::GitError;
use gpui_kit::{
    App, EntityId, IntoElement as _, ParentElement as _, SharedString, Styled as _, WeakEntity,
    Window,
    component::{
        Sizable as _, WindowExt as _,
        button::Button,
        h_flex,
        notification::{Notification, NotificationType},
        v_flex,
    },
};

use super::{Workspace, session::RepositorySession};
use crate::{
    text::count,
    theme::ui,
    views::widgets::{toast, toast_text},
};

/// A message over the window.
pub enum Notice {
    Problem(SharedString),
    /// A commit that was not made. There is one for each repository, and it leaves with the next
    /// commit that works.
    CommitFailed {
        problem: SharedString,
        session: EntityId,
    },
    /// Something that was done, and has no way back.
    Told(SharedString),
    /// Something that was done and now waits for the user.
    Attention(SharedString),
    /// The same, for an operation that stopped. There is one for each repository, and it leaves when
    /// the operation ends.
    Halfway {
        text: SharedString,
        session: EntityId,
    },
    /// Something that was done, with a button to take it back.
    Done {
        text: SharedString,
        entry: u64,
        session: WeakEntity<RepositorySession>,
    },
    /// The server did not take a branch, as it has commits that are not here.
    Rejected {
        branch: String,
        remote: String,
        commits: usize,
        session: WeakEntity<RepositorySession>,
        workspace: WeakEntity<Workspace>,
    },
    /// There is no server to talk to.
    NoRemote {
        session: WeakEntity<RepositorySession>,
        workspace: WeakEntity<Workspace>,
    },
}

/// Tells the message of a failed commit from the others.
struct CommitProblem;

/// The same for an operation that stopped.
struct Stopped;

impl Notice {
    /// The commit of this repository has no problem any more.
    pub fn take_back_commit(session: EntityId, window: &mut Window, cx: &mut App) {
        window.remove_notification1::<CommitProblem>(("commit", session), cx);
    }

    /// Nothing is halfway in this repository any more.
    pub fn take_back_halfway(session: EntityId, window: &mut Window, cx: &mut App) {
        window.remove_notification1::<Stopped>(("halfway", session), cx);
    }

    pub fn toast(self) -> Notification {
        match self {
            Self::Problem(text) => toast(NotificationType::Error, text).autohide(false),
            Self::CommitFailed { problem, session } => toast(NotificationType::Error, problem)
                .id1::<CommitProblem>(("commit", session))
                .autohide(false),
            Self::Told(text) => toast(NotificationType::Success, text),
            Self::Attention(text) => toast(NotificationType::Warning, text).autohide(false),
            Self::Halfway { text, session } => toast(NotificationType::Warning, text)
                .id1::<Stopped>(("halfway", session))
                .autohide(false),
            Self::Done { text, entry, session } => toast(NotificationType::Success, text)
                .action(move |_, _, cx| {
                    let session = session.clone();
                    Button::new("undo-entry")
                        .small()
                        .label("Desfazer")
                        .accessibility_label("Desfazer isto")
                        .on_click(cx.listener(move |notification, _, window, cx| {
                            session.update(cx, |it, cx| it.undo_entry(entry, cx)).ok();
                            notification.dismiss(window, cx);
                        }))
                })
                .autohide(true),
            Self::Rejected { branch, remote, commits, session, workspace } => {
                rejected(branch, remote, commits, session, workspace)
            }
            Self::NoRemote { session, workspace } => {
                let text = GitError::NoRemote.to_string();
                toast(NotificationType::Warning, text).autohide(false).action(move |_, _, cx| {
                    let (session, workspace) = (session.clone(), workspace.clone());
                    Button::new("first-remote")
                        .small()
                        .label("Adicionar um remoto")
                        .accessibility_label("Adicionar um remoto")
                        .on_click(cx.listener(move |notification, _, window, cx| {
                            if let Some(session) = session.upgrade() {
                                let show = |this: &mut Workspace, cx: &mut gpui_kit::Context<_>| {
                                    this.show_remotes(session, true, window, cx);
                                };
                                workspace.update(cx, show).ok();
                            }
                            notification.dismiss(window, cx);
                        }))
                })
            }
        }
    }
}

/// Two ways out: joining what the server has, or going over it.
fn rejected(
    branch: String,
    remote: String,
    commits: usize,
    session: WeakEntity<RepositorySession>,
    workspace: WeakEntity<Workspace>,
) -> Notification {
    let commits = count(commits, "commit", "commits");
    let text = SharedString::from(format!("O {remote} tem {commits} que você ainda não tem."));
    let warning = Notification::new().with_type(NotificationType::Warning).autohide(false);
    warning.content(move |_, _, cx| {
        let pull = {
            let (session, branch) = (session.clone(), branch.clone());
            cx.listener(move |notification: &mut Notification, _: &_, window, cx| {
                let branch = branch.clone();
                session.update(cx, |it, cx| it.pull_and_push(branch, cx)).ok();
                notification.dismiss(window, cx);
            })
        };
        let force = {
            let (session, workspace) = (session.clone(), workspace.clone());
            let (branch, remote) = (branch.clone(), remote.clone());
            cx.listener(move |notification: &mut Notification, _: &_, window, cx| {
                if let Some(session) = session.upgrade() {
                    let branch = branch.clone();
                    let ask = |this: &mut Workspace, cx: &mut gpui_kit::Context<Workspace>| {
                        this.ask_force_push(session, branch, &remote, window, cx);
                    };
                    workspace.update(cx, ask).ok();
                }
                notification.dismiss(window, cx);
            })
        };
        let button = |id, label| Button::new(id).small().label(label);
        v_flex()
            .gap(ui(8.))
            .child(toast_text(text.clone()))
            .child(
                h_flex()
                    .gap(ui(8.))
                    .child(button("pull-and-push", "Puxar e enviar").on_click(pull))
                    .child(button("ask-force", "Forçar envio").on_click(force)),
            )
            .into_any_element()
    })
}
