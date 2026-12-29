//! What Git left halfway: a merge, a rebase and the like, no matter who started it.

use std::{fs, path::Path};

use super::{GitError, Repository};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    Merge,
    /// At which commit it stopped, starting at 1.
    Rebase {
        step: usize,
        total: usize,
    },
    CherryPick,
    Revert,
}

impl OperationKind {
    /// The command of Git, which is also how people call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase { .. } => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }

    /// It goes commit by commit, so one of them can be left out.
    pub fn has_steps(self) -> bool {
        self != Self::Merge
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub kind: OperationKind,
    /// The branch being rebased, which is not checked out meanwhile.
    pub branch: Option<String>,
    /// What comes in: a branch in a merge, and the title of a commit in the others.
    pub about: Option<String>,
    /// What Git suggests for the commit.
    pub message: Option<String>,
    /// It stopped because someone asked it to, and not for a conflict.
    pub is_paused: bool,
    /// The same from the start to the end, to tell it from another one.
    pub(crate) origin: String,
}

fn read(folder: &Path, name: &str) -> Option<String> {
    Some(fs::read_to_string(folder.join(name)).ok()?.trim().to_owned())
}

/// Without the lines that Git only writes to help.
fn message(folder: &Path, name: &str) -> Option<String> {
    let text = read(folder, name)?;
    let lines: Vec<_> = text.lines().filter(|line| !line.starts_with('#')).collect();
    Some(lines.join("\n").trim().to_owned()).filter(|text| !text.is_empty())
}

/// What is between the first quotes of the title.
fn quoted(message: &str, quote: char, end: char) -> Option<String> {
    let title = message.lines().next()?;
    let (_, rest) = title.split_once(quote)?;
    let (name, _) = rest.rsplit_once(end)?;
    (!name.is_empty()).then(|| name.to_owned())
}

fn find_rebase(folder: &Path) -> Option<Operation> {
    let number = |folder: &Path, name| read(folder, name)?.parse().ok();
    for (name, step, total, text) in [
        ("rebase-merge", "msgnum", "end", "message"),
        ("rebase-apply", "next", "last", "final-commit"),
    ] {
        let folder = folder.join(name);
        if !folder.is_dir() {
            continue;
        }
        let step = number(&folder, step).unwrap_or(1);
        let kind = OperationKind::Rebase { step, total: number(&folder, total).unwrap_or(step) };
        let branch = read(&folder, "head-name").filter(|name| name != "detached HEAD");
        let message = message(&folder, text);
        // A commit that goes inside of another one and has conflicts also corrects the last one.
        let is_joining = read(&folder, "current-fixups").is_some_and(|it| !it.is_empty());
        let is_asked = folder.join("amend").exists() && !is_joining;
        // Without a commit, it stopped between two of them.
        let is_paused = name == "rebase-merge" && (is_asked || message.is_none());
        let origin = ["orig-head", "onto"].map(|it| read(&folder, it).unwrap_or_default());
        return Some(Operation {
            kind,
            branch: branch.map(|it| it.trim_start_matches("refs/heads/").to_owned()),
            about: message.as_ref().and_then(|it| Some(it.lines().next()?.to_owned())),
            message: message.filter(|_| !is_paused),
            is_paused,
            origin: format!("rebase {}", origin.join(" ")),
        });
    }
    None
}

/// Several commits to pick or to revert, one after the other.
fn find_sequence(folder: &Path) -> Option<OperationKind> {
    match read(folder, "sequencer/todo")?.split_whitespace().next()? {
        "pick" => Some(OperationKind::CherryPick),
        "revert" => Some(OperationKind::Revert),
        _ => None,
    }
}

/// What is going on according to the files in the folder of Git.
fn find(folder: &Path) -> Option<Operation> {
    // A rebase stops with the files of a cherry-pick, so it comes first.
    if let Some(rebase) = find_rebase(folder) {
        return Some(rebase);
    }
    let kinds = [
        ("MERGE_HEAD", OperationKind::Merge),
        ("CHERRY_PICK_HEAD", OperationKind::CherryPick),
        ("REVERT_HEAD", OperationKind::Revert),
    ];
    let found = kinds.into_iter().find_map(|(name, kind)| Some((read(folder, name)?, kind)));
    let sequence = read(folder, "sequencer/head").map(|head| format!("sequence {head}"));
    let Some((head, kind)) = found else {
        // The commit where it stopped was already made, and there are others to go.
        return Some(Operation {
            kind: find_sequence(folder)?,
            branch: None,
            about: None,
            message: None,
            is_paused: true,
            origin: sequence.unwrap_or_default(),
        });
    };
    let message = message(folder, "MERGE_MSG");
    let title = message.as_ref().and_then(|it| Some(it.lines().next()?.to_owned()));
    let name = message.as_deref().and_then(|text| match kind {
        // `Merge branch 'a'`, and also for a commit or a tag.
        OperationKind::Merge => {
            let name = quoted(text, '\'', '\'')?;
            Some(name.split("', '").next()?.split("' ").next()?.to_owned())
        }
        // `Revert "title"`.
        OperationKind::Revert => quoted(text, '"', '"'),
        _ => None,
    });
    let origin = sequence.filter(|_| kind != OperationKind::Merge);
    Some(Operation {
        kind,
        branch: None,
        about: name.or(title),
        message,
        is_paused: false,
        origin: origin.unwrap_or_else(|| format!("{} {head}", kind.name())),
    })
}

impl Repository {
    pub(crate) fn operation(&self) -> Result<Option<Operation>, GitError> {
        let folder = self.run(["rev-parse", "--absolute-git-dir"])?;
        Ok(find(Path::new(String::from_utf8_lossy(&folder).trim_end_matches('\n'))))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};

    /// `main` and `x` changed the same line, `x` in two commits.
    fn apart() -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "base\n", "Base");
        sandbox.git(&["switch", "-q", "-c", "x"]);
        sandbox.commit("a.txt", "deles\n", "Deles: um");
        sandbox.commit("a.txt", "deles 2\n", "Deles: dois");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "nosso\n", "Nosso");
        sandbox
    }

    fn operation(sandbox: &Sandbox) -> Operation {
        sandbox.repository.status().unwrap().operation.unwrap()
    }

    #[test]
    fn tells_what_a_merge_brings() {
        let sandbox = apart();
        sandbox.git_stops(&["merge", "x"]);
        let it = operation(&sandbox);
        assert_eq!((it.kind, it.about.as_deref()), (OperationKind::Merge, Some("x")));
        assert_eq!(it.message.as_deref(), Some("Merge branch 'x'"));
        assert!(!it.is_paused);
        sandbox.git(&["merge", "--abort"]);
        sandbox.git_stops(&["merge", "-m", "Junta tudo", "x"]);
        assert_eq!(operation(&sandbox).about.as_deref(), Some("Junta tudo"));
    }

    #[test]
    fn tells_the_step_of_a_rebase() {
        let sandbox = apart();
        sandbox.git(&["switch", "-q", "x"]);
        sandbox.git_stops(&["rebase", "main"]);
        let it = operation(&sandbox);
        assert_eq!(it.kind, OperationKind::Rebase { step: 1, total: 2 });
        assert_eq!(it.branch.as_deref(), Some("x"));
        assert_eq!(it.about.as_deref(), Some("Deles: um"));
        assert_eq!(it.message.as_deref(), Some("Deles: um"));
        assert!(!it.is_paused);
    }

    #[test]
    fn a_rebase_can_stop_because_someone_asked() {
        let sandbox = apart();
        let editor = "sequence.editor=sed -i -e s/^pick/edit/";
        sandbox.git(&["-c", editor, "rebase", "-q", "-i", "--root"]);
        let it = operation(&sandbox);
        assert!(it.is_paused);
        assert_eq!((it.about.as_deref(), it.message), (Some("Base"), None));
    }

    #[test]
    fn picks_and_reverts_go_on_after_a_commit() {
        let sandbox = apart();
        sandbox.git_stops(&["cherry-pick", "x~1", "x"]);
        let it = operation(&sandbox);
        assert_eq!((it.kind, it.about.as_deref()), (OperationKind::CherryPick, Some("Deles: um")));
        sandbox.write("a.txt", "os dois\n");
        sandbox.git(&["commit", "-qam", "Os dois"]);
        let next = operation(&sandbox);
        assert!(next.is_paused);
        assert_eq!(next.origin, it.origin);
        // Git leaves the new commit there.
        sandbox.git(&["cherry-pick", "--abort"]);
        sandbox.git_stops(&["revert", "--no-edit", "HEAD~1"]);
        let it = operation(&sandbox);
        assert_eq!((it.kind, it.about.as_deref()), (OperationKind::Revert, Some("Nosso")));
    }
}
