//! What a rebase would do, before doing it.

use std::collections::HashSet;

use super::{Commit, GitError, Repository};

/// A commit that is made again on top of another place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replayed {
    pub commit: Commit,
    /// A server has it, as far as this computer knows.
    pub is_sent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebasePlan {
    /// What is checked out. `None` outside a branch.
    pub branch: Option<String>,
    /// The newest comes first.
    pub commits: Vec<Replayed>,
    /// How many merges go away, with their commits in a line.
    pub merges: usize,
    /// How many files have changes that no commit has. The ones that Git does not know stay still.
    pub changed: usize,
    /// It already starts there.
    pub is_there: bool,
}

impl RebasePlan {
    pub fn sent(&self) -> usize {
        self.commits.iter().filter(|it| it.is_sent).count()
    }

    /// Everything would stay as it is.
    pub fn is_useless(&self) -> bool {
        self.is_there && self.merges == 0
    }
}

impl Repository {
    /// Takes what is checked out to the top of `onto`.
    pub fn rebase_plan(&self, onto: &str) -> Result<RebasePlan, GitError> {
        let status = self.status()?;
        if status.operation.is_some() || !status.conflicts.is_empty() {
            return Err(GitError::OperationLeft);
        }
        let lines = |arguments: &[&str]| {
            let output = self.run(arguments)?;
            let lines = String::from_utf8_lossy(&output).lines().map(str::to_owned).collect();
            Ok::<Vec<String>, GitError>(lines)
        };
        // Git leaves out the ones that have the same changes as one that is there.
        let sides = format!("{onto}...HEAD");
        let range = ["--cherry-pick", "--right-only", "--no-merges", "--topo-order", &sides];
        let commits = self.commits(&range)?;
        let (own, base) = (format!("{onto}..HEAD"), format!("HEAD..{onto}"));
        let unsent: HashSet<_> =
            lines(&["rev-list", &own, "--not", "--remotes", "--"])?.into_iter().collect();
        let is_sent = |commit: Commit| {
            let is_sent = !unsent.contains(&commit.hash);
            Replayed { commit, is_sent }
        };
        let known = |changes: &[super::Change]| {
            let known = changes.iter().filter(|it| it.kind != super::ChangeKind::Untracked);
            known.map(|it| it.path.clone()).collect::<HashSet<_>>()
        };
        let mut changed = known(&status.staged);
        changed.extend(known(&status.changes));
        Ok(RebasePlan {
            branch: status.branch,
            commits: commits.into_iter().map(is_sent).collect(),
            merges: lines(&["rev-list", "--merges", &own, "--"])?.len(),
            changed: changed.len(),
            is_there: lines(&["rev-list", "--max-count=1", &base, "--"])?.is_empty(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Sandbox;

    #[test]
    fn tells_what_would_be_made_again() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        let _server = sandbox.with_server();
        sandbox.git(&["switch", "-qc", "x"]);
        sandbox.commit("b.txt", "um\n", "Enviado");
        sandbox.git(&["push", "-q", "origin", "x"]);
        sandbox.commit("c.txt", "um\n", "Igual ao de main");
        sandbox.commit("d.txt", "um\n", "Novo");
        let plan = sandbox.repository.rebase_plan("main").unwrap();
        assert!(plan.is_there && plan.is_useless());
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.git(&["cherry-pick", "x~1"]);
        sandbox.git(&["commit", "-q", "--amend", "-m", "Outro nome"]);
        sandbox.git(&["switch", "-q", "x"]);
        sandbox.write("a.txt", "dois\n");
        sandbox.write("solto.txt", "um\n");
        let plan = sandbox.repository.rebase_plan("main").unwrap();
        assert_eq!(plan.branch.as_deref(), Some("x"));
        let commits: Vec<_> =
            plan.commits.iter().map(|it| (it.commit.subject.as_str(), it.is_sent)).collect();
        assert_eq!(commits, [("Novo", false), ("Enviado", true)]);
        assert_eq!((plan.sent(), plan.merges, plan.changed), (1, 0, 1));
        assert!(!plan.is_there);
    }

    #[test]
    fn a_merge_goes_away() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["branch", "base"]);
        sandbox.git(&["switch", "-qc", "x"]);
        sandbox.commit("b.txt", "um\n", "De x");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("c.txt", "um\n", "De main");
        sandbox.git(&["merge", "-q", "--no-edit", "x"]);
        let plan = sandbox.repository.rebase_plan("base").unwrap();
        assert_eq!((plan.commits.len(), plan.merges), (2, 1));
        assert!(plan.is_there && !plan.is_useless());
    }
}
