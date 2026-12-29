//! Making tags, sending them and deleting them.

use gitatlas_core::vcs::{
    engine::Engine,
    git::{GitError, Network},
};
use gpui_kit::{App, Context};

use super::{RepositorySession, SessionEvent, report};

/// A tag to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTag {
    pub name: String,
    pub target: String,
    pub message: String,
    /// The server that gets it too.
    pub remote: Option<String>,
}

impl RepositorySession {
    fn network_for_tag(&self, verb: &str, name: &str) -> Network {
        self.network(format!("Para {verb} a tag {name} de {}.", self.repository.name()))
    }

    /// `then` gets the problem when it was not made. When it was made and not sent, that is another
    /// message.
    pub fn create_tag(
        &mut self,
        tag: NewTag,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let NewTag { name, target, message, remote } = tag;
        let (label, server) = (name.clone(), remote.clone());
        let network = self.network_for_tag("enviar", &name);
        let act = move |engine: &Engine| {
            let entry = engine.create_tag(&name, &target, &message)?;
            let sent = remote.map(|remote| engine.push_tag(&network, &remote, &name));
            Ok((entry, sent.transpose().err()))
        };
        self.perform_online(
            act,
            move |_, result, cx| {
                let problem = match (result, server) {
                    (Ok((entry, None)), None) => {
                        let text = format!("A tag {label} foi criada.").into();
                        cx.emit(SessionEvent::Done { text, entry: entry.id });
                        None
                    }
                    // To take it back only here would not be to undo it.
                    (Ok((_, None)), Some(remote)) => {
                        let text = format!("A tag {label} foi criada e enviada para {remote}.");
                        cx.emit(SessionEvent::Told(text.into()));
                        None
                    }
                    (Ok((_, Some(error))), _) => {
                        let text =
                            format!("A tag {label} foi criada, mas não foi enviada: {error}");
                        cx.emit(SessionEvent::Problem(text.into()));
                        None
                    }
                    (Err(error), _) => Some(error.to_string()),
                };
                then(problem, cx);
            },
            cx,
        );
    }

    pub fn send_tag(&mut self, remote: String, name: String, cx: &mut Context<Self>) {
        let text = format!("A tag {name} foi enviada para {remote}.");
        let network = self.network_for_tag("enviar", &name);
        let act = move |engine: &Engine| engine.push_tag(&network, &remote, &name);
        self.perform_online(
            act,
            move |_, result, cx| match result {
                Ok(()) => cx.emit(SessionEvent::Told(text.into())),
                // The user gave up when asked for the password.
                Err(GitError::Cancelled) => {}
                Err(error) => report(&error, cx),
            },
            cx,
        );
    }

    /// Deletes it here and, with `remote`, also there. That comes first: if it does not work, all
    /// stays as it was.
    pub fn delete_tag(
        &mut self,
        name: String,
        remote: Option<String>,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let label = name.clone();
        let network = self.network_for_tag("excluir", &name);
        let act = move |engine: &Engine| {
            let there = match remote.map(|it| (engine.delete_remote_tag(&network, &it, &name), it))
            {
                None => None,
                Some((Ok(_), remote)) => Some(format!("daqui e do {remote}")),
                Some((Err(GitError::TagNotThere(..)), remote)) => {
                    Some(format!("daqui. No {remote} ela não estava"))
                }
                Some((Err(error), _)) => return Err(error),
            };
            Ok((engine.delete_tag(&name)?, there))
        };
        self.perform_online(
            act,
            move |_, result, cx| {
                let problem = match result {
                    Ok((entry, there)) => {
                        let there = there.map(|there| format!(" {there}")).unwrap_or_default();
                        let text = format!("A tag {label} foi excluída{there}.").into();
                        cx.emit(SessionEvent::Done { text, entry: entry.id });
                        None
                    }
                    Err(error) => Some(error.to_string()),
                };
                then(problem, cx);
            },
            cx,
        );
    }
}
