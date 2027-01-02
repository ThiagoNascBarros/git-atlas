//! Where a reference has been, that is what brings back a commit that no branch has any more.

use std::collections::HashSet;

use jiff::Timestamp;

use super::{GitError, Repository};

/// What moved the reference. The names and the subjects are as Git wrote them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The first one of the repository.
    First(String),
    Commit(String),
    Amend(String),
    /// Something else came in: with a commit that joins the two or, if `forward`, without it.
    Merge {
        what: String,
        forward: bool,
    },
    Switch {
        from: String,
        to: String,
    },
    Reset(String),
    Pull {
        forward: bool,
    },
    Fetch,
    Push,
    RebaseStart(String),
    /// A commit that a rebase made again.
    Rebase(String),
    /// Nothing is known about what it ended on, if it has no name.
    RebaseEnd(String),
    CherryPick(String),
    Revert(String),
    /// The branch was born, from here.
    Create(String),
    Rename(String),
    Clone(String),
    /// The way back, or forward again, of this app.
    Undo,
    Other(String),
}

/// One place where the reference was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflogEntry {
    pub hash: String,
    /// When it got there.
    pub time: Timestamp,
    pub step: Step,
    /// Nothing has this commit but the reflog, and Git deletes it some day.
    pub is_lost: bool,
}

/// What the engine writes when it takes a reference back, or forward again.
pub(in crate::vcs) const UNDO: &str = "gitatlas: volta";

impl Repository {
    /// Where this reference has been, from now to the oldest. The commits that Git deleted are not
    /// there any more.
    pub fn reflog(&self, reference: &str) -> Result<Vec<ReflogEntry>, GitError> {
        // Before the first commit there is no place to have been.
        if reference == "HEAD" && self.head()?.is_none() {
            return Ok(Vec::new());
        }
        let format = "--format=%H%x1f%gd%x1f%gs";
        // The date of the move only comes inside the name of the entry.
        let output = self.run(["log", "-g", "-z", "--date=raw", format, reference, "--"])?;
        let output = String::from_utf8_lossy(&output);
        let mut entries: Vec<_> = output.split('\0').filter_map(read_entry).collect();
        let lost = self.lost(&entries)?;
        for entry in &mut entries {
            entry.is_lost = lost.contains(&entry.hash);
        }
        Ok(entries)
    }

    /// The commits that no reference has.
    fn lost(&self, entries: &[ReflogEntry]) -> Result<HashSet<String>, GitError> {
        let hashes: HashSet<_> = entries.iter().map(|entry| entry.hash.as_str()).collect();
        if hashes.is_empty() {
            return Ok(HashSet::new());
        }
        let mut input = hashes.into_iter().collect::<Vec<_>>().join("\n");
        input.push('\n');
        let mut command = self.reader();
        command.args(["rev-list", "--stdin", "--not", "--all", "HEAD"]);
        let output = self.finish(command, input.as_bytes())?;
        Ok(String::from_utf8_lossy(&output).lines().map(str::to_owned).collect())
    }
}

/// `main@{1798506660 -0300}`, between the hash and what happened.
fn read_entry(record: &str) -> Option<ReflogEntry> {
    let mut fields = record.splitn(3, '\u{1f}');
    let hash = fields.next().filter(|hash| !hash.is_empty())?.to_owned();
    let (_, date) = fields.next()?.rsplit_once("@{")?;
    let seconds = date.split([' ', '}']).next()?.parse().ok()?;
    let time = Timestamp::from_second(seconds).ok()?;
    Some(ReflogEntry { hash, time, step: read_step(fields.next()?), is_lost: false })
}

fn read_step(message: &str) -> Step {
    parse_step(message).unwrap_or_else(|| Step::Other(message.to_owned()))
}

/// Git writes these in English in any language.
fn parse_step(message: &str) -> Option<Step> {
    match message {
        UNDO => return Some(Step::Undo),
        "update by push" => return Some(Step::Push),
        _ => {}
    }
    let (action, about) = message.split_once(": ")?;
    let (verb, rest) = action.split_once(' ').unwrap_or((action, ""));
    let stage = action.rsplit_once('(').and_then(|(_, stage)| stage.strip_suffix(')'));
    let owned = str::to_owned;
    let forward = about.eq_ignore_ascii_case("fast-forward");
    let branch = |name: &str| owned(name.strip_prefix("refs/heads/").unwrap_or(name));
    Some(match (verb, stage) {
        ("commit", None) => Step::Commit(owned(about)),
        ("commit", Some("initial")) => Step::First(owned(about)),
        ("commit", Some("amend")) => Step::Amend(owned(about)),
        ("commit", Some("merge")) => Step::Merge { what: owned(about), forward: false },
        ("merge", _) => Step::Merge { what: short(rest), forward },
        ("checkout", _) => {
            // No name has a space.
            let (from, to) = about.strip_prefix("moving from ")?.split_once(" to ")?;
            Step::Switch { from: short(from), to: short(to) }
        }
        ("reset", _) => Step::Reset(short(about.strip_prefix("moving to ")?)),
        ("rebase" | "pull", Some("start")) => {
            Step::RebaseStart(short(about.strip_prefix("checkout ")?))
        }
        ("rebase" | "pull", Some("finish")) => {
            let name = about.strip_prefix("returning to ").or(about.split(" onto ").next())?;
            Step::RebaseEnd(branch(name))
        }
        ("rebase" | "pull", Some(_)) => Step::Rebase(owned(about)),
        ("pull", None) => Step::Pull { forward },
        ("fetch", _) => Step::Fetch,
        ("cherry-pick", _) => Step::CherryPick(owned(about)),
        ("revert", _) => Step::Revert(owned(about)),
        ("branch", _) => Step::Create(short(about.strip_prefix("Created from ")?)),
        ("Branch", _) => {
            Step::Rename(branch(about.strip_prefix("renamed ")?.split_once(" to ")?.1))
        }
        ("clone", _) => Step::Clone(owned(about.strip_prefix("from ")?)),
        _ => return None,
    })
}

/// A whole hash says no more than its start.
fn short(name: &str) -> String {
    let is_hash = matches!(name.len(), 40 | 64) && name.bytes().all(|it| it.is_ascii_hexdigit());
    if is_hash { name[..7].to_owned() } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Sandbox;
    use super::*;

    fn text(text: &str) -> String {
        text.to_owned()
    }

    #[test]
    fn tells_what_moved_the_reference() {
        let hash = "09743c64d07289736a6b2c7cd39be96eec4ab1df";
        let cases = [
            ("commit (initial): Um", Step::First(text("Um"))),
            ("commit: Dois: melhor", Step::Commit(text("Dois: melhor"))),
            ("commit (amend): Dois", Step::Amend(text("Dois"))),
            ("commit (merge): Junta x", Step::Merge { what: text("Junta x"), forward: false }),
            ("merge x: Fast-forward", Step::Merge { what: text("x"), forward: true }),
            (
                "merge x: Merge made by the 'ort' strategy.",
                Step::Merge { what: text("x"), forward: false },
            ),
            (
                "checkout: moving from main to feature/x",
                Step::Switch { from: text("main"), to: text("feature/x") },
            ),
            (
                &format!("checkout: moving from {hash} to main"),
                Step::Switch { from: text("09743c6"), to: text("main") },
            ),
            ("reset: moving to HEAD~2", Step::Reset(text("HEAD~2"))),
            (&format!("reset: moving to {hash}"), Step::Reset(text("09743c6"))),
            ("pull: Fast-forward", Step::Pull { forward: true }),
            ("pull -q origin main: Fast-forward", Step::Pull { forward: true }),
            ("pull: Merge made by the 'ort' strategy.", Step::Pull { forward: false }),
            ("fetch origin: fast-forward", Step::Fetch),
            ("fetch: forced-update", Step::Fetch),
            ("update by push", Step::Push),
            ("rebase (start): checkout main", Step::RebaseStart(text("main"))),
            ("pull --rebase (start): checkout main", Step::RebaseStart(text("main"))),
            ("rebase (pick): Três", Step::Rebase(text("Três"))),
            ("rebase -i (squash): Três", Step::Rebase(text("Três"))),
            ("rebase (finish): returning to refs/heads/x/y", Step::RebaseEnd(text("x/y"))),
            (&format!("rebase (finish): refs/heads/x onto {hash}"), Step::RebaseEnd(text("x"))),
            ("cherry-pick: Três", Step::CherryPick(text("Três"))),
            ("revert: Revert \"Três\"", Step::Revert(text("Revert \"Três\""))),
            ("branch: Created from main", Step::Create(text("main"))),
            ("Branch: renamed refs/heads/x to refs/heads/y", Step::Rename(text("y"))),
            ("clone: from https://example.com/x", Step::Clone(text("https://example.com/x"))),
            (UNDO, Step::Undo),
            ("", Step::Other(text(""))),
            ("am: Remendo", Step::Other(text("am: Remendo"))),
            ("checkout: outra coisa", Step::Other(text("checkout: outra coisa"))),
        ];
        for (message, step) in cases {
            assert_eq!(read_step(message), step, "{message}");
        }
    }

    #[test]
    fn has_what_no_branch_has_any_more() {
        let sandbox = Sandbox::new();
        let first = sandbox.commit_hash("a.txt", "um\n", "Um");
        let lost = sandbox.commit_hash("a.txt", "dois\n", "Dois");
        sandbox.git(&["reset", "-q", "--hard", "HEAD~1"]);
        let entries = sandbox.repository.reflog("HEAD").unwrap();
        let steps: Vec<_> = entries.iter().map(|it| (&it.step, &it.hash, it.is_lost)).collect();
        assert_eq!(
            steps,
            [
                (&Step::Reset(text("HEAD~1")), &first, false),
                (&Step::Commit(text("Dois")), &lost, true),
                (&Step::First(text("Um")), &first, false),
            ]
        );
        let age = Timestamp::now().as_second() - entries[0].time.as_second();
        assert!((0..60).contains(&age), "{age}");
        // Anything that has it is enough: a branch, a tag or what is checked out.
        for (kind, delete) in [("branch", "-D"), ("tag", "-d")] {
            sandbox.git(&[kind, "volta", &lost]);
            assert!(sandbox.repository.reflog("HEAD").unwrap().iter().all(|it| !it.is_lost));
            sandbox.git(&[kind, delete, "volta"]);
        }
        sandbox.git(&["switch", "-q", "--detach", &lost]);
        assert!(sandbox.repository.reflog("HEAD").unwrap().iter().all(|it| !it.is_lost));
    }

    #[test]
    fn each_reference_has_its_own() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["switch", "-qc", "x"]);
        sandbox.commit("b.txt", "um\n", "Em x");
        let steps = |name: &str| {
            let entries = sandbox.repository.reflog(name).unwrap();
            entries.into_iter().map(|it| it.step).collect::<Vec<_>>()
        };
        assert_eq!(steps("refs/heads/main"), [Step::First(text("Um"))]);
        assert_eq!(steps("refs/heads/x"), [Step::Commit(text("Em x")), Step::Create(text("HEAD"))]);
        // A file with the same name is not what was asked for.
        sandbox.write("refs/heads/x", "um\n");
        assert_eq!(steps("refs/heads/x").len(), 2);
    }

    #[test]
    fn may_have_nothing_to_tell() {
        let sandbox = Sandbox::new();
        assert_eq!(sandbox.repository.reflog("HEAD").unwrap(), []);
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["-c", "core.logAllRefUpdates=false", "branch", "x"]);
        assert_eq!(sandbox.repository.reflog("refs/heads/x").unwrap(), []);
        assert!(sandbox.repository.reflog("refs/heads/sumiu").is_err());
    }
}
