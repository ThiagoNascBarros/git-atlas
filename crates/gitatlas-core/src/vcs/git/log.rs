//! The history: pages of commits with their parents, and where each one is in the graph.

use jiff::Timestamp;

use super::{Commit, GitError, Graph, GraphRow, Repository};

/// Commits in the order they are shown, each with its row of the graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryPage {
    pub commits: Vec<Commit>,
    pub rows: Vec<GraphRow>,
}

/// Reads the history page after page, from the newest commit to the oldest one.
#[derive(Debug, Clone)]
pub struct HistoryReader {
    repository: Repository,
    /// What is checked out, which may be outside every branch.
    head: Option<String>,
    graph: Graph,
    read: usize,
    is_complete: bool,
}

impl HistoryReader {
    pub fn new(repository: Repository, head: Option<String>) -> Self {
        Self { repository, head, graph: Graph::default(), read: 0, is_complete: false }
    }

    /// The row of the changes that no commit has yet. Only before the first page.
    pub fn local_changes(&mut self) -> GraphRow {
        let parents: Vec<_> = self.head.iter().cloned().collect();
        self.graph.push("", &parents)
    }

    /// There is nothing left to read.
    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    pub fn next(&mut self, limit: usize) -> Result<HistoryPage, GitError> {
        let commits = self.repository.log(self.head.as_deref(), self.read, limit)?;
        self.read += commits.len();
        self.is_complete = commits.len() < limit;
        let rows = commits.iter().map(|it| self.graph.push(&it.hash, &it.parents)).collect();
        Ok(HistoryPage { commits, rows })
    }
}

impl Repository {
    /// Commits of every branch, here and on the servers, of every tag and of `head`. The newest come
    /// first, but never before the ones that came from them.
    pub fn log(
        &self,
        head: Option<&str>,
        skip: usize,
        limit: usize,
    ) -> Result<Vec<Commit>, GitError> {
        let (skip, limit) = (format!("--skip={skip}"), format!("--max-count={limit}"));
        let format = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s";
        let mut arguments = vec!["log", "--date-order", "-z", &skip, &limit, format];
        // Not `--all`, which would bring the stashes too.
        arguments.extend(["--branches", "--remotes", "--tags"]);
        arguments.extend(head);
        arguments.push("--");
        let output = self.run(arguments)?;
        let text = String::from_utf8_lossy(&output);
        Ok(text.split('\0').filter_map(parse).collect())
    }
}

fn parse(record: &str) -> Option<Commit> {
    let mut fields = record.splitn(6, '\u{1f}');
    let hash = fields.next().filter(|hash| !hash.is_empty())?.to_owned();
    let parents = fields.next()?.split_whitespace().map(str::to_owned).collect();
    let (author, email) = (fields.next()?.to_owned(), fields.next()?.to_owned());
    let time = Timestamp::from_second(fields.next()?.parse().ok()?).ok()?;
    Some(Commit { hash, parents, author, email, time, subject: fields.next()?.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::super::testing::Sandbox;
    use super::*;

    fn subjects(commits: &[Commit]) -> Vec<&str> {
        commits.iter().map(|commit| commit.subject.as_str()).collect()
    }

    /// `main` and `x`, merged, and a branch that nobody merged.
    fn sandbox() -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Início");
        sandbox.git(&["switch", "-q", "-c", "x"]);
        sandbox.commit("b.txt", "um\n", "Frete");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "dois\n", "Principal");
        sandbox.git(&["merge", "-q", "--no-ff", "-m", "Junta", "x"]);
        sandbox.git(&["switch", "-q", "-c", "solta"]);
        sandbox.commit("c.txt", "um\n", "Solta");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox
    }

    #[test]
    fn pages_go_on_from_each_other() {
        let sandbox = sandbox();
        let head = sandbox.repository.head().unwrap();
        let mut whole = HistoryReader::new(sandbox.repository.clone(), head.clone());
        let all = whole.next(10).unwrap();
        assert!(whole.is_complete());
        assert_eq!(all.commits.len(), 5);
        assert_eq!(subjects(&all.commits)[..2], ["Solta", "Junta"]);
        assert_eq!(all.commits[1].parents.len(), 2);
        assert_eq!(all.commits[1].email, "ana@example.com");

        let mut reader = HistoryReader::new(sandbox.repository.clone(), head);
        let (mut commits, mut rows) = (Vec::new(), Vec::new());
        while !reader.is_complete() {
            let page = reader.next(2).unwrap();
            commits.extend(page.commits);
            rows.extend(page.rows);
        }
        assert_eq!(HistoryPage { commits, rows }, all);
    }

    #[test]
    fn stashes_are_not_commits_but_a_loose_head_is() {
        let sandbox = sandbox();
        sandbox.write("a.txt", "guardado\n");
        sandbox.git(&["stash", "-q"]);
        sandbox.git(&["switch", "-q", "--detach"]);
        sandbox.commit("d.txt", "um\n", "Sem branch");
        let head = sandbox.repository.head().unwrap();
        let commits = sandbox.repository.log(head.as_deref(), 0, 20).unwrap();
        assert_eq!(commits.len(), 6);
        assert!(subjects(&commits).contains(&"Sem branch"));
    }

    #[test]
    fn a_repository_without_commits_has_an_empty_history() {
        let sandbox = Sandbox::new();
        assert_eq!(sandbox.repository.head().unwrap(), None);
        assert!(sandbox.repository.log(None, 0, 10).unwrap().is_empty());
    }

    #[test]
    fn local_changes_come_from_what_is_checked_out() {
        let sandbox = sandbox();
        let head = sandbox.repository.head().unwrap();
        let mut reader = HistoryReader::new(sandbox.repository.clone(), head.clone());
        let local = reader.local_changes();
        let page = reader.next(10).unwrap();
        let at = page.commits.iter().position(|it| Some(&it.hash) == head.as_ref()).unwrap();
        assert_eq!((local.column, local.color), (page.rows[at].column, page.rows[at].color));
    }
}
