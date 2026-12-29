//! What talks to a server: one thing at a time, on a thread of its own, with its progress on screen.

use std::thread;

use gitatlas_core::vcs::{
    engine::{Engine, Pulled, Sent},
    git::{
        Askpass, Cancel, Changed, GitError, Network, OnlyThere, Progress, PullMode, Repository,
        without_password,
    },
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent, report};
use crate::{
    text::count,
    views::repository::{RepositoryEvent, Work, WorkKind, server_of},
};

/// Closing the repository stops what is running.
pub(super) struct Running(Cancel);

impl Running {
    pub(super) fn new(cancel: Cancel) -> Self {
        Self(cancel)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Online {
    Fetch,
    FetchFrom(String),
    Pull(String),
    PullAll,
    Push(String),
    /// After a push that was refused.
    PullAndPush(String),
    /// Over this commit of the server.
    ForcePush(String, String),
}

#[derive(Debug)]
enum Outcome {
    Fetched,
    Pulled(Pulled),
    Sent(Sent),
    PulledAndSent(Pulled, Sent),
    /// The server has commits that are not here.
    Rejected {
        remote: String,
        commits: usize,
    },
}

enum Message {
    Progress(Progress),
    Ended(Box<Result<Outcome, GitError>>),
}

impl Online {
    fn kind(&self) -> WorkKind {
        match self {
            Self::Fetch | Self::FetchFrom(_) => WorkKind::Fetch,
            Self::Pull(_) | Self::PullAll => WorkKind::Pull,
            Self::Push(_) | Self::PullAndPush(_) | Self::ForcePush(..) => WorkKind::Push,
        }
    }

    fn branch(&self) -> Option<&str> {
        match self {
            Self::Fetch | Self::FetchFrom(_) | Self::PullAll => None,
            Self::Pull(branch)
            | Self::Push(branch)
            | Self::PullAndPush(branch)
            | Self::ForcePush(branch, _) => Some(branch),
        }
    }

    /// For who is asked something in the middle of it.
    fn purpose(&self, name: &str) -> String {
        match self {
            Self::Fetch => format!("Para buscar em {name}."),
            Self::FetchFrom(remote) => format!("Para buscar de {remote} em {name}."),
            Self::PullAll => format!("Para puxar as branches de {name}."),
            Self::Pull(branch) => format!("Para puxar {branch} em {name}."),
            Self::Push(branch) | Self::PullAndPush(branch) | Self::ForcePush(branch, _) => {
                format!("Para enviar {branch} de {name}.")
            }
        }
    }

    /// `pull` is what the user chose. Without a choice, it is what Git has for the branch.
    fn run(
        &self,
        engine: &Engine,
        network: &Network,
        pull: Option<PullMode>,
    ) -> Result<Outcome, GitError> {
        let repository = engine.repository();
        let mode = |branch: &str| pull.unwrap_or_else(|| repository.pull_mode(branch));
        Ok(match self {
            Self::Fetch => {
                engine.fetch(network)?;
                Outcome::Fetched
            }
            Self::FetchFrom(remote) => {
                engine.fetch_from(network, remote)?;
                Outcome::Fetched
            }
            Self::Pull(branch) => Outcome::Pulled(engine.pull(network, branch, mode(branch))?),
            Self::PullAll => {
                let current = repository.status()?.branch.unwrap_or_default();
                Outcome::Pulled(engine.pull_all(network, mode(&current))?)
            }
            Self::Push(branch) => match engine.push(network, branch, None) {
                Err(GitError::PushRejected) => look_at_server(engine, network, branch)?,
                sent => Outcome::Sent(sent?),
            },
            Self::PullAndPush(branch) => {
                let pulled = engine.pull_before_push(network, branch, mode(branch))?;
                let stopped = pulled.entry.as_ref().is_some_and(|entry| entry.notice.is_some());
                match pulled.conflicts > 0 || stopped {
                    true => Outcome::Pulled(pulled),
                    false => Outcome::PulledAndSent(pulled, engine.push(network, branch, None)?),
                }
            }
            Self::ForcePush(branch, over) => {
                Outcome::Sent(engine.push(network, branch, Some(over))?)
            }
        })
    }
}

/// Brings what the server has that made it refuse.
fn look_at_server(engine: &Engine, network: &Network, branch: &str) -> Result<Outcome, GitError> {
    let remote = engine.repository().destination(branch)?.remote;
    engine.fetch_from(network, &remote)?;
    match engine.repository().only_on_server(branch)?.count {
        0 => Err(GitError::PushRejected),
        commits => Ok(Outcome::Rejected { remote: without_password(&remote), commits }),
    }
}

impl RepositorySession {
    pub(super) fn on_view_event(&mut self, event: &RepositoryEvent, cx: &mut Context<Self>) {
        let current = self.view.read(cx).status().branch.clone();
        match event {
            RepositoryEvent::Fetch => self.go_online(Online::Fetch, cx),
            RepositoryEvent::PullAll => self.go_online(Online::PullAll, cx),
            RepositoryEvent::Pull => current.into_iter().for_each(|it| self.pull(it, cx)),
            RepositoryEvent::Push => current.into_iter().for_each(|it| self.push(it, cx)),
            RepositoryEvent::Cancel => {
                if let Some(running) = &self.running {
                    running.0.cancel();
                }
            }
            // For who has the window.
            _ => {}
        }
    }

    /// It may not be the branch that is checked out.
    pub fn pull(&mut self, branch: String, cx: &mut Context<Self>) {
        self.go_online(Online::Pull(branch), cx);
    }

    pub fn fetch_from(&mut self, remote: String, cx: &mut Context<Self>) {
        self.go_online(Online::FetchFrom(remote), cx);
    }

    pub fn push(&mut self, branch: String, cx: &mut Context<Self>) {
        self.go_online(Online::Push(branch), cx);
    }

    /// Waits for what is running, such as a fetch.
    pub(super) fn push_when_free(&mut self, branch: String, cx: &mut Context<Self>) {
        match self.running {
            Some(_) => self.to_push = Some(branch),
            None => self.push(branch, cx),
        }
    }

    pub fn pull_and_push(&mut self, branch: String, cx: &mut Context<Self>) {
        self.go_online(Online::PullAndPush(branch), cx);
    }

    /// Only if the server still has `over` in this branch.
    pub fn force_push(&mut self, branch: String, over: String, cx: &mut Context<Self>) {
        self.go_online(Online::ForcePush(branch, over), cx);
    }

    /// What a forced push would take out of the server.
    pub fn only_on_server(&self, branch: String, cx: &App) -> Task<Result<OnlyThere, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.only_on_server(&branch) })
    }

    fn askpass(&self, purpose: String, cancel: &Cancel) -> Option<Askpass> {
        self.asker.askpass(purpose, self.repository.root().to_path_buf(), cancel.clone())
    }

    /// For what has a place of its own to tell how it went.
    pub(super) fn network(&self, purpose: String) -> Network {
        let mut network = Network::silent();
        network.askpass = self.askpass(purpose, &network.cancel);
        network
    }

    fn go_online(&mut self, what: Online, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        let wait = self.stop_auto_fetch();
        let cancel = Cancel::default();
        let (sender, receiver) = async_channel::unbounded();
        let (engine, pull) = (self.engine.clone(), self.view.read(cx).pull());
        let askpass = self.askpass(what.purpose(&self.repository.name()), &cancel);
        let started = thread::Builder::new().name("network".into()).spawn({
            let (what, cancel) = (what.clone(), cancel.clone());
            move || {
                let tell = sender.clone();
                let mut network = Network::new(cancel, move |progress| {
                    tell.try_send(Message::Progress(progress)).ok();
                });
                network.askpass = askpass;
                wait();
                let outcome = what.run(&engine, &network, pull);
                sender.try_send(Message::Ended(Box::new(outcome))).ok();
            }
        });
        if let Err(error) = started {
            return report(&error.into(), cx);
        }
        self.running = Some(Running(cancel));
        let work = Work::new(what.kind(), self.describe(&what, cx));
        self.view.update(cx, |view, cx| view.set_work(Some(work), cx));
        self.listening = cx.spawn(async move |this, cx| {
            let mut outcome = None;
            while let Ok(mut message) = receiver.recv().await {
                // Only the last one is worth drawing.
                while let (Message::Progress(_), Ok(next)) = (&message, receiver.try_recv()) {
                    message = next;
                }
                match message {
                    Message::Progress(progress) => {
                        let told = this.update(cx, |this, cx| {
                            this.view.update(cx, |view, cx| view.advance(&progress, cx));
                        });
                        if told.is_err() {
                            return;
                        }
                    }
                    Message::Ended(ended) => outcome = Some(*ended),
                }
            }
            this.update(cx, |this, cx| this.came_back(&what, outcome, cx)).ok();
        });
    }

    fn describe(&self, what: &Online, cx: &App) -> String {
        let references = self.view.read(cx).references().read(cx).references();
        let server = |branch| server_of(references, branch);
        match what {
            Online::Fetch => "Buscando".to_owned(),
            Online::FetchFrom(remote) => format!("Buscando em {remote}"),
            Online::PullAll => "Puxando todas as branches".to_owned(),
            Online::Pull(branch) => format!("Puxando {branch}"),
            Online::Push(branch) | Online::PullAndPush(branch) | Online::ForcePush(branch, _) => {
                match server(branch) {
                    Some(server) => format!("Enviando para {server}"),
                    None => format!("Enviando {branch}"),
                }
            }
        }
    }

    fn came_back(
        &mut self,
        what: &Online,
        outcome: Option<Result<Outcome, GitError>>,
        cx: &mut Context<Self>,
    ) {
        self.running = None;
        self.view.update(cx, |view, cx| view.set_work(None, cx));
        let view = self.view.read(cx);
        let current = view.status().branch.clone();
        let branch = what.branch();
        if matches!(outcome, Some(Ok(_))) {
            self.trust_server_again(cx);
        }
        match (outcome, branch) {
            // The user asked for it to stop, and a thread that broke has nothing to tell.
            (Some(Ok(Outcome::Fetched)) | Some(Err(GitError::Cancelled)) | None, _) => {}
            (Some(Err(GitError::NoRemote)), _) => cx.emit(SessionEvent::NoRemote),
            (Some(Err(error)), _) => report(&error, cx),
            (Some(Ok(Outcome::Pulled(pulled))), _) => {
                let text = told(&pulled, branch, current.as_deref()).into();
                let notice = pulled.entry.as_ref().and_then(|entry| entry.notice.clone());
                let entry = pulled.entry.filter(|entry| entry.can_undo);
                cx.emit(match entry {
                    // It stopped halfway, and not for a conflict.
                    None if notice.is_some() => {
                        SessionEvent::Problem(notice.unwrap_or_default().into())
                    }
                    _ if pulled.conflicts > 0 => SessionEvent::Attention(text),
                    Some(entry) => SessionEvent::Done { text, entry: entry.id },
                    None => SessionEvent::Told(text),
                });
            }
            (Some(Ok(Outcome::Sent(sent))), Some(branch)) => {
                let is_forced = matches!(what, Online::ForcePush(..));
                let text = match sent {
                    Sent { remote, is_new: true, .. } => {
                        format!("{branch} agora está em {remote}.")
                    }
                    Sent { remote, had_all: true, .. } if !is_forced => {
                        format!("{remote} já tem tudo de {branch}.")
                    }
                    Sent { remote, .. } => format!("{branch} foi enviada para {remote}."),
                };
                cx.emit(SessionEvent::Told(text.into()));
            }
            (Some(Ok(Outcome::PulledAndSent(pulled, sent))), Some(branch)) => {
                let came: usize = pulled.received.iter().map(|(_, commits)| commits).sum();
                let came = count(came, "commit", "commits");
                let text = format!("{branch} recebeu {came} e foi enviada para {}.", sent.remote);
                cx.emit(SessionEvent::Told(text.into()));
            }
            (Some(Ok(Outcome::Rejected { remote, commits })), Some(branch)) => {
                let branch = branch.to_owned();
                cx.emit(SessionEvent::Rejected { branch, remote, commits });
            }
            (Some(Ok(_)), None) => {}
        }
        self.refresh(Changed::everything(), cx).detach();
        if let Some(branch) = self.to_push.take() {
            self.push(branch, cx);
        }
    }
}

/// What a pull did. `branch` is the one that was asked for, or `None` for all of them.
fn told(pulled: &Pulled, branch: Option<&str>, current: Option<&str>) -> String {
    let mut text = match (pulled.received.as_slice(), branch) {
        ([], Some(branch)) => format!("{branch} já tem tudo o que está no servidor."),
        ([], None) if pulled.left.is_empty() => {
            "Todas as branches já têm tudo o que está no servidor.".to_owned()
        }
        ([], None) => "Nenhuma branch recebeu commits.".to_owned(),
        ([(branch, commits)], _) => {
            format!("{branch} recebeu {}.", count(*commits, "commit", "commits"))
        }
        (all, _) => format!("{} branches receberam commits.", all.len()),
    };
    if let (Some(branch), Some(current)) = (branch, current)
        && branch != current
        && !pulled.received.is_empty()
    {
        text += &format!(" Você continua em {current}.");
    }
    match pulled.left.as_slice() {
        [] => {}
        [one] => {
            text += &format!(
                " {one} ficou como estava: tem commits dos dois lados ou está aberta em outra pasta."
            );
        }
        all => {
            text += &format!(
                " {} ficaram como estavam: têm commits dos dois lados ou estão abertas em outra \
                 pasta.",
                all.join(", ")
            );
        }
    }
    match pulled.conflicts {
        0 => {}
        1 => text += " 1 arquivo tem conflito e espera você.",
        files => text += &format!(" {files} arquivos têm conflito e esperam você."),
    }
    text
}

/// When something was last fetched, and how Git is told to pull.
pub(super) fn read_server(
    repository: &Repository,
    branch: Option<&str>,
) -> (Option<jiff::Timestamp>, PullMode) {
    (repository.last_fetch(), repository.pull_mode(branch.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::{Pulled, told};

    #[test]
    fn tells_what_a_pull_did() {
        let pulled = |received: &[(&str, usize)], left: &[&str], conflicts| Pulled {
            received: received.iter().map(|(name, count)| ((*name).to_owned(), *count)).collect(),
            left: left.iter().map(|it| (*it).to_owned()).collect(),
            conflicts,
            entry: None,
        };
        let main = Some("main");
        for (pulled, branch, expected) in [
            (pulled(&[], &[], 0), main, "main já tem tudo o que está no servidor."),
            (pulled(&[], &[], 0), None, "Todas as branches já têm tudo o que está no servidor."),
            (pulled(&[("main", 2)], &[], 0), main, "main recebeu 2 commits."),
            (pulled(&[("x", 1)], &[], 0), Some("x"), "x recebeu 1 commit. Você continua em main."),
            (pulled(&[("x", 1), ("y", 1)], &[], 0), None, "2 branches receberam commits."),
            (
                pulled(&[], &["x"], 0),
                None,
                "Nenhuma branch recebeu commits. x ficou como estava: tem commits dos dois lados \
                 ou está aberta em outra pasta.",
            ),
            (
                pulled(&[("main", 1)], &[], 2),
                main,
                "main recebeu 1 commit. 2 arquivos têm conflito e esperam você.",
            ),
        ] {
            assert_eq!(told(&pulled, branch, main), expected);
        }
    }
}
