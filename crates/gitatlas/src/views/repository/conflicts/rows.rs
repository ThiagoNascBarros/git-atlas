//! How the lines of the sides go together, so that the same place is at the same height. No
//! interface.

use gitatlas_core::vcs::git::{Merge, RegionKind};

/// A row of the panes on top: the region it is from, and what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Row {
    /// Over the lines of a conflict: which one it is, starting at 1.
    Title { region: usize, number: usize },
    /// A line of each version, for those that have one there.
    Line { region: usize, current: Option<usize>, base: Option<usize>, incoming: Option<usize> },
}

pub(super) fn rows(merge: &Merge, shows_base: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut number = 0;
    for (index, region) in merge.regions().iter().enumerate() {
        if region.kind == RegionKind::Conflict {
            number += 1;
            rows.push(Row::Title { region: index, number });
        }
        let base = if shows_base { region.base.len() } else { 0 };
        let height = region.current.len().max(region.incoming.len()).max(base);
        rows.extend((0..height).map(|at| Row::Line {
            region: index,
            current: region.current.clone().nth(at),
            base: region.base.clone().nth(at),
            incoming: region.incoming.clone().nth(at),
        }));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(merge: &Merge, shows_base: bool) -> Vec<String> {
        let line = |line: Option<usize>| line.map_or("-".into(), |line| (line + 1).to_string());
        rows(merge, shows_base)
            .into_iter()
            .map(|row| match row {
                Row::Title { number, .. } => format!("conflito {number}"),
                Row::Line { current, base, incoming, .. } if shows_base => {
                    format!("{} {} {}", line(current), line(base), line(incoming))
                }
                Row::Line { current, incoming, .. } => {
                    format!("{} {}", line(current), line(incoming))
                }
            })
            .collect()
    }

    #[test]
    fn a_side_with_less_lines_gets_empty_rows() {
        // Only the current version has `x`, and then both changed `b`.
        let merge = Merge::new("a\nb\nc", "x\na\nB\nB2\nc", "a\nb!\nc", false);
        let expected = ["1 -", "2 1", "conflito 1", "3 2", "4 -", "5 3"];
        assert_eq!(drawn(&merge, false), expected);
        let expected = ["1 - -", "2 1 1", "conflito 1", "3 2 2", "4 - -", "5 3 3"];
        assert_eq!(drawn(&merge, true), expected);
    }

    #[test]
    fn a_conflict_with_lines_that_a_side_deleted_still_has_a_title() {
        let merge = Merge::new("a\nb\nc", "a\nc", "a\nB\nc", false);
        assert_eq!(drawn(&merge, false), ["1 1", "conflito 1", "- 2", "2 3"]);
    }
}
