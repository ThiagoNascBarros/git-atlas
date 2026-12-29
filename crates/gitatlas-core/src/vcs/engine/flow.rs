//! Finishing what Git Flow starts, and the names that it uses.

use std::{collections::BTreeSet, path::PathBuf};

use super::{
    super::git::{FinishPlan, Flow, GitError, Network, Receiver, ReceiverState},
    Engine, Entry, Runner,
    branches::Changes,
};

impl Engine {
    /// Joins the branch with the ones that it is for, with the tag of the version in the middle, and
    /// ends at the last of them. It may stop there, with conflicts to solve: then the branch stays.
    pub fn finish_flow(&self, plan: &FinishPlan, delete: bool) -> Result<Entry, GitError> {
        let repository = self.repository();
        // Something may have changed since it was shown.
        let plan = repository.finish_plan(&plan.branch)?;
        let status = repository.status()?;
        let branch = format!("refs/heads/{}", plan.branch);
        let mut known = Vec::new();
        let mut in_the_way = BTreeSet::<PathBuf>::new();
        for tip in plan.receivers.iter().map(Receiver::tip).chain([branch.clone()]) {
            let changes = Changes::find(repository, &tip)?;
            in_the_way.extend(changes.in_the_way);
            known = changes.known;
        }
        if !in_the_way.is_empty() {
            return Err(GitError::ChangesInTheWay(in_the_way.into_iter().collect()));
        }
        if !status.staged.is_empty() {
            return Err(GitError::StagedLeft);
        }
        if repository.run(["var", "GIT_COMMITTER_IDENT"]).is_err() {
            return Err(GitError::IdentityMissing);
        }
        self.perform_moving(format!("Concluir {}", plan.branch), &known, |runner| {
            let Some((last, others)) = plan.receivers.split_last() else { return Ok(()) };
            for receiver in others {
                go(runner, receiver)?;
                let message = format!("Merge branch '{}'", plan.branch);
                if let Err(error) = join(runner, &branch, &message) {
                    // An old Git does not foresee them.
                    let conflicts = repository.status()?.conflicts;
                    let files: Vec<_> = conflicts.into_iter().map(|it| it.path).collect();
                    if files.is_empty() {
                        return Err(error);
                    }
                    let (into, from) = (receiver.name.clone(), plan.branch.clone());
                    return Err(GitError::FlowConflicts { into, from, files });
                }
                if let Some(tag) = &plan.tag {
                    runner.run(["tag", "-a", "-m", tag, tag])?;
                }
            }
            go(runner, last)?;
            let (from, message) = match &plan.tag {
                Some(tag) => {
                    (format!("refs/tags/{tag}"), format!("Merge tag '{tag}' into {}", last.name))
                }
                None => (branch, format!("Merge branch '{}' into {}", plan.branch, last.name)),
            };
            runner.may_stop(|runner| join(runner, &from, &message))?;
            if repository.operation()?.is_some() {
                let text = format!(
                    "Falta resolver os conflitos em {} e concluir o merge. A branch {} continua.",
                    last.name, plan.branch
                );
                runner.tell(text);
            } else if delete {
                runner.run(["branch", "-q", "-D", &plan.branch])?;
            }
            Ok(())
        })
    }

    /// All of it goes, or nothing does. There is no way back from this one.
    pub fn push_flow(
        &self,
        network: &Network,
        remote: &str,
        branches: &[String],
        tag: Option<&str>,
    ) -> Result<(), GitError> {
        let names: Vec<_> = branches.iter().map(String::as_str).chain(tag).collect();
        let label = format!("Enviar {} para {remote}", names.join(", "));
        let branches = branches.iter().map(|it| format!("refs/heads/{it}"));
        let all: Vec<_> = branches.chain(tag.map(|it| format!("refs/tags/{it}"))).collect();
        let mut arguments = vec!["push", "--progress", "--atomic", remote];
        arguments.extend(all.iter().map(String::as_str));
        self.online(network, &label, &arguments)
    }

    /// Only for this repository.
    pub fn set_flow(&self, flow: &Flow) -> Result<Entry, GitError> {
        let repository = self.repository();
        let is_name = |name: &str| {
            let name = format!("refs/heads/{name}");
            repository.run(["check-ref-format", &name]).is_ok()
        };
        let prefixes = [&flow.feature, &flow.release, &flow.hotfix, &flow.tag];
        let are_names = [&flow.main, &flow.develop].into_iter().all(|it| is_name(it))
            && prefixes.into_iter().all(|it| is_name(&format!("{it}x")));
        if !flow.is_clear() || !are_names {
            return Err(GitError::BadFlow);
        }
        let now = repository.references()?.flow;
        self.perform("Mudar os nomes do Git Flow", &[], |runner| {
            for ((key, name), (_, before)) in flow.keys().into_iter().zip(now.keys()) {
                if name != before {
                    runner.run(["config", "--local", key, name])?;
                }
            }
            Ok(())
        })
    }
}

/// Goes to a branch that is about to get something, with all that the server has.
fn go(runner: &mut Runner<'_>, receiver: &Receiver) -> Result<(), GitError> {
    let name = receiver.name.as_str();
    match &receiver.state {
        ReceiverState::Missing(there) => {
            runner.run(["checkout", "-q", "-b", name, "--track", there, "--"])?;
        }
        ReceiverState::Ready => {
            runner.run(["checkout", "-q", name, "--"])?;
        }
        ReceiverState::Behind(there) => {
            runner.run(["checkout", "-q", name, "--"])?;
            let there = format!("refs/remotes/{there}");
            runner.run(["-c", "merge.autoStash=false", "merge", "-q", "--ff-only", &there])?;
        }
    }
    Ok(())
}

fn join(runner: &mut Runner<'_>, from: &str, message: &str) -> Result<(), GitError> {
    let quiet = ["-c", "merge.autoStash=false", "merge", "-q"];
    let arguments = ["--no-ff", "--no-edit", "-m", message, from];
    runner.run(quiet.into_iter().chain(arguments)).map(|_| ())
}
