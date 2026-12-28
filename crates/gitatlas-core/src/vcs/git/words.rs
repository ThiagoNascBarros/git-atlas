//! Which words changed inside the lines of a patch.

use std::{collections::HashMap, ops::Range};

use similar::{ChangeTag, TextDiff};

/// Above this many pairs to try, lines go with the one in the same place.
const MOST_PAIRS: usize = 10_000;
/// Lines that share less than this are different lines, and not one that changed.
const LEAST_ALIKE: f32 = 0.4;
/// A longer line is generated, and nobody reads its words.
const LONGEST: usize = 2_000;

/// Words of a line that its other version does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedWords {
    /// The line came, and did not leave.
    pub is_new: bool,
    /// Starts at 1, in its version of the file.
    pub line: usize,
    /// In bytes.
    pub range: Range<usize>,
}

/// The words of each changed line of a patch of one file.
pub fn changed_words(patch: &str) -> Vec<ChangedWords> {
    let mut words = Vec::new();
    let (mut old, mut new): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    // The next line of each version.
    let (mut old_line, mut new_line) = (0, 0);
    let mut in_block = false;
    for line in patch.lines() {
        match line.as_bytes().first() {
            Some(b'-') if in_block => {
                // What leaves comes before what comes, so this is another change.
                if !new.is_empty() {
                    compare(&mut old, &mut new, (old_line, new_line), &mut words);
                }
                old.push(&line[1..]);
                old_line += 1;
            }
            Some(b'+') if in_block => {
                new.push(&line[1..]);
                new_line += 1;
            }
            Some(b'\\') => {}
            _ => {
                compare(&mut old, &mut new, (old_line, new_line), &mut words);
                if let Some(starts) = block_start(line) {
                    (old_line, new_line) = starts;
                    in_block = true;
                } else {
                    old_line += 1;
                    new_line += 1;
                }
            }
        }
    }
    compare(&mut old, &mut new, (old_line, new_line), &mut words);
    words
}

/// The first lines of `@@ -1,5 +1,6 @@`.
fn block_start(line: &str) -> Option<(usize, usize)> {
    let mut ranges = line.strip_prefix("@@ -")?.split(' ');
    let start = |range: &str| range.split(',').next()?.parse().ok();
    Some((start(ranges.next()?)?, start(ranges.next()?.strip_prefix('+')?)?))
}

/// `after` is the line after the change, in each version.
fn compare(
    old: &mut Vec<&str>,
    new: &mut Vec<&str>,
    after: (usize, usize),
    words: &mut Vec<ChangedWords>,
) {
    let (old, new) = (std::mem::take(old), std::mem::take(new));
    if old.is_empty() || new.is_empty() {
        return;
    }
    let (first_old, first_new) = (after.0 - old.len(), after.1 - new.len());
    for (from, to) in pairs(&old, &new) {
        let diff = TextDiff::from_unicode_words(old[from], new[to]);
        let (mut old_at, mut new_at) = (0, 0);
        for change in diff.iter_all_changes() {
            let length = change.value().len();
            let (is_new, line, at) = match change.tag() {
                ChangeTag::Equal => {
                    old_at += length;
                    new_at += length;
                    continue;
                }
                ChangeTag::Delete => (false, first_old + from, &mut old_at),
                ChangeTag::Insert => (true, first_new + to, &mut new_at),
            };
            let range = *at..*at + length;
            *at += length;
            // The order puts what left between two pieces of what came.
            let last = words.iter_mut().rev().take(2).find(|it| it.is_new == is_new);
            match last {
                Some(last) if last.line == line && last.range.end == range.start => {
                    last.range.end = range.end;
                }
                _ => words.push(ChangedWords { is_new, line, range }),
            }
        }
    }
}

/// Which line became which, always in order.
fn pairs(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    let is_short = |line: &str| line.len() <= LONGEST;
    if old.len() * new.len() > MOST_PAIRS {
        let same_place = (0..old.len().min(new.len())).map(|at| (at, at));
        return same_place.filter(|(at, _)| alike(old[*at], new[*at]) >= LEAST_ALIKE).collect();
    }
    let score = |from: usize, to: usize| {
        let (old, new) = (old[from], new[to]);
        if is_short(old) && is_short(new) { alike(old, new) } else { 0. }
    };
    // The best that can be done with what is left, from each pair of lines.
    let width = new.len() + 1;
    let mut best = vec![0.; (old.len() + 1) * width];
    let mut scores = vec![0.; old.len() * new.len()];
    for from in (0..old.len()).rev() {
        for to in (0..new.len()).rev() {
            let score = score(from, to);
            scores[from * new.len() + to] = score;
            let skip = f32::max(best[(from + 1) * width + to], best[from * width + to + 1]);
            let pair = best[(from + 1) * width + to + 1] + score;
            best[from * width + to] = if score >= LEAST_ALIKE { skip.max(pair) } else { skip };
        }
    }
    let mut pairs = Vec::new();
    let (mut from, mut to) = (0, 0);
    while from < old.len() && to < new.len() {
        let here = best[from * width + to];
        if here == best[(from + 1) * width + to] {
            from += 1;
        } else if here == best[from * width + to + 1] {
            to += 1;
        } else {
            pairs.push((from, to));
            (from, to) = (from + 1, to + 1);
        }
    }
    pairs
}

/// From 0 to 1: how much of the shorter line's text the other one has too.
fn alike(old: &str, new: &str) -> f32 {
    let mut counts: HashMap<&str, isize> = HashMap::new();
    let mut sizes = [0, 0];
    for word in tokens(old) {
        *counts.entry(word).or_default() += 1;
        sizes[0] += word.len();
    }
    let mut shared = 0;
    for word in tokens(new) {
        sizes[1] += word.len();
        if let Some(count) = counts.get_mut(word)
            && *count > 0
        {
            *count -= 1;
            shared += word.len();
        }
    }
    let shorter = sizes[0].min(sizes[1]);
    if shorter == 0 { 0. } else { shared as f32 / shorter as f32 }
}

fn tokens(line: &str) -> impl Iterator<Item = &str> {
    let words = line.split(|it: char| !it.is_alphanumeric() && it != '_');
    words.filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words, with the line they are in.
    fn words(patch: &str) -> Vec<String> {
        let lines: Vec<&str> = patch.lines().collect();
        let mut place = HashMap::new();
        let (mut old, mut new) = (0, 0);
        for line in &lines {
            if let Some(starts) = block_start(line) {
                (old, new) = starts;
                continue;
            }
            if !line.starts_with('+') {
                place.insert((false, old), &line[1..]);
                old += 1;
            }
            if !line.starts_with('-') {
                place.insert((true, new), &line[1..]);
                new += 1;
            }
        }
        changed_words(patch)
            .into_iter()
            .map(|it| {
                let sign = if it.is_new { '+' } else { '-' };
                format!("{sign}{} {}", it.line, &place[&(it.is_new, it.line)][it.range])
            })
            .collect()
    }

    #[test]
    fn a_line_goes_with_the_one_it_became_and_not_with_the_next_one() {
        let patch = "@@ -42,3 +42,4 @@ impl Graph\n fn color() {\n-    self.colors[lane]\n\
                     +    // Depois da última, volta à primeira.\n\
                     +    self.colors[lane % self.colors.len()]\n }\n";
        assert_eq!(words(patch), ["+44  % self.colors.len()"]);
    }

    #[test]
    fn each_change_has_its_own_lines() {
        let patch = "@@ -1,3 +1,3 @@\n-let a = 1;\n+let a = 2;\n meio\n-let b = três;\n\
                     +let b = quatro;\n@@ -20 +20 @@\n-fim um\n+fim dois\n";
        let expected = ["-1 1", "+1 2", "-3 três", "+3 quatro", "-20 um", "+20 dois"];
        assert_eq!(words(patch), expected);
    }

    #[test]
    fn different_lines_have_no_words() {
        assert!(words("@@ -1 +1 @@\n-uma coisa\n+outro assunto inteiro\n").is_empty());
        assert!(words("@@ -0,0 +1 @@\n+só entrou\n").is_empty());
    }
}
