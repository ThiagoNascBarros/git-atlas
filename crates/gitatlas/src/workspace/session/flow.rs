//! Finishing what Git Flow starts, and the names that it uses.

use gitatlas_core::vcs::{
    engine::Engine,
    git::{FinishPlan, Flow, GitError, Network},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{
    RepositorySession, SessionEvent,
    merge::{told, why_not},
    operations::done,
};

/// A branch to be finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finish {
    pub plan: FinishPlan,
    /// It is not needed after that.
    pub delete: bool,
    /// The server that gets it all.
    pub remote: Option<String>,
}

fn finished(plan: &FinishPlan) -> String {
    let names: Vec<_> = plan.receivers.iter().map(|it| it.name.as_str()).collect();
    let tag = plan.tag.as_ref().map(|tag| format!(", com a tag {tag}")).unwrap_or_default();
    format!("A branch {} foi concluída em {}{tag}.", plan.branch, names.join(" e "))
}

/// The branches that got something and the tag go together.
fn send(
    engine: &Engine,
    network: &Network,
    remote: &str,
    plan: &FinishPlan,
) -> Result<(), GitError> {
    let branches: Vec<_> = plan.receivers.iter().map(|it| it.name.clone()).collect();
    engine.push_flow(network, remote, &branches, plan.tag.as_deref())
}

impl RepositorySession {
    /// What finishing this branch would do.
    pub fn finish_plan(&self, branch: String, cx: &App) -> Task<Result<FinishPlan, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.finish_plan(&branch) })
    }

    /// `then` gets the problem when nothing was done. Stopping with conflicts is not one and, when
    /// it was finished and not sent, that is another message.
    pub fn finish_flow(
        &mut self,
        Finish { plan, delete, remote }: Finish,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (text, server) = (finished(&plan), remote.clone());
        let purpose = format!("Para enviar o que a branch {} trouxe.", plan.branch);
        let network = self.network(purpose);
        let act = move |engine: &Engine| {
            let entry = engine.finish_flow(&plan, delete)?;
            let remote = remote.filter(|_| entry.can_undo);
            let sent = remote.map(|remote| send(engine, &network, &remote, &plan));
            Ok((entry, sent))
        };
        self.perform_online(
            act,
            move |_, result, cx| {
                let problem = match result {
                    Ok((mut entry, None)) => {
                        // It stopped, and what is halfway does not go anywhere.
                        if let Some(notice) = entry.notice.as_mut().filter(|_| server.is_some()) {
                            notice.push_str(" Nada foi enviado.");
                        }
                        told(entry, text, cx);
                        None
                    }
                    // To take it back only here would not be to undo it.
                    Ok((_, Some(Ok(())))) => {
                        let server = server.unwrap_or_default();
                        let text = format!("{text} Tudo foi enviado para {server}.");
                        cx.emit(SessionEvent::Told(text.into()));
                        None
                    }
                    Ok((_, Some(Err(error)))) => {
                        let text = format!("{text} Mas nada foi enviado: {error}");
                        cx.emit(SessionEvent::Problem(text.into()));
                        None
                    }
                    Err(error) => Some(why_not(&error, "concluir")),
                };
                then(problem, cx);
            },
            cx,
        );
    }

    /// `then` gets the problem, if there is one.
    pub fn set_flow(
        &mut self,
        flow: Flow,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.perform(
            move |engine| engine.set_flow(&flow),
            move |this, result, cx| match result {
                Ok(entry) => {
                    done("Os nomes do Git Flow mudaram.".to_owned())(this, Some(entry), cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }
}
