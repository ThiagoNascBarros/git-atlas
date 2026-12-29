//! The commits that changed a file, or only some of its lines.

use std::{
    ffi::{OsStr, OsString},
    ops::RangeInclusive,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use super::{
    Change, ChangeKind, Commit, FileVersion, GitError, Repository, log::FORMAT, parse::unquote,
    show::parse_paths,
};

/// What a commit did to a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRevision {
    pub commit: Commit,
    /// With the name it had, and the one before it if this commit changed it.
    pub change: Change,
    /// Lines that came and lines that left. `None` when it has no lines.
    pub lines: Option<(usize, usize)>,
    /// What it did to the lines asked for, in patch format. `None` when it is about the whole file.
    pub patch: Option<String>,
}

/// Starts each commit: it is in no name and in no message.
const START: u8 = 0x1e;

impl Repository {
    /// From the newest to the oldest, starting at `commit` or at what is checked out. The names the
    /// file had before are followed too.
    pub fn file_history(
        &self,
        commit: Option<&str>,
        path: &Path,
    ) -> Result<Vec<FileRevision>, GitError> {
        let format = format!("--format=%x1e{FORMAT}");
        let mut arguments: Vec<OsString> = [
            "log",
            "--follow",
            // Two commits of the same second would come in any order without this.
            "--date-order",
            "--find-renames",
            "-c",
            "--raw",
            "--numstat",
            "-z",
            "--no-ext-diff",
        ]
        .map(Into::into)
        .into();
        arguments.extend([format.into(), "--end-of-options".into()]);
        arguments.extend([commit.unwrap_or("HEAD").into(), "--".into(), path.into()]);
        let output = self.run(arguments)?;
        let mut path = path.to_path_buf();
        let records = output.split(|byte| *byte == START).filter(|record| !record.is_empty());
        let revisions = records.filter_map(|record| {
            let revision = parse(record, &path)?;
            path.clone_from(revision.change.original.as_ref().unwrap_or(&revision.change.path));
            Some(revision)
        });
        Ok(revisions.collect())
    }

    /// The same content, at the last commit that changed it: `version` may be of any commit after it.
    pub fn last_change(&self, version: FileVersion) -> Result<FileVersion, GitError> {
        let Some(commit) = &version.commit else { return Ok(version) };
        let mut arguments: Vec<OsString> =
            ["rev-list", "--max-count=1", "--end-of-options"].map(Into::into).into();
        arguments.extend([commit.into(), "--".into(), version.path.clone().into()]);
        let output = self.run(arguments)?;
        let hash = String::from_utf8_lossy(&output).trim().to_owned();
        Ok(if hash.is_empty() { version } else { FileVersion::at(hash, version.path) })
    }

    /// The same, only of these lines, that start at 1. Without a commit, they are the ones of the
    /// file in the folder, that had the name `original` in the last commit.
    pub fn line_history(
        &self,
        commit: Option<&str>,
        path: &Path,
        original: Option<&Path>,
        lines: RangeInclusive<usize>,
    ) -> Result<Vec<FileRevision>, GitError> {
        let (lines, start) = match commit {
            Some(_) => (lines, path),
            None => (self.lines_in_head(path, original, lines)?, original.unwrap_or(path)),
        };
        let mut range = OsString::from(format!("-L{},{}:", lines.start(), lines.end()));
        range.push(start);
        let format = format!("--format=%x1e{FORMAT}%x00");
        let mut arguments: Vec<OsString> = [
            "-c",
            "core.quotePath=false",
            "log",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]
        .map(Into::into)
        .into();
        arguments.extend([format.into(), "--find-renames".into(), range]);
        arguments.push("--end-of-options".into());
        arguments.extend([commit.unwrap_or("HEAD").into(), "--".into()]);
        let output = self.run(arguments)?;
        let mut path = start.to_path_buf();
        let records = output.split(|byte| *byte == START).filter(|record| !record.is_empty());
        let revisions = records.filter_map(|record| {
            let revision = parse_lines(record, &path)?;
            path.clone_from(revision.change.original.as_ref().unwrap_or(&revision.change.path));
            Some(revision)
        });
        Ok(revisions.collect())
    }

    /// Where lines of the folder were in the last commit.
    fn lines_in_head(
        &self,
        path: &Path,
        original: Option<&Path>,
        lines: RangeInclusive<usize>,
    ) -> Result<RangeInclusive<usize>, GitError> {
        let mut arguments: Vec<OsString> =
            ["diff", "HEAD", "--unified=0", "--no-color", "--no-ext-diff", "--no-textconv"]
                .map(Into::into)
                .into();
        arguments.extend(["--find-renames".into(), "--".into()]);
        arguments.extend(original.map(Into::into));
        arguments.push(path.into());
        let patch = self.run(arguments)?;
        let patch = String::from_utf8_lossy(&patch);
        let hunks: Vec<_> = patch.lines().filter_map(hunk).collect();
        before(&hunks, lines).ok_or_else(|| {
            GitError::Failed("Estas linhas ainda não estão em nenhum commit.".into())
        })
    }
}

/// Where a change starts and how many lines it has, before and after it.
type Hunk = [(usize, usize); 2];

fn hunk(line: &str) -> Option<Hunk> {
    let mut parts = line.strip_prefix("@@ ")?.split(' ');
    let mut side = |sign| {
        let part = parts.next()?.strip_prefix(sign)?;
        let (start, count) = part.split_once(',').unwrap_or((part, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    Some([side('-')?, side('+')?])
}

fn before(hunks: &[Hunk], lines: RangeInclusive<usize>) -> Option<RangeInclusive<usize>> {
    let mut found: Option<(usize, usize)> = None;
    let mut add = |first: usize, last: usize| {
        found = Some(found.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
    };
    for line in lines {
        let (mut moved, mut is_new) = (0_isize, false);
        for [(old, removed), (new, added)] in hunks.iter().copied() {
            // Without lines, it says the one before it.
            if added > 0 && (new..new + added).contains(&line) {
                is_new = true;
                if removed > 0 {
                    add(old, old + removed - 1);
                }
            } else if new < line {
                moved += removed.cast_signed() - added.cast_signed();
            }
        }
        if !is_new {
            let line = line.saturating_add_signed(moved);
            add(line, line);
        }
    }
    found.map(|(first, last)| first..=last)
}

fn commit(fields: &[u8]) -> Option<Commit> {
    super::log::parse(&String::from_utf8_lossy(fields))
}

/// `last` is the name the file had in the commit that came after this one. `None` for a merge that
/// only brought what the other side had done.
fn parse(record: &[u8], last: &Path) -> Option<FileRevision> {
    let (about, rest) = split_zero(record);
    let commit = commit(about)?;
    let fields = parse_paths(rest);
    let texts: Vec<_> = fields.iter().map(|field| field.to_string_lossy()).collect();
    let counts = |text: &str| {
        let mut numbers = text.trim_start().split('\t').map(str::parse);
        Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
    };
    let mut change =
        Change { path: last.to_path_buf(), original: None, kind: ChangeKind::Modified };
    if commit.parents.len() > 1 {
        // Two colons: it is not as in any of the sides.
        texts.iter().find(|text| text.starts_with("::"))?;
        let lines = texts.iter().find_map(|text| counts(text));
        return Some(FileRevision { commit, change, lines, patch: None });
    }
    let state = texts.first()?.rsplit(' ').next().unwrap_or_default();
    change.path.clone_from(fields.get(1)?);
    change.kind = match state.chars().next() {
        Some('A') => ChangeKind::Added,
        Some('D') => ChangeKind::Deleted,
        Some('R' | 'C') => {
            change.original = Some(std::mem::replace(&mut change.path, fields.get(2)?.clone()));
            ChangeKind::Renamed
        }
        _ => ChangeKind::Modified,
    };
    let after = if change.original.is_some() { 3 } else { 2 };
    let lines = texts.get(after).and_then(|text| counts(text));
    Some(FileRevision { commit, change, lines, patch: None })
}

fn split_zero(record: &[u8]) -> (&[u8], &[u8]) {
    let at = record.iter().position(|byte| *byte == 0).unwrap_or(record.len());
    (&record[..at], record.get(at + 1..).unwrap_or_default())
}

fn parse_lines(record: &[u8], last: &Path) -> Option<FileRevision> {
    let (about, patch) = split_zero(record);
    let commit = commit(about)?;
    let patch = String::from_utf8_lossy(patch).trim_start_matches('\n').to_owned();
    let mut change =
        Change { path: last.to_path_buf(), original: None, kind: ChangeKind::Modified };
    let (mut header, body) = match patch.find("\n@@ ") {
        Some(at) => (patch[..at].lines(), &patch[at + 1..]),
        None => (patch.lines(), ""),
    };
    let name = |line: Option<&str>, start: &str, prefix: &str| -> Option<PathBuf> {
        let name = unquote(line?.strip_prefix(start)?.trim_end_matches('\t').as_bytes());
        name.strip_prefix(prefix.as_bytes()).map(|name| OsStr::from_bytes(name).into())
    };
    let old = header.find(|line| line.starts_with("--- "));
    let old_name = name(old, "--- ", "a/");
    change.path = name(header.next(), "+++ ", "b/").unwrap_or(change.path);
    if old == Some("--- /dev/null") {
        change.kind = ChangeKind::Added;
    } else if let Some(old) = old_name.filter(|old| *old != change.path) {
        change.original = Some(old);
        change.kind = ChangeKind::Renamed;
    }
    let count = |sign| body.lines().filter(|line| line.starts_with(sign)).count();
    let lines = Some((count('+'), count('-')));
    Some(FileRevision { commit, change, lines, patch: Some(patch) })
}

#[cfg(test)]
mod tests {
    use super::{super::testing::Sandbox, *};

    const TEXT: &str = "um\ndois\ntrês\nquatro\ncinco\nseis\nsete\noito\n";

    /// Born, renamed with a change, and changed in its third line.
    fn sandbox() -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit("src/velho nome.txt", TEXT, "Início");
        sandbox.commit("outro.txt", "um\n", "Outro");
        sandbox.git(&["mv", "src/velho nome.txt", "ação.txt"]);
        sandbox.commit("ação.txt", &TEXT.replace("oito", "8"), "Muda o nome");
        sandbox.commit(
            "ação.txt",
            &TEXT.replace("oito", "8").replace("três", "3\n3b"),
            "Troca o três",
        );
        sandbox
    }

    type About<'a> = (&'a str, ChangeKind, Option<(usize, usize)>);

    fn about(revisions: &[FileRevision]) -> Vec<About<'_>> {
        revisions.iter().map(|it| (it.commit.subject.as_str(), it.change.kind, it.lines)).collect()
    }

    #[test]
    fn a_new_name_does_not_end_the_history() {
        let sandbox = sandbox();
        let history = sandbox.repository.file_history(None, Path::new("ação.txt")).unwrap();
        assert_eq!(
            about(&history),
            [
                ("Troca o três", ChangeKind::Modified, Some((2, 1))),
                ("Muda o nome", ChangeKind::Renamed, Some((1, 1))),
                ("Início", ChangeKind::Added, Some((8, 0))),
            ]
        );
        assert_eq!(history[1].change.original.as_deref(), Some(Path::new("src/velho nome.txt")));
        assert_eq!(history[2].change.path, Path::new("src/velho nome.txt"));
        let first = history[2].commit.hash.as_str();
        let path = Path::new("src/velho nome.txt");
        assert_eq!(sandbox.repository.file_history(Some(first), path).unwrap().len(), 1);
    }

    #[test]
    fn a_version_is_known_by_the_commit_that_made_it() {
        let sandbox = sandbox();
        sandbox.commit("outro.txt", "dois\n", "Outro de novo");
        let hash = sandbox.git(&["rev-parse", "HEAD~1"]);
        let last = |version| sandbox.repository.last_change(version).unwrap();
        let expected = FileVersion::at(hash.trim(), "ação.txt");
        assert_eq!(last(FileVersion::at("HEAD", "ação.txt")), expected);
        assert_eq!(last(FileVersion::now("ação.txt")), FileVersion::now("ação.txt"));
    }

    #[test]
    fn a_merge_that_changed_the_file_is_there() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Início");
        sandbox.git(&["switch", "-qc", "x"]);
        sandbox.commit("a.txt", "x\n", "Deles");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "main\n", "Nosso");
        sandbox.repository.run(["merge", "-q", "x"]).unwrap_err();
        sandbox.write("a.txt", "os dois\n");
        sandbox.git(&["commit", "-qam", "Junta"]);
        let history = sandbox.repository.file_history(None, Path::new("a.txt")).unwrap();
        assert_eq!(history.len(), 4);
        assert_eq!(history[0].commit.subject, "Junta");
        assert_eq!(history[0].change.path, Path::new("a.txt"));
        // One that has nothing of its own does not count.
        sandbox.git(&["switch", "-qc", "y"]);
        sandbox.commit("a.txt", "y\n", "Mais");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.git(&["merge", "-q", "--no-ff", "-m", "Só traz", "y"]);
        let history = sandbox.repository.file_history(None, Path::new("a.txt")).unwrap();
        assert_eq!((history.len(), history[0].commit.subject.as_str()), (5, "Mais"));
    }

    #[test]
    fn a_binary_has_no_count_of_lines() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.bin", "a\0b", "Início");
        let history = sandbox.repository.file_history(None, Path::new("a.bin")).unwrap();
        assert_eq!(about(&history), [("Início", ChangeKind::Added, None)]);
    }

    #[test]
    fn some_lines_have_their_own_history() {
        let sandbox = sandbox();
        // The new name is followed whatever the user has for the rest.
        sandbox.git(&["config", "diff.renames", "false"]);
        let path = Path::new("ação.txt");
        let of = |commit, lines| {
            let history = sandbox.repository.line_history(commit, path, None, lines).unwrap();
            history.into_iter().map(|it| (it.commit.subject, it.lines)).collect::<Vec<_>>()
        };
        // The second line never changed.
        assert_eq!(of(None, 2..=2), [("Início".to_owned(), Some((1, 0)))]);
        let expected = [("Troca o três".to_owned(), Some((2, 1))), ("Início".into(), Some((1, 0)))];
        assert_eq!(of(None, 3..=4), expected);
        assert_eq!(of(Some("HEAD~1"), 3..=3), expected[1..]);
        let history = sandbox.repository.line_history(None, path, None, 9..=9).unwrap();
        assert_eq!(history[0].change.kind, ChangeKind::Renamed);
        assert_eq!(history[1].change.path, Path::new("src/velho nome.txt"));
        assert!(history[0].patch.as_ref().unwrap().contains("\n-oito\n+8"));
    }

    #[test]
    fn lines_of_the_folder_are_found_in_the_last_commit() {
        let sandbox = sandbox();
        sandbox.git(&["mv", "ação.txt", "outra vez.txt"]);
        let now = TEXT.replace("oito", "8").replace("três", "3\n3b");
        sandbox.write("outra vez.txt", &format!("novo\n{now}"));
        let (path, old) = (Path::new("outra vez.txt"), Path::new("ação.txt"));
        let of = |lines| sandbox.repository.line_history(None, path, Some(old), lines);
        assert_eq!(of(4..=5).unwrap()[0].commit.subject, "Troca o três");
        assert_eq!(
            of(1..=1).unwrap_err().to_string(),
            "Estas linhas ainda não estão em nenhum commit."
        );
    }

    #[test]
    fn finds_where_lines_were() {
        // Two lines came at the start, the 5th became two, and one after it left.
        let hunks: Vec<_> = ["@@ -0,0 +1,2 @@", "@@ -5 +7,2 @@", "@@ -7 +9,0 @@"]
            .map(|it| hunk(it).unwrap())
            .into();
        assert_eq!(before(&hunks, 1..=2), None);
        assert_eq!(before(&hunks, 2..=3), Some(1..=1));
        assert_eq!(before(&hunks, 8..=8), Some(5..=5));
        assert_eq!(before(&hunks, 6..=9), Some(4..=6));
        assert_eq!(before(&hunks, 10..=10), Some(8..=8));
    }
}
