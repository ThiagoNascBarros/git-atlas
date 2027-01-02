//! What changed in one file, in the way that suits it: lines, images or only sizes.

use std::{ffi::OsString, fs, path::Path};

use super::{Change, ChangeKind, GitError, Repository, check, output};

/// Above this, only what is around each change is read.
const WHOLE_FILE: u64 = 1024 * 1024;
/// Above this nobody reads the differences, and showing them would stop the window.
const MOST_PATCH: usize = 4 * 1024 * 1024;
const MOST_FILE: u64 = 64 * 1024 * 1024;
const MOST_IMAGE: u64 = 32 * 1024 * 1024;

/// Which two versions of a file to compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffSource {
    /// What a commit did, against its first parent.
    Commit {
        hash: String,
        change: Change,
    },
    Unstaged(Change),
    Staged(Change),
    /// From one commit to another or, without it, to the files as they are now.
    Between {
        old: String,
        new: Option<String>,
        change: Change,
    },
}

impl DiffSource {
    pub fn change(&self) -> &Change {
        match self {
            Self::Commit { change, .. }
            | Self::Between { change, .. }
            | Self::Unstaged(change)
            | Self::Staged(change) => change,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDiff {
    /// In patch format, with at least one block of lines.
    Lines(String),
    /// Each side, when it exists.
    Image {
        old: Option<Vec<u8>>,
        new: Option<Vec<u8>>,
    },
    /// The size of each side, in bytes, when it exists.
    Binary {
        old: Option<u64>,
        new: Option<u64>,
    },
    TooLarge,
    /// The lines are the same, and only this changed.
    Only(OnlyChange),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlyChange {
    Name,
    Permissions,
    /// A file without a line came or left.
    Empty,
    /// What was asked to be ignored.
    Spaces,
    /// Another repository, inside this one.
    Repository,
    Nothing,
}

/// One side of a comparison.
pub(super) enum Side {
    None,
    /// In the repository: `commit:path` or `:path`.
    Object(OsString),
    /// In the folder.
    File,
}

impl Repository {
    pub fn file_diff(
        &self,
        source: &DiffSource,
        ignore_spaces: bool,
    ) -> Result<FileDiff, GitError> {
        let change = source.change();
        if change.path.as_os_str().to_string_lossy().ends_with('/') {
            return Ok(FileDiff::Only(OnlyChange::Repository));
        }
        let (old, new) = self.sides(source)?;
        let sizes = (self.size(&old, change), self.size(&new, change));
        let largest = sizes.0.max(sizes.1).unwrap_or(0);
        if is_image(&change.path) && largest <= MOST_IMAGE {
            return Ok(FileDiff::Image {
                old: self.content(&old, change)?,
                new: self.content(&new, change)?,
            });
        }
        if largest > MOST_FILE {
            return Ok(FileDiff::TooLarge);
        }
        let patch = self.patch(source, ignore_spaces, largest <= WHOLE_FILE)?;
        if patch.len() > MOST_PATCH {
            return Ok(FileDiff::TooLarge);
        }
        let patch = String::from_utf8_lossy(&patch).into_owned();
        let has = |start: &str| patch.lines().any(|line| line.starts_with(start));
        Ok(if has("@@ ") {
            FileDiff::Lines(patch)
        } else if has("Binary files ") {
            FileDiff::Binary { old: sizes.0, new: sizes.1 }
        } else if ignore_spaces && has("index ") && largest > 0 {
            FileDiff::Only(OnlyChange::Spaces)
        } else if has("rename from ") {
            FileDiff::Only(OnlyChange::Name)
        } else if has("old mode ") {
            FileDiff::Only(OnlyChange::Permissions)
        } else if has("new file ") || has("deleted file ") {
            FileDiff::Only(OnlyChange::Empty)
        } else if ignore_spaces {
            FileDiff::Only(OnlyChange::Spaces)
        } else {
            FileDiff::Only(OnlyChange::Nothing)
        })
    }

    /// The same patch that [`Self::file_diff`] gives with every space.
    pub(super) fn whole_patch(&self, source: &DiffSource) -> Result<Vec<u8>, GitError> {
        let (old, new) = self.sides(source)?;
        let change = source.change();
        let largest = self.size(&old, change).max(self.size(&new, change)).unwrap_or(0);
        self.patch(source, false, largest <= WHOLE_FILE)
    }

    fn patch(
        &self,
        source: &DiffSource,
        ignore_spaces: bool,
        whole: bool,
    ) -> Result<Vec<u8>, GitError> {
        let mut arguments: Vec<OsString> = Vec::new();
        let mut add = |all: &[&str]| arguments.extend(all.iter().map(OsString::from));
        // The same patch for any configuration of the user.
        add(&["-c", "core.quotePath=false"]);
        let is_untracked = source.change().kind == ChangeKind::Untracked;
        match source {
            DiffSource::Commit { .. } => add(&["show", "--format=", "--diff-merges=first-parent"]),
            DiffSource::Staged(_) => add(&["diff", "--cached"]),
            DiffSource::Unstaged(_) | DiffSource::Between { .. } if is_untracked => {
                add(&["diff", "--no-index"]);
            }
            // Without `HEAD`, a conflict gives a patch of three versions.
            DiffSource::Unstaged(change) if change.kind == ChangeKind::Conflicted => {
                add(&["diff", "HEAD"]);
            }
            DiffSource::Unstaged(_) | DiffSource::Between { .. } => add(&["diff"]),
        }
        add(&[
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--find-renames",
            // With the whole file, who looks can open what is between two changes.
            if whole { "--unified=1000000" } else { "--unified=3" },
        ]);
        if ignore_spaces {
            add(&["--ignore-all-space"]);
        }
        if let DiffSource::Commit { hash, .. } = source {
            add(&["--end-of-options", hash]);
        }
        if let DiffSource::Between { old, new, .. } = source
            && !is_untracked
        {
            add(&["--end-of-options", old]);
            add(&new.as_deref().into_iter().collect::<Vec<_>>());
        }
        add(&["--"]);
        if is_untracked {
            add(&["/dev/null"]);
        }
        let change = source.change();
        arguments.extend(change.original.clone().map(Into::into));
        arguments.push(change.path.clone().into());
        if is_untracked {
            let mut command = self.reader();
            let output = output(command.args(arguments))?;
            // With `--no-index`, exiting with 1 only means that the files differ.
            return match output.status.code() {
                Some(1) => Ok(output.stdout),
                _ => check(output, &command),
            };
        }
        self.run(arguments)
    }

    pub(super) fn sides(&self, source: &DiffSource) -> Result<(Side, Side), GitError> {
        let change = source.change();
        let old_path = change.original.as_ref().unwrap_or(&change.path);
        let object = |version: &str, path: &Path| {
            let mut name = OsString::from(format!("{version}:"));
            name.push(path);
            Side::Object(name)
        };
        let (old, new) = match source {
            DiffSource::Commit { hash, .. } => {
                // The first commit has nothing before it.
                let parent = format!("{hash}^");
                let has_parent = self.run(["rev-parse", "--verify", "--quiet", &parent]).is_ok();
                let old = if has_parent { object(&parent, old_path) } else { Side::None };
                (old, object(hash, &change.path))
            }
            DiffSource::Staged(_) => (object("HEAD", old_path), object("", &change.path)),
            DiffSource::Unstaged(change) if change.kind == ChangeKind::Conflicted => {
                (object("HEAD", old_path), Side::File)
            }
            DiffSource::Unstaged(_) => (object("", old_path), Side::File),
            DiffSource::Between { old, new, .. } => {
                let new = new.as_ref().map_or(Side::File, |new| object(new, &change.path));
                (object(old, old_path), new)
            }
        };
        Ok(match change.kind {
            ChangeKind::Added | ChangeKind::Untracked => (Side::None, new),
            ChangeKind::Deleted => (old, Side::None),
            _ => (old, new),
        })
    }

    fn size(&self, side: &Side, change: &Change) -> Option<u64> {
        match side {
            Side::None => None,
            Side::Object(name) => {
                let output = self.run(["cat-file".into(), "-s".into(), name.clone()]).ok()?;
                String::from_utf8_lossy(&output).trim().parse().ok()
            }
            Side::File => {
                let about = fs::symlink_metadata(self.root().join(&change.path)).ok()?;
                about.is_file().then_some(about.len())
            }
        }
    }

    fn content(&self, side: &Side, change: &Change) -> Result<Option<Vec<u8>>, GitError> {
        if self.size(side, change).is_none() {
            return Ok(None);
        }
        Ok(match side {
            Side::None => None,
            Side::Object(name) => {
                Some(self.run(["cat-file".into(), "blob".into(), name.clone()])?)
            }
            Side::File => Some(fs::read(self.root().join(&change.path))?),
        })
    }
}

/// An SVG is not here: it is text, and its lines say more.
fn is_image(path: &Path) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff"].contains(&&*extension)
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};

    fn change(path: &str, kind: ChangeKind) -> Change {
        Change { path: path.into(), original: None, kind }
    }

    fn unstaged(sandbox: &Sandbox, change: Change, ignore_spaces: bool) -> FileDiff {
        sandbox.repository.file_diff(&DiffSource::Unstaged(change), ignore_spaces).unwrap()
    }

    fn lines(diff: FileDiff) -> String {
        match diff {
            FileDiff::Lines(patch) => patch,
            other => panic!("not lines: {other:?}"),
        }
    }

    #[test]
    fn a_commit_shows_its_lines_even_when_it_is_the_first() {
        let sandbox = Sandbox::new();
        sandbox.commit("olá mundo.rs", "um\ndois\n", "Um");
        sandbox.commit("olá mundo.rs", "um\ntrês\n", "Dois");
        let source = |hash: &str, kind| DiffSource::Commit {
            hash: hash.into(),
            change: change("olá mundo.rs", kind),
        };
        let diff = |source| lines(sandbox.repository.file_diff(&source, false).unwrap());
        let patch = diff(source("HEAD", ChangeKind::Modified));
        assert!(patch.contains("+++ b/olá mundo.rs"), "{patch}");
        assert!(patch.contains(" um\n-dois\n+três\n"), "{patch}");
        let patch = diff(source("HEAD~1", ChangeKind::Added));
        assert!(patch.contains("+um\n+dois\n"), "{patch}");
    }

    #[test]
    fn staged_unstaged_and_new_files_each_have_their_own() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.write("a.txt", "dois\n");
        sandbox.git(&["add", "a.txt"]);
        sandbox.write("a.txt", "três\n");
        sandbox.write("novo.txt", "oi\n");
        let modified = change("a.txt", ChangeKind::Modified);
        let staged = DiffSource::Staged(modified.clone());
        let staged = lines(sandbox.repository.file_diff(&staged, false).unwrap());
        assert!(staged.contains("-um\n+dois\n"), "{staged}");
        assert!(lines(unstaged(&sandbox, modified, false)).contains("-dois\n+três\n"));
        let new = change("novo.txt", ChangeKind::Untracked);
        assert!(lines(unstaged(&sandbox, new, false)).contains("+oi\n"));
    }

    #[test]
    fn spaces_can_be_ignored() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\ndois\n", "Um");
        let modified = change("a.txt", ChangeKind::Modified);
        sandbox.write("a.txt", "  um\ndois\n");
        assert!(lines(unstaged(&sandbox, modified.clone(), false)).contains("+  um\n"));
        let ignored = unstaged(&sandbox, modified.clone(), true);
        assert_eq!(ignored, FileDiff::Only(OnlyChange::Spaces));
        sandbox.write("a.txt", "  um\ntrês\n");
        let patch = lines(unstaged(&sandbox, modified, true));
        assert!(patch.contains("+três") && !patch.contains("+  um"), "{patch}");
    }

    #[test]
    fn images_and_binaries_do_not_become_lines() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.bin", "um\0", "Um");
        sandbox.commit("foto.PNG", "antes", "Dois");
        sandbox.write("a.bin", "maior\0");
        sandbox.write("foto.PNG", "depois");
        let modified = |path| change(path, ChangeKind::Modified);
        let binary = FileDiff::Binary { old: Some(3), new: Some(6) };
        assert_eq!(unstaged(&sandbox, modified("a.bin"), false), binary);
        let image = FileDiff::Image { old: Some(b"antes".into()), new: Some(b"depois".into()) };
        assert_eq!(unstaged(&sandbox, modified("foto.PNG"), false), image);
        let added = DiffSource::Commit {
            hash: "HEAD".into(),
            change: change("foto.PNG", ChangeKind::Added),
        };
        let image = FileDiff::Image { old: None, new: Some(b"antes".into()) };
        assert_eq!(sandbox.repository.file_diff(&added, false).unwrap(), image);
    }

    #[test]
    fn a_huge_change_is_not_read_and_a_large_file_has_only_what_changed() {
        let sandbox = Sandbox::new();
        let line = "uma linha de um arquivo comprido\n";
        sandbox.commit("a.txt", &line.repeat(100_000), "Um");
        let modified = change("a.txt", ChangeKind::Modified);
        sandbox.write("a.txt", &format!("{}fim\n", line.repeat(100_000)));
        let patch = lines(unstaged(&sandbox, modified.clone(), false));
        assert!(patch.len() < 1_000, "{}", patch.len());
        sandbox.write("a.txt", &"outra linha de um arquivo comprido\n".repeat(100_000));
        assert_eq!(unstaged(&sandbox, modified, false), FileDiff::TooLarge);
    }

    #[test]
    fn says_what_changed_when_no_line_did() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["mv", "a.txt", "b.txt"]);
        sandbox.write("vazio", "");
        let renamed = Change {
            path: "b.txt".into(),
            original: Some("a.txt".into()),
            kind: ChangeKind::Renamed,
        };
        let renamed = sandbox.repository.file_diff(&DiffSource::Staged(renamed), false).unwrap();
        assert_eq!(renamed, FileDiff::Only(OnlyChange::Name));
        let empty = change("vazio", ChangeKind::Untracked);
        assert_eq!(unstaged(&sandbox, empty, false), FileDiff::Only(OnlyChange::Empty));
    }

    #[test]
    fn a_conflict_is_compared_with_the_last_commit() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "base\n", "Base");
        sandbox.git(&["switch", "-q", "-c", "x"]);
        sandbox.commit("a.txt", "deles\n", "Deles");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "nosso\n", "Nosso");
        sandbox.repository.run(["merge", "x"]).unwrap_err();
        let patch = lines(unstaged(&sandbox, change("a.txt", ChangeKind::Conflicted), false));
        assert!(patch.contains("+<<<<<<<") && patch.contains(" nosso\n"), "{patch}");
    }
}
