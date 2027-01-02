//! The search for the commit that brought an error, which Git calls bisect: what was marked and
//! what is left, no matter who started it.

use std::{collections::BTreeMap, ffi::OsStr, fs, os::unix::ffi::OsStrExt as _, path::PathBuf};

use super::{Commit, GitError, Repository, log};

/// What a test of a commit can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    /// The error is not there yet.
    Good,
    /// It is already there.
    Bad,
    /// It could not be tested.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BisectStage {
    /// It takes one of each to start.
    Choosing,
    /// Git chose a commit to test, and went there. After it, about this many.
    Testing { commits: usize, tests: usize },
    /// The one that brought the error.
    Found(Box<Commit>),
    /// It is one of this many, that were skipped or have the error.
    Unsure(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bisect {
    /// The branch or the commit to go back to in the end.
    pub from: String,
    /// What is checked out.
    pub head: String,
    /// The hash of each commit that was marked.
    pub marks: Vec<(String, Mark)>,
    pub stage: BisectStage,
    /// What Git calls a bad and a good commit here, as who started it may choose.
    pub(crate) terms: [String; 2],
}

impl Bisect {
    pub fn mark_of(&self, hash: &str) -> Option<Mark> {
        self.marks.iter().find(|(marked, _)| marked == hash).map(|(_, mark)| *mark)
    }

    /// Where to go back to, as the user reads it.
    pub fn from_name(&self) -> &str {
        let is_hash = self.from.len() >= 40 && self.from.bytes().all(|it| it.is_ascii_hexdigit());
        if is_hash { &self.from[..7] } else { &self.from }
    }

    /// The commit that brought the error, if it is already known.
    pub fn found(&self) -> Option<&Commit> {
        match &self.stage {
            BisectStage::Found(commit) => Some(commit),
            _ => None,
        }
    }

    pub fn has(&self, mark: Mark) -> bool {
        self.marks.iter().any(|(_, it)| *it == mark)
    }
}

/// What Git keeps about the search, besides its references.
const FILES: [&str; 7] = [
    "BISECT_START",
    "BISECT_LOG",
    "BISECT_NAMES",
    "BISECT_TERMS",
    "BISECT_EXPECTED_REV",
    "BISECT_ANCESTORS_OK",
    "BISECT_FIRST_PARENT",
];

/// How many tests Git expects, out of this many commits that may have brought the error.
fn tests_for(commits: usize) -> usize {
    if commits < 3 {
        return 0;
    }
    let tests = commits.ilog2() as usize;
    let whole = 1_usize << tests;
    if whole < 3 * (commits - whole) { tests } else { tests - 1 }
}

impl Repository {
    /// The folder of Git, that each worktree has its own.
    fn own_folder(&self) -> Result<PathBuf, GitError> {
        let mut folder = self.run(["rev-parse", "--absolute-git-dir"])?;
        folder.pop_if(|last| *last == b'\n');
        Ok(PathBuf::from(OsStr::from_bytes(&folder)))
    }

    /// Each file about the search, with what it has.
    pub(in crate::vcs) fn bisect_files(&self) -> Result<BTreeMap<String, String>, GitError> {
        let folder = self.own_folder()?;
        let read = |name: &str| {
            let bytes = fs::read(folder.join(name)).ok()?;
            Some((name.to_owned(), String::from_utf8_lossy(&bytes).into_owned()))
        };
        Ok(FILES.into_iter().filter_map(read).collect())
    }

    /// Leaves one of those files with this or, without it, takes it away.
    pub(in crate::vcs) fn put_bisect_file(
        &self,
        name: &str,
        text: Option<&str>,
    ) -> Result<(), GitError> {
        let path = self.own_folder()?.join(name);
        match text {
            Some(text) => fs::write(path, text)?,
            None if path.exists() => fs::remove_file(path)?,
            None => {}
        }
        Ok(())
    }

    /// `None` when nobody is looking for anything.
    pub fn bisect(&self) -> Result<Option<Bisect>, GitError> {
        let files = self.bisect_files()?;
        let Some(from) = files.get("BISECT_START") else { return Ok(None) };
        let Some(head) = self.head()? else { return Ok(None) };
        let mut words = files.get("BISECT_TERMS").into_iter().flat_map(|text| text.lines());
        let mut word = |usual: &str| words.next().unwrap_or(usual).to_owned();
        let terms = [word("bad"), word("good")];
        let format = "--format=%(objectname) %(refname:lstrip=2)";
        let marks = self.run(["for-each-ref", format, "refs/bisect"])?;
        let read = |line: &str| {
            let (hash, name) = line.split_once(' ')?;
            let mark = match name.strip_suffix(hash).and_then(|it| it.strip_suffix('-')) {
                Some("skip") => Mark::Skipped,
                Some(word) if word == terms[1] => Mark::Good,
                None if name == terms[0] => Mark::Bad,
                _ => return None,
            };
            Some((hash.to_owned(), mark))
        };
        let marks = String::from_utf8_lossy(&marks).lines().filter_map(read).collect();
        let from = from.trim().to_owned();
        let mut bisect = Bisect { from, head, marks, stage: BisectStage::Choosing, terms };
        bisect.stage = self.stage_of(&bisect)?;
        Ok(Some(bisect))
    }

    fn stage_of(&self, bisect: &Bisect) -> Result<BisectStage, GitError> {
        let of = |mark: Mark| bisect.marks.iter().filter(move |(_, it)| *it == mark);
        let Some((bad, _)) = of(Mark::Bad).next() else { return Ok(BisectStage::Choosing) };
        if !bisect.has(Mark::Good) {
            return Ok(BisectStage::Choosing);
        }
        let since_good = |tip: &str| {
            let good = of(Mark::Good).map(|(hash, _)| hash.as_str());
            let output = self.run(["rev-list", tip, "--not"].into_iter().chain(good))?;
            let output = String::from_utf8_lossy(&output);
            Ok::<Vec<_>, GitError>(output.lines().map(str::to_owned).collect())
        };
        let suspects = since_good(bad)?;
        if let [found] = suspects.as_slice() {
            let format = format!("--format={}", log::FORMAT);
            let output = self.run(["log", "-1", &format, found, "--"])?;
            let commit = log::parse(String::from_utf8_lossy(&output).trim_end_matches('\n'));
            return Ok(commit.map_or(BisectStage::Choosing, |it| BisectStage::Found(Box::new(it))));
        }
        if suspects.iter().all(|hash| bisect.mark_of(hash).is_some()) {
            return Ok(BisectStage::Unsure(suspects.len()));
        }
        let before = since_good(&bisect.head)?.len();
        let commits = suspects.len().saturating_sub(before + 1);
        Ok(BisectStage::Testing { commits, tests: tests_for(suspects.len()) })
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Sandbox;
    use super::*;

    /// Eight commits, from the oldest to the newest.
    fn sandbox() -> (Sandbox, Vec<String>) {
        let sandbox = Sandbox::new();
        let hashes = (1..=8).map(|at| {
            let text = format!("{at}\n");
            sandbox.commit_hash("a.txt", &text, &format!("Commit {at}"))
        });
        let hashes = hashes.collect();
        (sandbox, hashes)
    }

    fn bisect(sandbox: &Sandbox) -> Bisect {
        sandbox.repository.bisect().unwrap().unwrap()
    }

    #[test]
    fn follows_the_search_to_the_end() {
        let (sandbox, hashes) = sandbox();
        assert_eq!(sandbox.repository.bisect().unwrap(), None);
        sandbox.git(&["bisect", "start"]);
        let it = bisect(&sandbox);
        assert_eq!((it.from.as_str(), &it.stage), ("main", &BisectStage::Choosing));
        assert_eq!(it.head, hashes[7]);
        sandbox.git(&["bisect", "bad"]);
        assert!(bisect(&sandbox).has(Mark::Bad) && !bisect(&sandbox).has(Mark::Good));
        assert_eq!(bisect(&sandbox).stage, BisectStage::Choosing);

        // The same numbers that Git tells.
        sandbox.git(&["bisect", "good", &hashes[0]]);
        let it = bisect(&sandbox);
        assert_eq!(it.stage, BisectStage::Testing { commits: 3, tests: 2 });
        assert_eq!(it.head, hashes[3]);
        assert_eq!(it.mark_of(&hashes[0]), Some(Mark::Good));
        assert_eq!(it.mark_of(&hashes[7]), Some(Mark::Bad));
        assert_eq!(it.mark_of(&hashes[3]), None);
        sandbox.git(&["bisect", "good"]);
        assert_eq!(bisect(&sandbox).stage, BisectStage::Testing { commits: 1, tests: 1 });
        sandbox.git(&["bisect", "bad"]);
        assert_eq!(bisect(&sandbox).stage, BisectStage::Testing { commits: 0, tests: 0 });
        sandbox.git(&["bisect", "good"]);
        let BisectStage::Found(commit) = bisect(&sandbox).stage else { panic!() };
        assert_eq!((commit.hash, commit.subject.as_str()), (hashes[5].clone(), "Commit 6"));
        sandbox.git(&["bisect", "reset"]);
        assert_eq!(sandbox.repository.bisect().unwrap(), None);
    }

    #[test]
    fn the_skipped_ones_may_hide_the_answer() {
        let (sandbox, hashes) = sandbox();
        sandbox.git(&["bisect", "start", &hashes[3], &hashes[0]]);
        sandbox.git(&["bisect", "skip"]);
        let it = bisect(&sandbox);
        assert!(it.has(Mark::Skipped) && matches!(it.stage, BisectStage::Testing { .. }), "{it:?}");
        // Git takes this end as a failure.
        sandbox.git_stops(&["bisect", "skip"]);
        assert_eq!(bisect(&sandbox).stage, BisectStage::Unsure(3));
    }

    #[test]
    fn knows_the_words_of_who_started_it() {
        let (sandbox, hashes) = sandbox();
        sandbox.git(&["switch", "-q", "--detach"]);
        sandbox.git(&["bisect", "start", "--term-new", "lento", "--term-old", "rápido"]);
        sandbox.git(&["bisect", "lento"]);
        sandbox.git(&["bisect", "rápido", &hashes[1]]);
        let it = bisect(&sandbox);
        assert_eq!(it.terms, ["lento", "rápido"]);
        assert_eq!(it.from, hashes[7]);
        assert_eq!(it.from_name(), &hashes[7][..7]);
        assert_eq!(it.mark_of(&hashes[1]), Some(Mark::Good));
        assert_eq!(it.mark_of(&hashes[7]), Some(Mark::Bad));
    }
}
