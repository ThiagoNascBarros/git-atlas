//! What it takes to make some commits again where they are, with the ones after them.

use std::collections::HashSet;

use super::{Block, Change, Commit, DiffSource, FileDiff, GitError, Message, Repository, blocks};

/// Lines of a piece that did not change, for who looks to know where it is.
const AROUND: usize = 3;

/// One commit, or several of them, one right after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemakePlan {
    /// What is checked out.
    pub tip: String,
    /// The newest comes first.
    pub commits: Vec<Commit>,
    /// The message of each one, in the same order.
    pub messages: Vec<Message>,
    /// How many come after them, and are made again with the same content.
    pub after: usize,
    /// How many of all of these a server has, as far as this computer knows.
    pub sent: usize,
}

/// A commit to be divided in two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDraft {
    pub plan: RemakePlan,
    pub files: Vec<Change>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    Same,
    Old,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceLine {
    pub kind: PieceKind,
    /// On its own side; for one that did not change, on the new one.
    pub number: usize,
    pub text: String,
}

/// Lines that changed together, with some around them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub block: Block,
    pub lines: Vec<PieceLine>,
}

/// What a commit did to a file, in pieces that can go to different commits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pieces {
    /// Where they come from, to be sure later that it is still the same.
    pub patch: String,
    /// Empty when the file can only go whole.
    pub pieces: Vec<Piece>,
}

/// Divides the patch of one file. No line is in two pieces.
fn pieces(patch: &str) -> Vec<Piece> {
    let blocks = blocks(patch);
    let hunks = patch.lines().skip_while(|line| !line.starts_with("@@ "));
    let mut starts = blocks.iter();
    let mut next = starts.next();
    let mut result: Vec<Piece> = Vec::new();
    let mut waiting: Vec<PieceLine> = Vec::new();
    // How many lines without changes the last piece still gets.
    let mut room = 0;
    let (mut old, mut new) = (0, 0);
    for line in hunks {
        if let Some(header) = line.strip_prefix("@@ -") {
            let mut sides = header.split(' ').map(|side| {
                let start = side.trim_start_matches('+').split(',').next();
                start.and_then(|it| it.parse::<usize>().ok()).unwrap_or(1).max(1)
            });
            (old, new) = (sides.next().unwrap_or(1), sides.next().unwrap_or(1));
            waiting.clear();
            room = 0;
            continue;
        }
        let text = || line.get(1..).unwrap_or_default().to_owned();
        let (kind, number) = match line.as_bytes().first() {
            Some(b'-') => (PieceKind::Old, old),
            Some(b'+') => (PieceKind::New, new),
            Some(b'\\') => continue,
            _ => (PieceKind::Same, new),
        };
        let found = PieceLine { kind, number, text: text() };
        if kind == PieceKind::Same {
            match result.last_mut().filter(|_| room > 0) {
                Some(piece) => {
                    piece.lines.push(found);
                    room -= 1;
                }
                None => {
                    if waiting.len() == AROUND {
                        waiting.remove(0);
                    }
                    waiting.push(found);
                }
            }
        } else {
            if let Some(block) = next.filter(|it| it.old.start == old && it.new.start == new) {
                let lines = std::mem::take(&mut waiting);
                result.push(Piece { block: block.clone(), lines });
                next = starts.next();
            }
            if let Some(piece) = result.last_mut() {
                piece.lines.push(found);
            }
            room = AROUND;
        }
        old += usize::from(kind != PieceKind::New);
        new += usize::from(kind != PieceKind::Old);
    }
    result
}

impl Repository {
    /// The hash of each of these commits, one per line, and what Git keeps of it.
    pub(crate) fn commit_contents(
        &self,
        commits: &[u8],
    ) -> Result<Vec<(String, Vec<u8>)>, GitError> {
        let mut command = self.command();
        command.args(["cat-file", "--batch"]);
        let output = self.finish(command, commits)?;
        let mut rest = output.as_slice();
        let mut contents = Vec::new();
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            // `hash SP type SP size`, or the reason for not having it.
            let about = String::from_utf8_lossy(&rest[..end]);
            let fields: Vec<_> = about.split(' ').collect();
            let size = match fields[..] {
                [_, "commit", size] => size.parse::<usize>().ok(),
                _ => None,
            };
            let content = size.and_then(|size| rest.get(end + 1..end + 1 + size));
            let Some(content) = content else {
                return Err(GitError::Unexpected(about.into_owned()));
            };
            contents.push((fields[0].to_owned(), content.to_vec()));
            // There is one more line break after it.
            rest = rest.get(end + 2 + content.len()..).unwrap_or_default();
        }
        Ok(contents)
    }

    /// These commits, in any order. They have to be in what is checked out, one right after the
    /// other.
    pub fn remake_plan(&self, commits: &[String]) -> Result<RemakePlan, GitError> {
        if self.operation()?.is_some() || !self.run(["ls-files", "--unmerged"])?.is_empty() {
            return Err(GitError::OperationLeft);
        }
        let mut waiting =
            commits.iter().map(|it| self.commit_at(it)).collect::<Result<Vec<_>, _>>()?;
        // The newest is the one that is not the parent of another.
        let is_parent =
            |commit: &Commit| waiting.iter().any(|it| it.parents.contains(&commit.hash));
        let newest = waiting.iter().position(|it| !is_parent(it));
        let mut chosen = vec![waiting.swap_remove(newest.ok_or(GitError::NotTogether)?)];
        while let Some(last) = chosen.last().filter(|_| !waiting.is_empty()) {
            let [parent] = last.parents.as_slice() else { return Err(GitError::NotTogether) };
            let next = waiting.iter().position(|it| it.hash == *parent);
            chosen.push(waiting.swap_remove(next.ok_or(GitError::NotTogether)?));
        }
        let (newest, oldest) = (&chosen[0], &chosen[chosen.len() - 1]);
        if self.run(["merge-base", "--is-ancestor", &newest.hash, "HEAD"]).is_err() {
            return Err(GitError::NotInBranch(newest.short_hash().to_owned()));
        }
        let list = |arguments: &[&str]| {
            let output = self.run([&["rev-list"], arguments].concat())?;
            let hashes = String::from_utf8_lossy(&output).lines().map(str::to_owned).collect();
            Ok::<HashSet<String>, GitError>(hashes)
        };
        let after = list(&["--ancestry-path", &format!("{}..HEAD", newest.hash), "--"])?;
        let unsent = list(&[&format!("{}..HEAD", oldest.hash), "--not", "--remotes", "--"])?;
        // When a server has it, it has all that came before too.
        let first = list(&["--max-count=1", &oldest.hash, "--not", "--remotes", "--"])?;
        let is_sent = |hash: &&String| !unsent.contains(*hash) && !first.contains(*hash);
        let remade = after.iter().chain(chosen.iter().map(|it| &it.hash));
        let sent = remade.filter(is_sent).count();
        let messages = chosen
            .iter()
            .map(|it| {
                let text = self.run(["log", "--max-count=1", "--format=%B", &it.hash, "--"])?;
                Ok(Message::parse(&String::from_utf8_lossy(&text)))
            })
            .collect::<Result<_, GitError>>()?;
        Ok(RemakePlan {
            tip: self.commit_at("HEAD")?.hash,
            sent,
            commits: chosen,
            messages,
            after: after.len(),
        })
    }

    pub fn split_draft(&self, commit: &str) -> Result<SplitDraft, GitError> {
        let plan = self.remake_plan(&[commit.to_owned()])?;
        if plan.commits[0].parents.len() > 1 {
            return Err(GitError::MergeCommit);
        }
        let files = self.commit_details(&plan.commits[0].hash)?.files;
        Ok(SplitDraft { plan, files })
    }

    /// What a commit did to this file, piece by piece.
    pub fn pieces(&self, commit: &str, change: &Change) -> Result<Pieces, GitError> {
        let source = DiffSource::Commit { hash: commit.to_owned(), change: change.clone() };
        Ok(match self.file_diff(&source, false)? {
            FileDiff::Lines(patch) => Pieces { pieces: pieces(&patch), patch },
            _ => Pieces::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};
    use crate::vcs::git::ChangeKind;

    fn hashes(sandbox: &Sandbox) -> Vec<String> {
        sandbox.git(&["log", "--format=%H"]).lines().map(str::to_owned).collect()
    }

    #[test]
    fn the_commits_come_in_order_and_say_what_goes_along() {
        let sandbox = Sandbox::new();
        for at in ["um", "dois", "três", "quatro"] {
            sandbox.commit("a.txt", &format!("{at}\n"), &format!("{at}\n\nCorpo de {at}"));
        }
        let _server = sandbox.with_server();
        sandbox.commit("a.txt", "cinco\n", "cinco");
        let all = hashes(&sandbox);
        let plan = sandbox.repository.remake_plan(&[all[4].clone(), all[3].clone()]).unwrap();
        let titles: Vec<_> = plan.messages.iter().map(|it| &*it.title).collect();
        assert_eq!(titles, ["dois", "um"]);
        assert_eq!(plan.messages[1].body, "Corpo de um");
        assert_eq!((plan.after, plan.sent), (3, 4));
        assert_eq!(plan.tip, all[0]);
        let plan = sandbox.repository.remake_plan(&all[4..]).unwrap();
        assert_eq!((plan.after, plan.sent, plan.commits.len()), (4, 4, 1));
        let plan = sandbox.repository.remake_plan(&all[..1]).unwrap();
        assert_eq!((plan.after, plan.sent), (0, 0));
    }

    #[test]
    fn only_neighbours_of_this_branch() {
        let sandbox = Sandbox::new();
        for at in ["um", "dois", "três"] {
            sandbox.commit("a.txt", &format!("{at}\n"), at);
        }
        let all = hashes(&sandbox);
        let apart = sandbox.repository.remake_plan(&[all[0].clone(), all[2].clone()]);
        assert!(matches!(apart, Err(GitError::NotTogether)));
        sandbox.git(&["checkout", "-qb", "outra", &all[2]]);
        let away = sandbox.repository.remake_plan(&all[..1]);
        assert!(matches!(away, Err(GitError::NotInBranch(_))));
        sandbox.commit("a.txt", "outra\n", "Outra");
        sandbox.git_stops(&["merge", "main"]);
        let halfway = sandbox.repository.remake_plan(&all[2..]);
        assert!(matches!(halfway, Err(GitError::OperationLeft)));
    }

    #[test]
    fn a_merge_is_not_divided() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["checkout", "-qb", "outra"]);
        sandbox.commit("b.txt", "b\n", "Outra");
        sandbox.git(&["checkout", "-q", "main"]);
        sandbox.git(&["merge", "-q", "--no-ff", "-m", "Junta", "outra"]);
        let merge = sandbox.repository.split_draft("HEAD");
        assert!(matches!(merge, Err(GitError::MergeCommit)));
        assert_eq!(sandbox.repository.split_draft("HEAD^2").unwrap().files.len(), 1);
    }

    #[test]
    fn each_piece_has_its_lines_and_some_around() {
        let sandbox = Sandbox::new();
        let line = |at: usize| format!("linha {at}\n");
        let text: String = (1..=30).map(line).collect();
        sandbox.commit("a.txt", &text, "Início");
        let text = text.replace("linha 3\n", "três\n").replace("linha 5\n", "");
        sandbox.commit("a.txt", &text.replace("linha 25\n", "linha 25\nnova\n"), "Muda");
        let change = Change { path: "a.txt".into(), original: None, kind: ChangeKind::Modified };
        let Pieces { pieces, .. } = sandbox.repository.pieces("HEAD", &change).unwrap();
        let shown: Vec<Vec<_>> = pieces
            .iter()
            .map(|piece| {
                let line = |it: &PieceLine| {
                    let sign = match it.kind {
                        PieceKind::Same => ' ',
                        PieceKind::Old => '-',
                        PieceKind::New => '+',
                    };
                    format!("{}{sign}{}", it.number, it.text)
                };
                piece.lines.iter().map(line).collect()
            })
            .collect();
        assert_eq!(shown[0], ["1 linha 1", "2 linha 2", "3-linha 3", "3+três", "4 linha 4"]);
        assert_eq!(shown[1], ["5-linha 5", "5 linha 6", "6 linha 7", "7 linha 8"]);
        assert_eq!(shown[2][..4], ["22 linha 23", "23 linha 24", "24 linha 25", "25+nova"]);
        assert_eq!((shown[2].len(), shown.len()), (7, 3));
    }
}
