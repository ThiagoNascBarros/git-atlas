//! Looking for the commit that brought an error, one test at a time.

use std::{collections::HashSet, path::PathBuf};

use super::{
    super::git::{Bisect, BisectStage, GitError, Mark},
    Carry, Engine, Entry, Runner,
    branches::{Changes, exists},
};

/// Where Git writes the commit it is about to check out.
const NEXT: &str = "BISECT_EXPECTED_REV";

impl Engine {
    /// Starts to look, without any mark yet.
    pub fn start_bisect(&self) -> Result<Entry, GitError> {
        self.perform("Procurar o commit com erro", &[], |runner| {
            runner.run(["bisect", "start"]).map(|_| ())
        })
    }

    /// Tells what a commit is, and goes to the next one to test. The first mark starts the search.
    pub fn mark(&self, commit: &str, mark: Mark, carry: Carry) -> Result<Entry, GitError> {
        let short = commit.get(..7).unwrap_or(commit);
        let label = match mark {
            Mark::Good => format!("Marcar {short} como bom"),
            Mark::Bad => format!("Marcar {short} como ruim"),
            Mark::Skipped => format!("Pular {short}"),
        };
        let bisect = self.repository().bisect()?;
        self.check_order(bisect.as_ref(), commit, mark)?;
        let word = match (&bisect, mark) {
            (_, Mark::Skipped) => "skip",
            (Some(bisect), Mark::Bad) => &bisect.terms[0],
            (Some(bisect), Mark::Good) => &bisect.terms[1],
            (None, Mark::Bad) => "bad",
            (None, Mark::Good) => "good",
        };
        // Only Git knows where it will go, so what is in the way shows after it tries.
        let changes = self.changes_to("HEAD", carry)?;
        let at_risk = self.at_risk(bisect.as_ref(), commit, mark)?;
        self.carrying(label, changes, &at_risk, carry, |runner| {
            if bisect.is_none() {
                runner.run(["bisect", "start"])?;
            }
            step(runner, word, commit)?;
            if at_risk.is_empty() {
                return Ok(());
            }
            let lost = runner.repository().paths(["ls-files", "-z"])?;
            let lost: Vec<_> = at_risk.iter().filter(|it| lost.contains(it)).cloned().collect();
            match lost.is_empty() {
                true => Ok(()),
                false => Err(GitError::ChangesInTheWay(lost)),
            }
        })
    }

    /// Forgets the search and goes back to where it started.
    pub fn end_bisect(&self, carry: Carry) -> Result<Entry, GitError> {
        let repository = self.repository();
        let from = repository.bisect()?.map(|bisect| bisect.from).unwrap_or_default();
        let is_commit =
            || repository.run(["cat-file", "-e", &format!("{from}^{{commit}}")]).is_ok();
        let (target, arguments) = if exists(repository, &from) {
            (format!("refs/heads/{from}"), vec!["bisect", "reset"])
        } else if !from.is_empty() && is_commit() {
            (from, vec!["bisect", "reset"])
        } else {
            // The branch is gone, so it stays here.
            ("HEAD".to_owned(), vec!["bisect", "reset", "HEAD"])
        };
        let changes = self.changes_to(&target, carry)?;
        self.carrying("Encerrar a busca".to_owned(), changes, &[], carry, |runner| {
            runner.run(arguments).map(|_| ())
        })
    }

    /// Git only complains after it wrote down the mark, and its reason is hard to follow.
    fn check_order(
        &self,
        bisect: Option<&Bisect>,
        commit: &str,
        mark: Mark,
    ) -> Result<(), GitError> {
        let came_after = |other: &(String, Mark)| {
            let (bad, good) = match (mark, other.1) {
                (Mark::Good, Mark::Bad) => (other.0.as_str(), commit),
                (Mark::Bad, Mark::Good) => (commit, other.0.as_str()),
                _ => return false,
            };
            self.repository().run(["merge-base", "--is-ancestor", bad, good]).is_ok()
        };
        match bisect.is_some_and(|bisect| bisect.marks.iter().any(came_after)) {
            true => Err(GitError::GoodAfterBad),
            false => Ok(()),
        }
    }

    /// Files that Git ignores now and that some of the commits to test may have: it would write over
    /// them without a word.
    fn at_risk(
        &self,
        bisect: Option<&Bisect>,
        commit: &str,
        mark: Mark,
    ) -> Result<Vec<PathBuf>, GitError> {
        let marks = bisect.map(|bisect| bisect.marks.as_slice()).unwrap_or_default();
        let marks = marks.iter().map(|(hash, mark)| (hash.as_str(), *mark));
        let all: Vec<_> = [(commit, mark)].into_iter().chain(marks).collect();
        let of = |mark| all.iter().filter(move |it| it.1 == mark).map(|it| it.0);
        let mut good = of(Mark::Good).peekable();
        let (Some(bad), true) = (of(Mark::Bad).next(), good.peek().is_some()) else {
            return Ok(Vec::new());
        };
        let options = ["log", "--format=", "--name-only", "--no-renames", "--diff-filter=AD", "-z"];
        let range = [bad, "--not"].into_iter().chain(good).chain(["--"]);
        let repository = self.repository();
        let mut paths = repository.paths(options.into_iter().chain(range))?;
        let known: HashSet<_> = repository.paths(["ls-files", "-z"])?.into_iter().collect();
        paths.sort_unstable();
        paths.dedup();
        paths.retain(|path| {
            let there = repository.root().join(path).symlink_metadata();
            there.is_ok_and(|it| !it.is_dir()) && !known.contains(path)
        });
        Ok(paths)
    }
}

fn step(runner: &mut Runner<'_>, word: &str, commit: &str) -> Result<(), GitError> {
    let Err(error) = runner.run(["bisect", word, commit]) else { return Ok(()) };
    let repository = runner.repository();
    // With only skipped ones left, Git ends as if it had failed.
    let stage = repository.bisect()?.map(|bisect| bisect.stage);
    if matches!(stage, Some(BisectStage::Unsure(_))) {
        return Ok(());
    }
    if let Some(next) = repository.bisect_files()?.get(NEXT) {
        let blocks = Changes::find(repository, next.trim())?.in_the_way;
        if !blocks.is_empty() {
            return Err(GitError::ChangesInTheWay(blocks));
        }
    }
    Err(error)
}
