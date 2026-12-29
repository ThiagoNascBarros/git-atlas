//! Making commits again in the branch, undoing them with others, and taking the branch back.

use std::{collections::BTreeSet, path::PathBuf};

use super::{
    super::git::{GitError, Repository},
    Engine, Entry, Runner,
    branches::Changes,
};

/// Where the commits after the chosen one go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reset {
    /// Their changes are ready for a new commit.
    Soft,
    /// Their changes stay in the files.
    Mixed,
    /// Nowhere. The changes that no commit has go too.
    Hard,
}

/// What a reset would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResetPreview {
    /// The hash and the title of the newest ones that leave the branch.
    pub leaving: Vec<(String, String)>,
    /// How many leave.
    pub total: usize,
    /// How many come: some do when the chosen one is not in the branch.
    pub coming: usize,
    /// How many files with changes would go back.
    pub files: usize,
}

/// More would not fit in the question.
const MOST_LEAVING: &str = "-5";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Copying {
    Again,
    Undone,
}

impl Copying {
    fn command(self) -> &'static str {
        match self {
            Self::Again => "cherry-pick",
            Self::Undone => "revert",
        }
    }
}

impl Engine {
    /// Makes these commits again on what is checked out, from the first one to the last one. It may
    /// stop with conflicts.
    pub fn cherry_pick(&self, commits: &[String]) -> Result<Entry, GitError> {
        self.copy(commits, Copying::Again)
    }

    /// Makes commits that undo these, from the first one to the last one, so the newest should come
    /// first. It may stop with conflicts.
    pub fn revert(&self, commits: &[String]) -> Result<Entry, GitError> {
        self.copy(commits, Copying::Undone)
    }

    fn copy(&self, commits: &[String], copying: Copying) -> Result<Entry, GitError> {
        let repository = self.repository();
        let status = repository.status()?;
        let what = match commits {
            [hash] => short(hash).to_owned(),
            _ => format!("{} commits", commits.len()),
        };
        let label = match (copying, &status.branch) {
            (Copying::Again, Some(branch)) => format!("Aplicar {what} em {branch}"),
            (Copying::Again, None) => format!("Aplicar {what}"),
            (Copying::Undone, _) => format!("Reverter {what}"),
        };
        let (mut known, mut blocks, mut has_merge) = (Vec::new(), BTreeSet::new(), false);
        for hash in commits {
            let parents = repository.run(["rev-list", "--parents", "-n1", hash, "--"])?;
            has_merge |= parents.split(|it| *it == b' ').count() > 2;
            let is_undone = copying == Copying::Undone;
            let changes = Changes::of_commit(repository, hash, is_undone)?;
            known = changes.known;
            blocks.extend(changes.in_the_way);
        }
        if !blocks.is_empty() {
            return Err(GitError::ChangesInTheWay(blocks.into_iter().collect()));
        }
        // Git would refuse: they would go in the same commit.
        if !status.staged.is_empty() {
            return Err(GitError::StagedLeft);
        }
        if repository.run(["var", "GIT_COMMITTER_IDENT"]).is_err() {
            return Err(GitError::IdentityMissing);
        }
        self.perform_moving(label, &known, |runner| {
            let mut arguments = vec![copying.command()];
            if copying == Copying::Undone {
                arguments.push("--no-edit");
            }
            // Of a merge, what it brought to its first side. An old Git only takes it with merges.
            if has_merge {
                arguments.extend(["-m", "1"]);
            }
            arguments.extend(commits.iter().map(String::as_str));
            let mut left_out = 0;
            runner.may_stop(|runner| {
                left_out = copy_all(runner, copying, &arguments, commits.len())?;
                Ok(())
            })?;
            if left_out == commits.len() {
                return Err(GitError::NothingToCopy);
            }
            if left_out > 0 && runner.repository().operation()?.is_none() {
                runner.tell(match left_out {
                    1 => "1 commit não mudava nada e ficou de fora.".to_owned(),
                    number => format!("{number} commits não mudavam nada e ficaram de fora."),
                });
            }
            Ok(())
        })
    }

    /// What there is to know before [`Self::reset`].
    pub fn reset_preview(&self, target: &str) -> Result<ResetPreview, GitError> {
        let repository = self.repository();
        let (total, coming) = repository.apart("HEAD", target)?;
        let range = format!("{target}..HEAD");
        let log = repository.run(["log", MOST_LEAVING, "--format=%h%x00%s", &range, "--"])?;
        let text = String::from_utf8_lossy(&log).into_owned();
        let pair = |line: &str| line.split_once('\0').map(|(a, b)| (a.to_owned(), b.to_owned()));
        let files = Changes::find(repository, target)?.lost_by_force().len();
        Ok(ResetPreview { leaving: text.lines().filter_map(pair).collect(), total, coming, files })
    }

    /// Takes the branch that is checked out to another commit.
    pub fn reset(&self, target: &str, how: Reset) -> Result<Entry, GitError> {
        let repository = self.repository();
        let changes = Changes::find(repository, target)?;
        let status = repository.status()?;
        let branch = status.branch.as_deref().unwrap_or("HEAD");
        let label = format!("Voltar {branch} até {}", short(target));
        let reset = |option: &'static str| {
            move |runner: &mut Runner<'_>| {
                runner.run(["reset", "-q", option, target, "--"]).map(|_| ())
            }
        };
        match how {
            Reset::Soft => self.perform(label, &[], |runner| {
                // It takes no `--` after the commit.
                runner.run(["reset", "-q", "--soft", target]).map(|_| ())
            }),
            Reset::Mixed => self.perform(label, &[], reset("--mixed")),
            Reset::Hard => self.perform_moving(label, &changes.lost_by_force(), reset("--hard")),
        }
    }
}

/// Runs it to the end, or to where it stops. Commits that change nothing here are left out. Returns
/// how many were.
fn copy_all(
    runner: &mut Runner<'_>,
    copying: Copying,
    arguments: &[&str],
    number: usize,
) -> Result<usize, GitError> {
    let mut left_out = 0;
    let mut result = runner.run(arguments);
    loop {
        let repository = runner.repository();
        match result {
            Err(GitError::Failed(_))
                if left_out < number && has_nothing_here(repository, copying)? =>
            {
                left_out += 1;
                // One alone leaves nothing halfway, if it is to be undone.
                if repository.operation()?.is_none() {
                    return Ok(left_out);
                }
                result = runner.run([copying.command(), "--skip"]);
            }
            Err(error) => return Err(error),
            Ok(_) => return Ok(left_out),
        }
    }
}

/// It stopped because the commit would be empty.
fn has_nothing_here(repository: &Repository, copying: Copying) -> Result<bool, GitError> {
    let is_there = |name| repository.run(["rev-parse", "--verify", "-q", name]).is_ok();
    let has_conflicts = !repository.run(["ls-files", "--unmerged"])?.is_empty();
    // Without this mark, a cherry-pick stopped for another reason. A revert has none.
    let is_known = copying == Copying::Undone || is_there("CHERRY_PICK_HEAD");
    Ok(is_known && !has_conflicts && repository.run(["diff", "--cached", "--quiet"]).is_ok())
}

fn short(hash: &str) -> &str {
    hash.get(..7).unwrap_or(hash)
}

impl Changes {
    /// About what `commit` changed, or about undoing it.
    fn of_commit(repository: &Repository, commit: &str, is_undone: bool) -> Result<Self, GitError> {
        let parent = format!("{commit}^1");
        let from = match repository.run(["rev-parse", "--verify", "-q", &parent]) {
            Ok(_) => parent,
            // The first commit of all: against nothing.
            Err(_) => {
                let hash = repository.run(["hash-object", "-t", "tree", "/dev/null"])?;
                String::from_utf8_lossy(&hash).trim().to_owned()
            }
        };
        match is_undone {
            true => Self::between(repository, &[commit, &from]),
            false => Self::between(repository, &[&from, commit]),
        }
    }

    /// What there would be no other way to get back.
    fn lost_by_force(&self) -> Vec<PathBuf> {
        self.known.iter().chain(&self.unknown_in_the_way).cloned().collect()
    }
}
