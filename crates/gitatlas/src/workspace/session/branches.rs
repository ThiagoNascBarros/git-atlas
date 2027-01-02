//! Going from branch to branch, and making, renaming and deleting them.

use gitatlas_core::vcs::{
    engine::{Carry, Engine, Entry, Place},
    git::{Bisect, BisectStage, GitError},
};
use gpui_kit::{AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent, operations::done};
use crate::{text::count, views::repository::menu::BisectStep};

/// Something that goes to another commit, to try again in another way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trip {
    Switch(Place),
    /// Make this branch there, and go.
    Create {
        name: String,
        from: Option<String>,
    },
    /// To the next commit to test, or out of the search.
    Bisect(BisectStep),
}

impl Trip {
    fn start(&self, engine: &Engine, carry: Carry) -> Result<Entry, GitError> {
        match self {
            Self::Switch(place) => engine.switch(place, carry),
            Self::Create { name, from } => engine.create_branch(name, from.as_deref(), true, carry),
            Self::Bisect(BisectStep::Start) => engine.start_bisect(),
            Self::Bisect(BisectStep::Mark(mark, commit)) => engine.mark(commit, *mark, carry),
            Self::Bisect(BisectStep::End) => engine.end_bisect(carry),
        }
    }

    /// Before going, when there are changes in the way.
    pub fn question(&self) -> String {
        match self {
            Self::Switch(place) => format!("Mudar para {}?", place.name()),
            Self::Create { name, .. } => format!("Mudar para {name}?"),
            Self::Bisect(BisectStep::End) => "Encerrar a busca?".to_owned(),
            Self::Bisect(_) => "Ir para o próximo teste?".to_owned(),
        }
    }

    /// Where the files are different, as the user reads it.
    pub fn place(&self) -> String {
        match self {
            Self::Switch(place) => format!("em {}", place.name()),
            Self::Create { name, .. } => format!("em {name}"),
            Self::Bisect(BisectStep::End) => "no lugar de onde você saiu".to_owned(),
            Self::Bisect(_) => "no próximo commit a testar".to_owned(),
        }
    }

    /// `None` when the screen tells by itself, right where a message would cover the next step.
    fn arrived(&self) -> Option<String> {
        match self {
            Self::Switch(place @ Place::Commit(_)) => {
                Some(format!("Você está no commit {}, fora de uma branch.", place.name()))
            }
            Self::Switch(place) => Some(format!("Você está em {}.", place.name())),
            Self::Create { name, .. } => Some(format!("Você está em {name}.")),
            Self::Bisect(BisectStep::End) => Some("A busca terminou.".to_owned()),
            Self::Bisect(_) => None,
        }
    }
}

/// What happened with the changes that no commit has.
fn carried(carry: Carry, changed: usize, conflicts: usize) -> Option<String> {
    match (carry, changed) {
        (_, 0) => None,
        (Carry::PutAway, _) => Some("As alterações ficaram guardadas em um stash.".into()),
        (Carry::Join, _) if conflicts > 0 => {
            let files = count(conflicts, "arquivo", "arquivos");
            Some(format!("Há conflitos em {files}, e uma cópia ficou em um stash."))
        }
        (_, 1) => Some("1 arquivo alterado veio junto.".into()),
        (_, changed) => Some(format!("{changed} arquivos alterados vieram junto.")),
    }
}

/// What someone wants to see after a step of the search: what to test, or who brought the error.
fn where_to_look(bisect: &Bisect) -> Option<String> {
    match &bisect.stage {
        BisectStage::Testing { .. } => Some(bisect.head.clone()),
        BisectStage::Found(commit) => Some(commit.hash.clone()),
        BisectStage::Choosing | BisectStage::Unsure(_) => None,
    }
}

impl RepositorySession {
    /// Goes, and tells what came along. When a change is in the way, asks what to do with it.
    pub fn travel(&mut self, trip: Trip, carry: Carry, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        self.travel_and(
            trip,
            carry,
            move |problem, cx| {
                if let Some(problem) = problem {
                    // This runs while the session is being updated.
                    cx.defer(move |cx| {
                        this.update(cx, |_, cx| cx.emit(SessionEvent::Problem(problem.into())))
                            .ok();
                    });
                }
            },
            cx,
        );
    }

    /// The same, for who shows the problems.
    fn travel_and(
        &mut self,
        trip: Trip,
        carry: Carry,
        then: impl FnOnce(Option<String>, &mut gpui_kit::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let changed = match (&trip, carry) {
            // It may not have left the place.
            (Trip::Bisect(_), Carry::IfItFits) => 0,
            _ => self.view.read(cx).status().changed_files(),
        };
        let repository = self.repository.clone();
        let going = trip.clone();
        let act = move |engine: &Engine| {
            let entry = going.start(engine, carry)?;
            let conflicts = match carry {
                Carry::Join => repository.status()?.conflicts.len(),
                _ => 0,
            };
            let next = match &going {
                Trip::Bisect(_) => repository.bisect()?.and_then(|bisect| where_to_look(&bisect)),
                _ => None,
            };
            Ok((entry, conflicts, next))
        };
        self.perform(
            act,
            move |this, result, cx| match result {
                Ok((entry, conflicts, next)) => {
                    let texts = [trip.arrived(), carried(carry, changed, conflicts)];
                    let text: Vec<_> = texts.into_iter().flatten().collect();
                    if !text.is_empty() {
                        let text = text.join(" ").into();
                        cx.emit(SessionEvent::Done { text, entry: entry.id });
                    }
                    if let Some(next) = next {
                        this.show_in_graph(next, cx);
                    }
                    then(None, cx);
                }
                Err(GitError::ChangesInTheWay(files)) if carry == Carry::IfItFits => {
                    cx.emit(SessionEvent::InTheWay { trip, files });
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    pub fn create_branch(
        &mut self,
        name: String,
        from: Option<String>,
        switch: bool,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.clone();
        let told = move |problem: Option<String>, cx: &mut gpui_kit::App| {
            view.update(cx, |view, cx| view.branch_made(problem, cx));
        };
        if switch {
            let trip = Trip::Create { name, from };
            return self.travel_and(trip, Carry::IfItFits, told, cx);
        }
        let text = format!("A branch {name} foi criada.");
        let act = move |engine: &Engine| {
            engine.create_branch(&name, from.as_deref(), false, Carry::IfItFits)
        };
        self.perform(
            act,
            move |this, result, cx| match result {
                Ok(entry) => {
                    done(text)(this, Some(entry), cx);
                    told(None, cx);
                }
                Err(error) => told(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    /// `then` gets the problem, if there is one.
    pub fn rename_branch(
        &mut self,
        name: String,
        to: String,
        then: impl FnOnce(Option<String>, &mut gpui_kit::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = format!("{name} agora se chama {to}.");
        let act = move |engine: &Engine| engine.rename_branch(&name, &to);
        self.perform(
            act,
            move |this, result, cx| match result {
                Ok(entry) => {
                    done(text)(this, Some(entry), cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    /// How many commits only this branch has.
    pub fn only_in_branch(
        &self,
        name: String,
        cx: &gpui_kit::App,
    ) -> Task<Result<usize, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move { repository.only_in_branch(&name) })
    }

    /// Deletes it here and, with `server`, also there. That comes first: if it does not work, all
    /// stays as it was.
    pub fn delete_branch(
        &mut self,
        name: String,
        server: Option<(String, String)>,
        then: impl FnOnce(Option<String>, &mut gpui_kit::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = match &server {
            Some((remote, _)) => format!("{name} foi excluída daqui e do {remote}."),
            None => format!("{name} foi excluída."),
        };
        let network = self.network(format!("Para excluir {name} de {}.", self.repository.name()));
        let act = move |engine: &Engine| {
            if let Some((remote, there)) = &server {
                engine.delete_remote_branch(&network, remote, there)?;
            }
            engine.delete_branch(&name)
        };
        self.perform_online(
            act,
            move |this, result, cx| match result {
                Ok(entry) => {
                    done(text)(this, Some(entry), cx);
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }

    pub fn delete_remote_branch(
        &mut self,
        remote: String,
        name: String,
        then: impl FnOnce(Option<String>, &mut gpui_kit::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = format!("{name} foi excluída do {remote}.");
        let network = self.network(format!("Para excluir {name} de {}.", self.repository.name()));
        let act = move |engine: &Engine| engine.delete_remote_branch(&network, &remote, &name);
        self.perform_online(
            act,
            move |_, result, cx| match result {
                Ok(_) => {
                    cx.emit(SessionEvent::Told(text.into()));
                    then(None, cx);
                }
                Err(error) => then(Some(error.to_string()), cx),
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_happened_with_the_changes() {
        assert_eq!(carried(Carry::PutAway, 0, 0), None);
        let one = carried(Carry::IfItFits, 1, 0).unwrap();
        assert_eq!(one, "1 arquivo alterado veio junto.");
        let three = carried(Carry::Join, 3, 0).unwrap();
        assert_eq!(three, "3 arquivos alterados vieram junto.");
        let conflicts = carried(Carry::Join, 3, 2).unwrap();
        assert_eq!(conflicts, "Há conflitos em 2 arquivos, e uma cópia ficou em um stash.");
    }
}
