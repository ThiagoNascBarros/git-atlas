//! Making the commits of a branch again: all of them the same way, or arranged one by one.

use gitatlas_core::vcs::git::{GitError, RebaseDraft, RebasePlan};
use gpui_kit::{App, AppContext as _, Context, Entity, Task};

use super::{RepositorySession, report};
use crate::views::repository::{
    arrange::{ArrangeEvent, ArrangeView},
    menu::Origin,
};

/// Which commits to arrange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrangeAt {
    /// The ones that this place does not have, to go on top of it.
    Onto(Origin),
    /// This one and the ones after it, that stay where they are.
    From(String),
}

fn commits(number: usize) -> String {
    match number {
        1 => "1 commit refeito".to_owned(),
        _ => format!("{number} commits refeitos"),
    }
}

impl RepositorySession {
    /// What `onto` would do to what is checked out.
    pub fn rebase_plan(&self, onto: String, cx: &App) -> Task<Result<RebasePlan, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.rebase_plan(&onto) })
    }

    pub fn rebase_draft(&self, at: ArrangeAt, cx: &App) -> Task<Result<RebaseDraft, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move {
            match at {
                ArrangeAt::Onto(onto) => repository.rebase_draft(&onto.revision),
                ArrangeAt::From(commit) => repository.rebase_draft_from(&commit),
            }
        })
    }

    /// `then` gets the problem, if there is one.
    pub fn rebase(
        &mut self,
        onto: Origin,
        number: usize,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = match number {
            0 => format!("A branch avançou até {}.", onto.name),
            _ => format!("{} sobre {}.", commits(number), onto.name),
        };
        self.perform(
            move |engine| engine.rebase(&onto.revision, &onto.name),
            move |this, done, cx| match done {
                Ok(entry) => {
                    this.stepped(text, entry, cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    /// `onto` is the name of where the commits go.
    pub fn show_arrange(&mut self, draft: RebaseDraft, onto: String, cx: &mut Context<Self>) {
        let arrange = cx.new(|cx| ArrangeView::new(draft, onto, cx));
        cx.subscribe(&arrange, Self::on_arrange_event).detach();
        self.view.update(cx, |it, cx| it.show_arrange(Some(arrange), cx));
    }

    fn on_arrange_event(
        &mut self,
        arrange: Entity<ArrangeView>,
        event: &ArrangeEvent,
        cx: &mut Context<Self>,
    ) {
        let ArrangeEvent::Rebase { steps, number } = event.clone() else {
            return self.view.update(cx, |it, cx| it.show_arrange(None, cx));
        };
        let view = arrange.read(cx);
        let (base, onto) = (view.base().hash.clone(), view.onto().to_owned());
        let tip = view.plan().tip.clone();
        let text = format!("{} sobre {onto}.", commits(number));
        self.perform(
            move |engine| engine.rebase_steps(&base, &onto, &tip, &steps),
            move |this, done, cx| match done {
                Ok(entry) => {
                    this.view.update(cx, |it, cx| it.show_arrange(None, cx));
                    this.stepped(text, entry, cx);
                }
                Err(error) => {
                    arrange.update(cx, ArrangeView::failed);
                    report(&error, cx);
                }
            },
            cx,
        );
    }
}
