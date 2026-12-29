//! What talks to a server: one thing at a time, on a thread of its own, with its progress on screen.

use std::{path::PathBuf, thread};

use gitatlas_core::vcs::{
    engine::{Engine, Entry, NewSubmodule, Pulled, Sent},
    git::{Cancel, Changed, GitError, Network, OnlyThere, Progress, PullMode, Repository},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent, report};
use crate::{
    text::count,
    views::repository::{RepositoryEvent, Work, WorkKind, server_of},
};

/// Closing the repository stops what is running.
pub(super) struct Running(Cancel);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Only one thing at a time talks to the servers.
pub(super) const BUSY: &str = "Espere terminar o que está em andamento com o servidor, ou cancele.";

/// Gets the problem, if there is one.
pub(super) type Then = dyn FnOnce(Option<String>, &mut App);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Online {
    Fetch,
    Pull(String),
    PullAll,
    Push(String),
    /// After a push that was refused.
    PullAndPush(String),
    /// Over this commit of the server.
    ForcePush(String, String),
    AddSubmodule(NewSubmodule),
    /// Without any, all of them.
    UpdateSubmodules(Vec<PathBuf>),
    DownloadLarge,
    UploadLarge,
}

#[derive(Debug)]
enum Outcome {
    Fetched,
    Pulled(Pulled),
    Sent(Sent),
    PulledAndSent(Pulled, Sent),
    /// Something else, in words, and what takes it back.
    Told(String, Option<Entry>),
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
            Self::Fetch => WorkKind::Fetch,
            Self::Pull(_) | Self::PullAll => WorkKind::Pull,
            Self::Push(_) | Self::PullAndPush(_) | Self::ForcePush(..) => WorkKind::Push,
            Self::AddSubmodule(_) | Self::UpdateSubmodules(_) => WorkKind::Submodules,
            Self::DownloadLarge | Self::UploadLarge => WorkKind::Large,
        }
    }

    fn branch(&self) -> Option<&str> {
        match self {
            Self::Fetch
            | Self::PullAll
            | Self::AddSubmodule(_)
            | Self::UpdateSubmodules(_)
            | Self::DownloadLarge
            | Self::UploadLarge => None,
            Self::Pull(branch)
            | Self::Push(branch)
            | Self::PullAndPush(branch)
            | Self::ForcePush(branch, _) => Some(branch),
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
                let pulled = engine.pull(network, branch, mode(branch))?;
                match pulled.conflicts {
                    0 => Outcome::PulledAndSent(pulled, engine.push(network, branch, None)?),
                    _ => Outcome::Pulled(pulled),
                }
            }
            Self::ForcePush(branch, over) => {
                Outcome::Sent(engine.push(network, branch, Some(over))?)
            }
            Self::AddSubmodule(new) => {
                let entry = engine.add_submodule(network, new)?;
                let text = format!("{} está pronto para o próximo commit.", new.path.display());
                Outcome::Told(text, Some(entry))
            }
            Self::DownloadLarge => {
                engine.download_large(network)?;
                Outcome::Told("Os arquivos grandes estão neste computador.".to_owned(), None)
            }
            Self::UploadLarge => {
                let remote = engine.upload_large(network)?;
                let branch = repository.status()?.branch.unwrap_or_else(|| "HEAD".to_owned());
                Outcome::Told(
                    format!("O {remote} tem todos os arquivos grandes de {branch}."),
                    None,
                )
            }
            Self::UpdateSubmodules(paths) => {
                engine.update_submodules(network, paths)?;
                let text = match paths.as_slice() {
                    [path] => format!("{} está no commit do projeto.", path.display()),
                    _ => "Os submódulos estão nos commits do projeto.".to_owned(),
                };
                Outcome::Told(text, None)
            }
        })
    }
}

/// Brings what the server has that made it refuse.
fn look_at_server(engine: &Engine, network: &Network, branch: &str) -> Result<Outcome, GitError> {
    let following = engine.repository().following(branch)?.ok_or(GitError::PushRejected)?;
    engine.fetch_from(network, &following.remote)?;
    match engine.repository().only_on_server(branch)?.count {
        0 => Err(GitError::PushRejected),
        commits => Ok(Outcome::Rejected { remote: following.remote, commits }),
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
            RepositoryEvent::Cancel => self.stop_running(),
            RepositoryEvent::StopHook => self.stop_hook(),
            RepositoryEvent::Reflog => self.open_reflog(cx),
            // For who has the window.
            _ => {}
        }
    }

    fn stop_running(&self) {
        if let Some(running) = &self.running {
            running.0.cancel();
        }
    }

    /// The user gave up on what a form asked for. Something else may be running by now.
    pub fn stop_waiting(&self, kind: WorkKind, cx: &App) {
        let is_it = self.view.read(cx).work().is_some_and(|work| work.kind == kind);
        if is_it && self.waiting.is_some() {
            self.stop_running();
        }
    }

    /// It may not be the branch that is checked out.
    pub fn pull(&mut self, branch: String, cx: &mut Context<Self>) {
        self.go_online(Online::Pull(branch), cx);
    }

    pub fn push(&mut self, branch: String, cx: &mut Context<Self>) {
        self.go_online(Online::Push(branch), cx);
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

    /// For a form that waits: `then` gets the problem, if there is one. Stopping it is not one.
    pub(super) fn go_online_and(
        &mut self,
        what: Online,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.running.is_some() {
            return then(Some(BUSY.into()), cx);
        }
        self.waiting = Some(Box::new(then));
        self.go_online(what, cx);
    }

    pub(super) fn go_online(&mut self, what: Online, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        let cancel = Cancel::default();
        let (sender, receiver) = async_channel::unbounded();
        let (engine, pull) = (self.engine.clone(), self.view.read(cx).pull());
        let started = thread::Builder::new().name("network".into()).spawn({
            let (what, cancel) = (what.clone(), cancel.clone());
            move || {
                let tell = sender.clone();
                let network = Network::new(cancel, move |progress| {
                    tell.try_send(Message::Progress(progress)).ok();
                });
                let outcome = what.run(&engine, &network, pull);
                sender.try_send(Message::Ended(Box::new(outcome))).ok();
            }
        });
        if let Err(error) = started {
            let error: GitError = error.into();
            return match self.waiting.take() {
                Some(then) => then(Some(error.to_string()), cx),
                None => report(&error, cx),
            };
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
            Online::AddSubmodule(new) => format!("Adicionando {}", new.path.display()),
            Online::DownloadLarge => "Baixando arquivos grandes".to_owned(),
            Online::UploadLarge => "Enviando arquivos grandes".to_owned(),
            Online::UpdateSubmodules(paths) => match paths.as_slice() {
                [path] => format!("Atualizando {}", path.display()),
                _ => "Atualizando os submódulos".to_owned(),
            },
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
        // The form that asked for it shows the problem.
        let outcome = match (self.waiting.take(), outcome) {
            (None, outcome) => outcome,
            (Some(then), Some(Err(error))) => {
                let is_stopped = matches!(error, GitError::Cancelled);
                then((!is_stopped).then(|| error.to_string()), cx);
                None
            }
            (Some(then), outcome) => {
                then(None, cx);
                outcome
            }
        };
        match (outcome, branch) {
            // The user asked for it to stop, and a thread that broke has nothing to tell.
            (Some(Ok(Outcome::Fetched)) | Some(Err(GitError::Cancelled)) | None, _) => {}
            (Some(Err(error)), _) => report(&error, cx),
            (Some(Ok(Outcome::Told(text, entry))), _) => {
                cx.emit(SessionEvent::done(text, entry.as_ref()));
            }
            (Some(Ok(Outcome::Pulled(pulled))), _) => {
                let text = told(&pulled, branch, current.as_deref()).into();
                let entry = pulled.entry.filter(|entry| entry.can_undo);
                cx.emit(match entry {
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
