//! Making commits again where they are: with another message, joined or divided.

use gitatlas_core::vcs::{
    engine::Remade,
    git::{GitError, Message, RemakePlan, SplitDraft},
};
use gpui_kit::{App, AppContext as _, Context, Entity, Task, Window};

use super::{RepositorySession, merge::told, report};
use crate::views::repository::split::{SplitEvent, SplitView};

impl RepositorySession {
    pub fn remake_plan(
        &self,
        commits: Vec<String>,
        cx: &App,
    ) -> Task<Result<RemakePlan, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.remake_plan(&commits) })
    }

    pub fn split_draft(&self, commit: String, cx: &App) -> Task<Result<SplitDraft, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.split_draft(&commit) })
    }

    /// Gives this message to the commit of the plan or, when there are several, to the one that
    /// takes their place. `then` gets the problem, if there is one.
    pub fn remake(
        &mut self,
        plan: &RemakePlan,
        message: Message,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let commits: Vec<_> = plan.commits.iter().map(|it| it.hash.clone()).collect();
        let (tip, message) = (plan.tip.clone(), message.text());
        let text = match commits.len() {
            1 => "Mensagem salva.".to_owned(),
            number => format!("{number} commits juntados em um."),
        };
        self.perform(
            move |engine| match &commits[..] {
                [commit] => engine.reword(&tip, commit, &message),
                _ => engine.join(&tip, &commits, &message),
            },
            move |this, done, cx| match done {
                Ok(Remade { entry, commits }) => {
                    this.history.update(cx, |it, cx| it.follow(&commits, cx));
                    told(entry, text, cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    pub fn show_split(&mut self, draft: SplitDraft, window: &mut Window, cx: &mut Context<Self>) {
        let split = cx.new(|cx| SplitView::new(draft, window, cx));
        cx.subscribe(&split, Self::on_split_event).detach();
        split.update(cx, |split, cx| split.select(0, cx));
        self.view.update(cx, |it, cx| it.show_over(Some(split.into()), cx));
    }

    fn on_split_event(
        &mut self,
        split: Entity<SplitView>,
        event: &SplitEvent,
        cx: &mut Context<Self>,
    ) {
        let plan = split.read(cx).plan();
        let (tip, commit) = (plan.tip.clone(), plan.commits[0].hash.clone());
        match event.clone() {
            SplitEvent::Leave => self.view.update(cx, |it, cx| it.show_over(None, cx)),
            SplitEvent::Load(change) => {
                let (repository, file) = (self.repository.clone(), change.clone());
                let pieces = cx.background_spawn(async move { repository.pieces(&commit, &file) });
                cx.spawn(async move |this, cx| {
                    let pieces = pieces.await;
                    this.update(cx, |_, cx| {
                        let pieces = pieces.unwrap_or_else(|error| {
                            report(&error, cx);
                            Default::default()
                        });
                        split.update(cx, |it, cx| it.loaded(&change, pieces, cx));
                    })
                    .ok();
                })
                .detach();
            }
            SplitEvent::Split { first, messages } => self.perform(
                move |engine| engine.split(&tip, &commit, &first, messages.each_ref()),
                move |this, done, cx| match done {
                    Ok(Remade { entry, commits }) => {
                        this.view.update(cx, |it, cx| it.show_over(None, cx));
                        this.history.update(cx, |it, cx| it.follow(&commits, cx));
                        told(entry, "Commit dividido em 2.".to_owned(), cx);
                    }
                    Err(error) => {
                        split.update(cx, SplitView::failed);
                        report(&error, cx);
                    }
                },
                cx,
            ),
        }
    }
}
