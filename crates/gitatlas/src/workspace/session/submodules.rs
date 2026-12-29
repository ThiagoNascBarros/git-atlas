//! The other repositories inside this one.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::{
    engine::{Engine, NewSubmodule},
    git::{Distance, GitError, Leaving, Submodule},
};
use gpui_kit::{App, AppContext as _, Context, Task};

use super::{RepositorySession, SessionEvent, network::Online, operations::done, report};
use crate::views::repository::SideTab;

/// Only one thing at a time talks to the servers.
const BUSY: &str = "Espere terminar o que está em andamento com o servidor, ou cancele.";

impl RepositorySession {
    /// Apart from the rest, since each one is another repository. A problem is one that the rest
    /// also has, and tells.
    pub fn read_submodules(&mut self, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let chosen = self.chosen_submodule.clone();
        let all = cx.background_spawn(async move {
            let all = repository.submodules()?;
            let chosen = all.iter().find(|it| Some(&it.path) == chosen.as_ref()).cloned();
            let distance = chosen.as_ref().map(|it| repository.distance(it).unwrap_or_default());
            Ok::<_, GitError>((all, chosen, distance.unwrap_or_default()))
        });
        self.reading_submodules = cx.spawn(async move |this, cx| {
            let Ok((all, chosen, distance)) = all.await else { return };
            this.update(cx, |this, cx| {
                let references = this.view.read(cx).references().clone();
                references.update(cx, |it, cx| it.set_submodules(all, cx));
                this.show_submodule(chosen, distance, cx);
            })
            .ok();
        });
    }

    /// Tells about this one on the panel.
    pub(super) fn choose_submodule(&mut self, path: &Path, cx: &mut Context<Self>) {
        let view = self.view.read(cx);
        let all = view.references().read(cx).submodules();
        let Some(chosen) = all.iter().find(|it| it.path == path).cloned() else { return };
        self.close_diff(cx);
        self.chosen_submodule = Some(chosen.path.clone());
        self.show_submodule(Some(chosen), Distance::default(), cx);
        self.view.update(cx, |it, cx| it.show_side(SideTab::Submodule, cx));
        // And its commits.
        self.read_submodules(cx);
    }

    fn show_submodule(
        &mut self,
        chosen: Option<Submodule>,
        distance: Distance,
        cx: &mut Context<Self>,
    ) {
        let is_gone = chosen.is_none();
        self.view.update(cx, |view, cx| {
            view.submodule().clone().update(cx, |it, cx| it.set(chosen, distance, cx));
            if is_gone && view.side() == SideTab::Submodule {
                view.show_side(SideTab::Changes, cx);
            }
        });
        if is_gone {
            self.chosen_submodule = None;
        }
    }

    /// `then` gets the problem, if there is one. Stopping it is not one.
    pub fn add_submodule(
        &mut self,
        new: NewSubmodule,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.running.is_some() {
            return then(Some(BUSY.into()), cx);
        }
        self.adding_submodule = Some(Box::new(then));
        self.go_online(Online::AddSubmodule(new), cx);
    }

    /// To the commit of the project. Without any path, all of them.
    pub fn update_submodules(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return cx.emit(SessionEvent::Attention(BUSY.into()));
        }
        self.go_online(Online::UpdateSubmodules(paths), cx);
    }

    /// The commit of its folder is the one of the project from now on.
    pub fn use_submodule(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let text = format!("O projeto vai usar o commit de {}.", path.display());
        self.operate_and(move |engine| engine.stage(&[path]), done(text), cx);
    }

    pub fn leaving_submodule(&self, path: PathBuf, cx: &App) -> Task<Result<Leaving, GitError>> {
        let repository = self.repository.clone();
        cx.background_spawn(async move {
            let mut all = repository.submodules()?.into_iter();
            let submodule = all.find(|it| it.path == path);
            repository.leaving_submodule(&submodule.ok_or(GitError::SubmoduleGone(path))?)
        })
    }

    /// `known` is what the user agreed to lose, and `then` gets the problem, if there is one.
    pub fn remove_submodule(
        &mut self,
        path: PathBuf,
        known: Leaving,
        then: impl FnOnce(Option<String>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let text = format!("O submódulo {} foi removido.", path.display());
        let act = move |engine: &Engine| engine.remove_submodule(&path, &known);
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

    /// The form shows why it was not added, and closes with anything else.
    pub(super) fn submodule_added(
        &mut self,
        result: Result<(), &GitError>,
        cx: &mut Context<Self>,
    ) {
        let problem = result.err().filter(|error| !matches!(error, GitError::Cancelled));
        match (self.adding_submodule.take(), problem) {
            (Some(then), problem) => then(problem.map(ToString::to_string), cx),
            (None, Some(error)) => report(error, cx),
            (None, None) => {}
        }
    }
}
