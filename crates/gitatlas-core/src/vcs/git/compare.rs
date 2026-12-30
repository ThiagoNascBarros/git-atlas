//! What is different between two points of the history, or between one of them and the files as they
//! are now.

use std::{collections::HashSet, ffi::OsString};

use super::{Change, ChangeKind, Commit, GitError, Repository, show::parse_name_status};

/// More would not fit in the panel.
const MOST: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// The hashes of the two sides. Without the second, it is with the files as they are now.
    pub old: String,
    pub new: Option<String>,
    /// The newest commits that only one of the sides has, and how many there are. With the files as
    /// they are now, there are none.
    pub only_old: Vec<Commit>,
    pub total_old: usize,
    pub only_new: Vec<Commit>,
    pub total_new: usize,
    /// What it takes to go from the first to the second.
    pub files: Vec<Change>,
}

impl Repository {
    pub fn compare(&self, old: &str, new: Option<&str>) -> Result<Comparison, GitError> {
        let old = self.commit_of(old)?;
        let new = new.map(|new| self.commit_of(new)).transpose()?;
        let mut arguments: Vec<OsString> =
            ["diff", "--name-status", "-z", "--find-renames", "--no-ext-diff", "--end-of-options"]
                .map(OsString::from)
                .into();
        arguments.push(old.clone().into());
        arguments.extend(new.clone().map(OsString::from));
        arguments.push("--".into());
        let mut files = parse_name_status(&self.run(arguments)?);
        let Some(new) = new else {
            let unknown =
                self.paths(["ls-files", "--others", "--exclude-standard", "-z", "--full-name"])?;
            let change = |path| Change { path, original: None, kind: ChangeKind::Untracked };
            files.extend(unknown.into_iter().map(change));
            // A file with a conflict comes twice.
            let mut known = HashSet::new();
            files.retain(|it| known.insert(it.path.clone()));
            files.sort_by(|a, b| a.path.cmp(&b.path));
            let (only_old, only_new) = (Vec::new(), Vec::new());
            return Ok(Comparison {
                old,
                new: None,
                only_old,
                total_old: 0,
                only_new,
                total_new: 0,
                files,
            });
        };
        let both = format!("{old}...{new}");
        let totals = self.run(["rev-list", "--left-right", "--count", &both, "--"])?;
        let totals = String::from_utf8_lossy(&totals);
        let mut totals = totals.split_whitespace().map(|it| it.parse().unwrap_or(0));
        let (total_old, total_new) = (totals.next().unwrap_or(0), totals.next().unwrap_or(0));
        let only = |here: &str, there: &str| self.log_of(&[here, &format!("^{there}")], 0, MOST);
        Ok(Comparison {
            only_old: only(&old, &new)?,
            total_old,
            only_new: only(&new, &old)?,
            total_new,
            old,
            new: Some(new),
            files,
        })
    }

    fn commit_of(&self, revision: &str) -> Result<String, GitError> {
        let commit = format!("{revision}^{{commit}}");
        let hash = self.run(["rev-parse", "--verify", "--end-of-options", &commit])?;
        // Old versions of Git write the option too.
        let text = String::from_utf8_lossy(&hash);
        Ok(text.lines().last().unwrap_or_default().trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DiffSource, FileDiff, testing::Sandbox};
    use super::*;

    fn titles(commits: &[Commit]) -> Vec<&str> {
        commits.iter().map(|it| it.subject.as_str()).collect()
    }

    fn names(files: &[Change]) -> Vec<(&str, ChangeKind)> {
        files.iter().map(|it| (it.path.to_str().unwrap(), it.kind)).collect()
    }

    fn two_branches() -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Início");
        sandbox.git(&["switch", "-q", "-c", "x"]);
        sandbox.commit("b.txt", "um\n", "B");
        // It has nothing to do with the two.
        sandbox.git(&["switch", "-q", "-c", "y"]);
        sandbox.commit("y.txt", "um\n", "Y");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "dois\n", "A");
        sandbox.commit("a.txt", "três\n", "A de novo");
        sandbox
    }

    #[test]
    fn tells_what_only_one_side_has() {
        let sandbox = two_branches();
        let both = sandbox.repository.compare("main", Some("refs/heads/x")).unwrap();
        assert_eq!((both.total_old, both.total_new), (2, 1));
        assert_eq!(titles(&both.only_old), ["A de novo", "A"]);
        assert_eq!(titles(&both.only_new), ["B"]);
        let files = [("a.txt", ChangeKind::Modified), ("b.txt", ChangeKind::Added)];
        assert_eq!(names(&both.files), files);
        // The other way around, what came is what leaves.
        let back = sandbox.repository.compare("x", Some("main")).unwrap();
        assert_eq!(back.files[1].kind, ChangeKind::Deleted);
        assert_eq!((back.total_old, back.total_new), (1, 2));
        let same = sandbox.repository.compare("x", Some("x")).unwrap();
        assert_eq!((same.total_old, same.total_new, same.files.len()), (0, 0, 0));
        assert!(sandbox.repository.compare("nada", Some("x")).is_err());
    }

    #[test]
    fn shows_a_file_of_the_two_sides() {
        let sandbox = two_branches();
        let both = sandbox.repository.compare("x", Some("main")).unwrap();
        let source = |change: &Change| DiffSource::Between {
            old: both.old.clone(),
            new: both.new.clone(),
            change: change.clone(),
        };
        let diff = |change| sandbox.repository.file_diff(&source(change), false).unwrap();
        let FileDiff::Lines(patch) = diff(&both.files[0]) else { panic!("no lines") };
        assert!(patch.contains("-um\n+três\n"), "{patch}");
        let FileDiff::Lines(patch) = diff(&both.files[1]) else { panic!("no lines") };
        assert!(patch.contains("-um\n"), "{patch}");
    }

    #[test]
    fn compares_with_the_files_as_they_are_now() {
        let sandbox = two_branches();
        sandbox.write("a.txt", "quatro\n");
        sandbox.write("nova/c.txt", "novo\n");
        let now = sandbox.repository.compare("x", None).unwrap();
        let files = [
            ("a.txt", ChangeKind::Modified),
            ("b.txt", ChangeKind::Deleted),
            ("nova/c.txt", ChangeKind::Untracked),
        ];
        assert_eq!(names(&now.files), files);
        assert_eq!(now.new, None);
        for (change, expected) in now.files.iter().zip(["-um\n+quatro\n", "-um\n", "+novo\n"]) {
            let source =
                DiffSource::Between { old: now.old.clone(), new: None, change: change.clone() };
            match sandbox.repository.file_diff(&source, false).unwrap() {
                FileDiff::Lines(patch) => assert!(patch.contains(expected), "{patch}"),
                other => panic!("{other:?}"),
            }
        }
    }
}
