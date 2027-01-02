//! The question that opens when a commit did not come out.

use gitatlas_core::vcs::{engine::NewCommit, git::SigningProblem};
use gpui_kit::{
    AppContext as _, Context, Entity, ParentElement as _, SharedString, Window,
    component::WindowExt as _,
};

use super::{
    Workspace,
    session::{AskedCommit, RepositorySession},
};
use crate::{
    theme::ui_px,
    views::refused_form::{RefusedForm, RefusedFormEvent, Without},
};

impl Workspace {
    pub(super) fn tell_not_signed(
        session: &Entity<RepositorySession>,
        asked: AskedCommit,
        problem: &SigningProblem,
        output: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = match asked.send {
            true => "Confirmar sem assinar e enviar",
            false => "Confirmar sem assinar",
        };
        let without = Without { name, is_risky: false };
        let form = RefusedForm::new(
            "O Git está configurado para assinar, mas não conseguiu.",
            Some(problem.to_string().into()),
            output,
            without,
        );
        let commit = NewCommit { unsigned: true, ..asked.commit.clone() };
        let unsigned = AskedCommit { commit, send: asked.send };
        let title = "O commit não foi feito".into();
        Self::ask_again(session, title, form, asked, unsigned, window, cx);
    }

    pub(super) fn tell_refused(
        session: &Entity<RepositorySession>,
        asked: AskedCommit,
        hook: &str,
        code: i32,
        output: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let about =
            format!("Ele terminou com o código {code}. A mensagem do commit continua escrita.");
        let output = match output.trim_end() {
            "" => "O hook não disse nada.".to_owned(),
            output => output.to_owned(),
        };
        let name = match asked.send {
            true => "Confirmar sem hooks e enviar",
            false => "Confirmar sem hooks",
        };
        let without = Without { name, is_risky: true };
        let form = RefusedForm::new(about, None, output, without);
        let commit = NewCommit { no_hooks: true, ..asked.commit.clone() };
        let no_hooks = AskedCommit { commit, send: asked.send };
        let title = format!("O hook {hook} impediu o commit").into();
        Self::ask_again(session, title, form, asked, no_hooks, window, cx);
    }

    /// Whether to make the same commit, or `other`, without what got in the way.
    fn ask_again(
        session: &Entity<RepositorySession>,
        title: SharedString,
        form: RefusedForm,
        same: AskedCommit,
        other: AskedCommit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (session, form) = (session.clone(), cx.new(|_| form));
        cx.subscribe_in(&form, window, move |_, _, event, window, cx| {
            window.close_dialog(cx);
            let asked = match event {
                RefusedFormEvent::Close => return,
                RefusedFormEvent::Again => &same,
                RefusedFormEvent::Without => &other,
            };
            session.update(cx, |it, cx| it.commit(asked.clone(), cx));
        })
        .detach();
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog.w(ui_px(620., cx)).title(title.clone()).child(form.clone())
        });
    }
}
