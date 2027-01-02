//! Parsing of `git` output (text → types). No IO.

use std::{ffi::OsString, os::unix::ffi::OsStringExt as _, path::PathBuf};

use super::model::{Change, ChangeKind, Status};

pub(super) fn parse_status(output: &[u8]) -> Status {
    let mut status = Status { has_commits: true, ..Status::default() };
    let mut records = output.split(|byte| *byte == 0);
    let path = |bytes: &[u8]| PathBuf::from(OsString::from_vec(bytes.to_vec()));
    while let Some(record) = records.next() {
        let states = record.split(|byte| *byte == b' ').nth(1);
        // The path comes after a fixed number of fields and may contain spaces.
        let after = |fields: usize| record.splitn(fields + 1, |byte| *byte == b' ').nth(fields);
        match record.first() {
            Some(b'#') => parse_header(&String::from_utf8_lossy(record), &mut status),
            Some(b'1') => {
                if let (Some(states), Some(name)) = (states, after(8)) {
                    add_change(&mut status, states, path(name), None);
                }
            }
            Some(b'2') => {
                let original = records.next().map(path);
                if let (Some(states), Some(name)) = (states, after(9)) {
                    add_change(&mut status, states, path(name), original);
                }
            }
            Some(b'u') => {
                if let Some(name) = after(10) {
                    let kind = ChangeKind::Conflicted;
                    status.conflicts.push(Change { path: path(name), original: None, kind });
                }
            }
            Some(b'?') => {
                let name = record.get(2..).unwrap_or_default();
                let kind = ChangeKind::Untracked;
                status.changes.push(Change { path: path(name), original: None, kind });
            }
            _ => {}
        }
    }
    status
}

fn parse_header(line: &str, status: &mut Status) {
    let mut parts = line.trim_start_matches("# ").splitn(2, ' ');
    let (Some(name), Some(value)) = (parts.next(), parts.next()) else { return };
    match name {
        "branch.oid" => status.has_commits = value != "(initial)",
        "branch.head" if value != "(detached)" => status.branch = Some(value.to_owned()),
        "branch.upstream" => status.upstream = Some(value.to_owned()),
        "branch.ab" => {
            let mut counts = value
                .split(' ')
                .map(|count| count.get(1..).unwrap_or_default().parse().unwrap_or(0));
            status.ahead = counts.next().unwrap_or(0);
            status.behind = counts.next().unwrap_or(0);
        }
        _ => {}
    }
}

/// `states` is two letters: the status of what is staged and of what is not.
fn add_change(status: &mut Status, states: &[u8], path: PathBuf, original: Option<PathBuf>) {
    let kind = |state: u8| match state {
        b'.' => None,
        b'A' => Some(ChangeKind::Added),
        b'D' => Some(ChangeKind::Deleted),
        b'R' | b'C' => Some(ChangeKind::Renamed),
        _ => Some(ChangeKind::Modified),
    };
    let [staged, unstaged] = states else { return };
    if let Some(kind) = kind(*staged) {
        let original = original.clone().filter(|_| kind == ChangeKind::Renamed);
        status.staged.push(Change { path: path.clone(), original, kind });
    }
    if let Some(kind) = kind(*unstaged) {
        let original = original.filter(|_| kind == ChangeKind::Renamed);
        status.changes.push(Change { path, original, kind });
    }
}

/// A name that Git wrote between quotes, as it does with quotes, tabs and the like. Any other comes
/// back as it is.
pub(super) fn unquote(name: &[u8]) -> Vec<u8> {
    let Some(inner) = name.strip_prefix(b"\"").and_then(|rest| rest.strip_suffix(b"\"")) else {
        return name.to_vec();
    };
    let (mut plain, mut bytes) = (Vec::new(), inner.iter().copied().peekable());
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            plain.push(byte);
            continue;
        }
        plain.push(match bytes.next() {
            Some(b'a') => 7,
            Some(b'b') => 8,
            Some(b't') => b'\t',
            Some(b'n') => b'\n',
            Some(b'v') => 11,
            Some(b'f') => 12,
            Some(b'r') => b'\r',
            Some(first @ b'0'..=b'7') => {
                let mut value = first - b'0';
                for _ in 0..2 {
                    if let Some(digit) = bytes.next_if(|it| (b'0'..=b'7').contains(it)) {
                        value = value.wrapping_mul(8).wrapping_add(digit - b'0');
                    }
                }
                value
            }
            Some(other) => other,
            None => break,
        });
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::unquote;

    #[test]
    fn names_between_quotes_are_read_as_they_are() {
        assert_eq!(unquote(b"a \\b.txt"), b"a \\b.txt");
        assert_eq!(unquote(br#""diz \"oi\"\t\303\247.txt""#), "diz \"oi\"\tç.txt".as_bytes());
    }
}
