//! What is done with the servers of a repository.

use gitatlas_core::vcs::{
    engine::{Engine, Entry},
    git::{GitError, Remote},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, operations::done, report};

impl RepositorySession {
    /// The servers, and whether a fetch forgets the branches that left them.
    pub fn remotes(&self, cx: &App) -> Task<Result<(Vec<Remote>, bool), GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(
            async move { Ok((repository.remotes()?, repository.forgets_what_left())) },
        )
    }

    /// Adds one or, with the name it has now, changes one. `then` gets the problem, if there is one.
    pub fn save_remote(
        &mut self,
        current: Option<String>,
        remote: Remote,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let act = move |engine: &Engine| match current {
            Some(current) => engine.edit_remote(&current, &remote),
            None => engine.add_remote(&remote),
        };
        let then =
            move |this: &mut Self, result: Result<Entry, GitError>, cx: &mut Context<Self>| {
                this.trust_server_again(cx);
                then(result.err().map(|error| error.to_string()), cx);
            };
        self.perform(act, then, cx);
    }

    /// Without asking, as it can come back.
    pub fn remove_remote(&mut self, name: String, cx: &mut Context<Self>) {
        let text = format!("{name} saiu dos remotos. No servidor, nada mudou.");
        self.operate_and(move |engine| engine.remove_remote(&name), done(text), cx);
    }

    pub fn forget_what_left(&mut self, forget: bool, cx: &mut Context<Self>) {
        self.operate_and(move |engine| engine.forget_what_left(forget), |_, _, _| {}, cx);
    }

    /// `then` gets the reason, if it does not answer.
    pub fn test_remote(
        &mut self,
        name: String,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let network = self.network(format!("Para testar {name} de {}.", self.repository.name()));
        self.perform_online(
            move |engine| engine.repository().test_remote(&network, &name),
            move |_, result, cx| then(result.err().map(|error| error.to_string()), cx),
            cx,
        );
    }

    /// The address of one of them, for who will paste it somewhere.
    pub fn address_of(&self, name: String, cx: &mut Context<Self>) -> Task<Option<String>> {
        let remotes = self.remotes(cx);
        cx.spawn(async move |this, cx| match remotes.await {
            Ok((remotes, _)) => remotes.into_iter().find(|it| it.name == name).map(|it| it.fetch),
            Err(error) => {
                this.update(cx, |_, cx| report(&error, cx)).ok();
                None
            }
        })
    }
}
