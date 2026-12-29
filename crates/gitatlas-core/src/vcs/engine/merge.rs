//! Joining a branch with another.

use std::{collections::BTreeSet, fs, path::PathBuf};

use super::{
    super::git::{GitError, Repository},
    Engine, Entry, Place, Runner,
    branches::Changes,
    commit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeWay {
    /// Even when it could just move forward.
    Commit,
    /// A single commit that knows nothing of the other branch.
    Squash,
    OnlyForward,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joining {
    pub from: Place,
    /// The local branch that receives. It is checked out, if it has to.
    pub into: String,
    pub way: MergeWay,
}

impl Joining {
    fn target(&self) -> String {
        format!("refs/heads/{}", self.into)
    }

    /// As Git would write it.
    fn message(&self) -> String {
        let from = self.from.full_name();
        let what = match &self.from {
            Place::Branch(_) => "branch",
            Place::Remote { .. } => "remote-tracking branch",
            Place::Commit(_) => "commit",
        };
        match self.into.as_str() {
            "main" | "master" => format!("Merge {what} '{from}'"),
            into => format!("Merge {what} '{from}' into {into}"),
        }
    }
}

impl Engine {
    /// With conflicts, it stops for the user to solve them: only a merge that makes a commit does
    /// that. In the other ways, nothing changes.
    pub fn merge(&self, merge: &Joining) -> Result<Entry, GitError> {
        let repository = self.repository();
        let (into, from) = (merge.target(), merge.from.reference());
        let label = format!("Mesclar {} em {}", merge.from.full_name(), merge.into);
        let (own, incoming) = repository.apart(&into, &from)?;
        if incoming == 0 {
            return Err(GitError::NothingToMerge(merge.into.clone()));
        }
        if merge.way == MergeWay::OnlyForward && own > 0 {
            return Err(GitError::CannotForward(merge.into.clone()));
        }
        let status = repository.status()?;
        let is_here = status.branch.as_deref() == Some(&merge.into);
        if merge.way == MergeWay::OnlyForward && !is_here {
            // No file has to change for that.
            return self.perform(label, &[], |runner| {
                runner.run(["branch", "-q", "-f", "--no-track", &merge.into, &from]).map(|_| ())
            });
        }
        let changes = Changes::between(repository, &format!("{into}...{from}"))?;
        let blocks = match is_here {
            true => changes.in_the_way,
            false => in_the_way_of_both(repository, &into, &changes)?,
        };
        if !blocks.is_empty() {
            return Err(GitError::ChangesInTheWay(blocks));
        }
        if merge.way != MergeWay::OnlyForward {
            // Git would refuse: they would go in the same commit.
            if !status.staged.is_empty() {
                return Err(GitError::StagedLeft);
            }
            if repository.run(["var", "GIT_COMMITTER_IDENT"]).is_err() {
                return Err(GitError::IdentityMissing);
            }
        }
        self.perform_moving(label, &changes.known, |runner| {
            if !is_here {
                runner.run(["checkout", "-q", &merge.into, "--"])?;
            }
            let quiet = ["-c", "merge.autoStash=false", "merge", "-q"];
            match merge.way {
                MergeWay::Commit => runner.may_stop(|runner| {
                    let message = merge.message();
                    let arguments = ["--no-ff", "--no-edit", "-m", &message, &from];
                    runner.run(quiet.into_iter().chain(arguments)).map(|_| ())
                }),
                MergeWay::OnlyForward => {
                    let arguments = ["--ff-only", &from];
                    runner.run(quiet.into_iter().chain(arguments)).map(|_| ())
                }
                MergeWay::Squash => {
                    let message = squashed(repository, merge, &into, &from)?;
                    let result = squash(runner, &message, &from);
                    if result.is_err() {
                        // Git would suggest it in the next commit, whatever it was.
                        forget(repository, "SQUASH_MSG")?;
                        forget(repository, "MERGE_MSG")?;
                    }
                    result
                }
            }
        })
    }
}

/// The changes that would be lost on the way to `into` or with what comes from `from`.
fn in_the_way_of_both(
    repository: &Repository,
    into: &str,
    join: &Changes,
) -> Result<Vec<PathBuf>, GitError> {
    let go = Changes::find(repository, into)?;
    // What is here and in no change of the user leaves on the way.
    let clean = repository.paths(["ls-files", "-z"])?.into_iter().collect::<BTreeSet<_>>();
    let stays = |it: &&PathBuf| join.known.contains(it) || !clean.contains(*it);
    let join = join.in_the_way.iter().filter(stays).cloned();
    let all: BTreeSet<_> = go.in_the_way.into_iter().chain(join).collect();
    Ok(all.into_iter().collect())
}

fn squash(runner: &mut Runner<'_>, message: &str, from: &str) -> Result<(), GitError> {
    let arguments = ["-c", "merge.autoStash=false", "merge", "-q", "--squash", "--ff", from];
    if let Err(error) = runner.run(arguments) {
        let conflicts = runner.repository().status()?.conflicts;
        return Err(match conflicts.is_empty() {
            true => error,
            false => GitError::MergeConflicts(conflicts.into_iter().map(|it| it.path).collect()),
        });
    }
    commit(runner, message, false)
}

/// The message of the only commit or, of several, a list of their titles.
fn squashed(
    repository: &Repository,
    merge: &Joining,
    into: &str,
    from: &str,
) -> Result<String, GitError> {
    let range = format!("{into}..{from}");
    let log = |format| repository.run(["log", "--no-merges", "--reverse", format, &range, "--"]);
    let titles = String::from_utf8_lossy(&log("--format=%s")?).into_owned();
    if titles.lines().count() == 1 {
        return Ok(String::from_utf8_lossy(&log("--format=%B")?).trim().to_owned());
    }
    let titles: Vec<_> = titles.lines().map(|title| format!("* {title}")).collect();
    Ok(format!("{} (squash)\n\n{}", merge.message(), titles.join("\n")))
}

fn forget(repository: &Repository, name: &str) -> Result<(), GitError> {
    let path = repository.run(["rev-parse", "--git-path", name])?;
    let path = String::from_utf8_lossy(&path).trim_end_matches('\n').to_owned();
    fs::remove_file(repository.root().join(path)).ok();
    Ok(())
}
