//! The question that opens when a commit did not come out.

use gitatlas_core::vcs::{engine::NewCommit, git::SigningProblem};
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, Window, component::WindowExt as _,
};

use super::{Workspace, session::RepositorySession};
use crate::{
    theme::ui_px,
    views::refused_form::{RefusedForm, RefusedFormEvent},
};

impl Workspace {
    pub(super) fn tell_not_signed(
        session: &Entity<RepositorySession>,
        commit: NewCommit,
        problem: &SigningProblem,
        output: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = cx.new(|_| RefusedForm {
            about: "O Git está configurado para assinar, mas não conseguiu.".into(),
            advice: problem.to_string().into(),
            output: output.into(),
            without: "Confirmar sem assinar",
        });
        let session = session.clone();
        cx.subscribe_in(&form, window, move |_, _, event, window, cx| {
            window.close_dialog(cx);
            let unsigned = match event {
                RefusedFormEvent::Close => return,
                RefusedFormEvent::Again => commit.unsigned,
                RefusedFormEvent::Without => true,
            };
            let commit = NewCommit { unsigned, ..commit.clone() };
            session.update(cx, |it, cx| it.commit(commit, cx));
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog.w(ui_px(560., cx)).title("O commit não foi feito").child(form.clone())
        });
    }
}
