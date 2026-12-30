//! Merging three versions of a file: the base, the one that is checked out and the one that comes
//! in. What only one side changed is taken; what both changed is a conflict, solved by picking
//! sides, by picking lines or by editing the result.

#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeSet, VecDeque},
    ops::Range,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeSide {
    /// "Atual": the version that is checked out.
    Current,
    /// "Entrada": the version being brought in.
    Incoming,
}

/// What the result takes from one side of a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub side: MergeSide,
    /// Counted from the start of the conflict. They keep the order that they have in the side.
    pub lines: BTreeSet<usize>,
}

/// How much of a side the result has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    Nothing,
    Some,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    Same,
    /// Only the current version changed it.
    Current,
    /// Only the incoming version changed it.
    Incoming,
    /// Both made the same change.
    Both,
    Conflict,
}

/// Lines of the versions that belong together, starting at 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub kind: RegionKind,
    pub base: Range<usize>,
    pub current: Range<usize>,
    pub incoming: Range<usize>,
    /// Where it is in the result.
    pub result: Range<usize>,
    /// What was picked for a conflict, in the order it goes to the result: at most one for each
    /// side.
    pub picks: Vec<Pick>,
    /// A conflict whose lines in the result were written by hand, or accepted as they are.
    pub by_hand: bool,
}

impl Region {
    pub fn is_pending(&self) -> bool {
        self.kind == RegionKind::Conflict && self.picks.is_empty() && !self.by_hand
    }

    pub fn side(&self, side: MergeSide) -> Range<usize> {
        match side {
            MergeSide::Incoming => self.incoming.clone(),
            MergeSide::Current => self.current.clone(),
        }
    }

    /// Whether this side is not as the base there.
    pub fn changed_by(&self, side: MergeSide) -> bool {
        match self.kind {
            RegionKind::Same => false,
            RegionKind::Current => side == MergeSide::Current,
            RegionKind::Incoming => side == MergeSide::Incoming,
            RegionKind::Both | RegionKind::Conflict => true,
        }
    }

    pub fn picked(&self, side: MergeSide) -> Picked {
        match self.picks.iter().find(|pick| pick.side == side) {
            None => Picked::Nothing,
            Some(pick) if pick.lines.len() == self.side(side).len() => Picked::All,
            Some(_) => Picked::Some,
        }
    }

    /// Whether the result has this line of the side, counted from the start of the file.
    pub fn has_line(&self, side: MergeSide, line: usize) -> bool {
        let line = line.checked_sub(self.side(side).start);
        let mut picks = self.picks.iter().filter(|pick| pick.side == side);
        line.is_some_and(|line| picks.any(|pick| pick.lines.contains(&line)))
    }

    fn whole(&self, side: MergeSide) -> Pick {
        Pick { side, lines: (0..self.side(side).len()).collect() }
    }
}

/// The three versions and the result. A text is its lines without the endings, so one that ends
/// with a line break has an empty last line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    base: Vec<String>,
    current: Vec<String>,
    incoming: Vec<String>,
    result: Vec<String>,
    regions: Vec<Region>,
}

/// Lines replaced by others.
#[derive(Debug, Clone)]
struct Hunk {
    old: Range<usize>,
    new: Range<usize>,
}

fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

fn hunks(old: &[String], new: &[String]) -> VecDeque<Hunk> {
    let mut hunks: VecDeque<Hunk> = VecDeque::new();
    for block in similar::capture_diff_slices(similar::Algorithm::Myers, old, new) {
        if block.tag() == similar::DiffTag::Equal {
            continue;
        }
        let (old, new) = (block.old_range(), block.new_range());
        match hunks.back_mut() {
            Some(last) if last.old.end == old.start && last.new.end == new.start => {
                last.old.end = old.end;
                last.new.end = new.end;
            }
            _ => hunks.push_back(Hunk { old, new }),
        }
    }
    hunks
}

/// What a side changed in some lines of the base.
struct Changes {
    hunks: VecDeque<Hunk>,
    /// The first line of the side that is not in a region yet, for the same line of the base.
    next: usize,
}

impl Changes {
    fn start(&self) -> Option<usize> {
        self.hunks.front().map(|hunk| hunk.old.start)
    }

    /// Takes the next hunk if it touches `base`, which grows to have it.
    fn take(&mut self, base: &mut Range<usize>) -> Option<Hunk> {
        self.start().filter(|start| *start <= base.end)?;
        let hunk = self.hunks.pop_front()?;
        base.end = base.end.max(hunk.old.end);
        Some(hunk)
    }

    /// The lines of the side for the next `count` lines of the base, changed by `taken`.
    fn advance(&mut self, count: usize, taken: &[Hunk]) -> Range<usize> {
        let removed: usize = taken.iter().map(|hunk| hunk.old.len()).sum();
        let added: usize = taken.iter().map(|hunk| hunk.new.len()).sum();
        let start = self.next;
        self.next += count + added - removed;
        start..self.next
    }
}

/// Without spaces, for comparing lines when they do not matter.
fn keys(lines: &[String], ignore_space: bool) -> Vec<String> {
    match ignore_space {
        true => lines.iter().map(|line| line.split_whitespace().collect()).collect(),
        false => lines.to_vec(),
    }
}

impl Merge {
    /// The same regions as `git merge-file --diff3`. With `ignore_space`, a change only in spaces
    /// is no change.
    pub fn new(base: &str, current: &str, incoming: &str, ignore_space: bool) -> Self {
        let [base, current, incoming] = [base, current, incoming].map(lines);
        let base_keys = keys(&base, ignore_space);
        let current_keys = keys(&current, ignore_space);
        let incoming_keys = keys(&incoming, ignore_space);
        let mut ours = Changes { hunks: hunks(&base_keys, &current_keys), next: 0 };
        let mut theirs = Changes { hunks: hunks(&base_keys, &incoming_keys), next: 0 };
        let mut merge = Self { base, current, incoming, result: Vec::new(), regions: Vec::new() };
        let mut done = 0;
        while let Some(start) = ours.start().into_iter().chain(theirs.start()).min() {
            merge.push(RegionKind::Same, done..start, &mut ours, &mut theirs, [&[], &[]]);
            let mut range = start..start;
            let (mut from_ours, mut from_theirs) = (Vec::new(), Vec::new());
            loop {
                let ours = ours.take(&mut range);
                let theirs = theirs.take(&mut range);
                if ours.is_none() && theirs.is_none() {
                    break;
                }
                from_ours.extend(ours);
                from_theirs.extend(theirs);
            }
            let kind = match (&from_ours[..], &from_theirs[..]) {
                (_, []) => RegionKind::Current,
                ([], _) => RegionKind::Incoming,
                ([ours], [theirs])
                    if ours.old == theirs.old
                        && current_keys[ours.new.clone()] == incoming_keys[theirs.new.clone()] =>
                {
                    RegionKind::Both
                }
                _ => RegionKind::Conflict,
            };
            done = range.end;
            merge.push(kind, range, &mut ours, &mut theirs, [&from_ours, &from_theirs]);
        }
        merge.push(RegionKind::Same, done..merge.base.len(), &mut ours, &mut theirs, [&[], &[]]);
        merge
    }

    fn push(
        &mut self,
        kind: RegionKind,
        base: Range<usize>,
        ours: &mut Changes,
        theirs: &mut Changes,
        taken: [&[Hunk]; 2],
    ) {
        let current = ours.advance(base.len(), taken[0]);
        let incoming = theirs.advance(base.len(), taken[1]);
        if base.is_empty() && current.is_empty() && incoming.is_empty() {
            return;
        }
        let text = match kind {
            RegionKind::Same | RegionKind::Current | RegionKind::Both => {
                &self.current[current.clone()]
            }
            RegionKind::Incoming => &self.incoming[incoming.clone()],
            // Until a side is picked, the result has what there was before.
            RegionKind::Conflict => &self.base[base.clone()],
        };
        let start = self.result.len();
        self.result.extend_from_slice(text);
        let result = start..self.result.len();
        let region =
            Region { kind, base, current, incoming, result, picks: Vec::new(), by_hand: false };
        self.regions.push(region);
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub fn base(&self) -> &[String] {
        &self.base
    }

    pub fn side(&self, side: MergeSide) -> &[String] {
        match side {
            MergeSide::Current => &self.current,
            MergeSide::Incoming => &self.incoming,
        }
    }

    /// The conflicts and their places in [`Self::regions`].
    pub fn conflicts(&self) -> impl Iterator<Item = (usize, &Region)> {
        let regions = self.regions.iter().enumerate();
        regions.filter(|(_, region)| region.kind == RegionKind::Conflict)
    }

    /// How many conflicts wait for a decision.
    pub fn pending(&self) -> usize {
        self.regions.iter().filter(|region| region.is_pending()).count()
    }

    pub fn text(&self) -> String {
        self.result.join("\n")
    }

    fn lines_of(&self, region: &Region, picks: &[Pick]) -> Vec<String> {
        if picks.is_empty() {
            return self.base[region.base.clone()].to_vec();
        }
        let lines = picks.iter().flat_map(|pick| {
            let side = &self.side(pick.side)[region.side(pick.side)];
            pick.lines.iter().filter_map(|line| side.get(*line))
        });
        lines.cloned().collect()
    }

    /// Fills a conflict with these lines. Without any, it goes back to waiting.
    fn pick(&mut self, index: usize, picks: Vec<Pick>) {
        let Some(region) = self.regions.get(index) else { return };
        if region.kind != RegionKind::Conflict {
            return;
        }
        let lines = self.lines_of(region, &picks);
        let (range, count) = (region.result.clone(), lines.len());
        self.result.splice(range.clone(), lines);
        let region = &mut self.regions[index];
        region.picks = picks;
        region.by_hand = false;
        region.result.end = range.start + count;
        for region in &mut self.regions[index + 1..] {
            region.result.start = region.result.start - range.len() + count;
            region.result.end = region.result.end - range.len() + count;
        }
    }

    /// Adds a whole side, or takes it away if it is all there. The side picked first comes first.
    pub fn toggle(&mut self, index: usize, side: MergeSide) {
        let Some(region) = self.regions.get(index) else { return };
        let mut picks = region.picks.clone();
        let whole = region.whole(side);
        match picks.iter().position(|pick| pick.side == side) {
            Some(at) if picks[at] == whole => drop(picks.remove(at)),
            Some(at) => picks[at] = whole,
            None => picks.push(whole),
        }
        self.pick(index, picks);
    }

    /// Adds or takes away one line of a side, counted from the start of the file.
    pub fn toggle_line(&mut self, index: usize, side: MergeSide, line: usize) {
        let Some(region) = self.regions.get(index) else { return };
        if !region.side(side).contains(&line) {
            return;
        }
        let line = line - region.side(side).start;
        let mut picks = region.picks.clone();
        let at = picks.iter().position(|pick| pick.side == side).unwrap_or_else(|| {
            picks.push(Pick { side, lines: BTreeSet::new() });
            picks.len() - 1
        });
        if !picks[at].lines.remove(&line) {
            picks[at].lines.insert(line);
        }
        if picks[at].lines.is_empty() {
            picks.remove(at);
        }
        self.pick(index, picks);
    }

    /// Fills every conflict with one side.
    pub fn pick_all(&mut self, side: MergeSide) {
        for index in 0..self.regions.len() {
            self.pick(index, vec![self.regions[index].whole(side)]);
        }
    }

    /// Accepts what the result has for a waiting conflict, or puts it back to waiting.
    pub fn toggle_by_hand(&mut self, index: usize) {
        let Some(region) = self.regions.get_mut(index) else { return };
        if region.is_pending() {
            region.by_hand = true;
        } else if region.kind == RegionKind::Conflict {
            region.by_hand = false;
            region.picks.clear();
        }
    }

    /// The result was edited. A conflict whose lines changed becomes solved by hand, unless they
    /// are again what some picks give.
    pub fn set_text(&mut self, text: &str) {
        let new = lines(text);
        let mut touched = Vec::new();
        // From the end, so that the lines before keep their numbers.
        for hunk in hunks(&self.result, &new).iter().rev() {
            touched.extend(self.move_lines(&hunk.old, hunk.new.len()));
        }
        self.result = new;
        for index in touched {
            self.recognize(index);
        }
    }

    /// Lines were replaced: gives the new ones to a region. Returns the conflicts they were in.
    fn move_lines(&mut self, old: &Range<usize>, added: usize) -> Vec<usize> {
        let hit = |region: &Region| match old.is_empty() {
            true => region.result.start <= old.start && old.start <= region.result.end,
            false => region.result.start < old.end && old.start < region.result.end,
        };
        let mut hits: Vec<_> =
            (0..self.regions.len()).filter(|index| hit(&self.regions[*index])).collect();
        let is_conflict = |index: &usize| self.regions[*index].kind == RegionKind::Conflict;
        let Some(owner) = hits.iter().copied().find(is_conflict).or(hits.first().copied()) else {
            return Vec::new();
        };
        if old.is_empty() {
            // New lines between two regions belong to only one of them.
            hits = vec![owner];
        }
        let mut start = hits.first().map_or(0, |index| self.regions[*index].result.start);
        for (index, region) in self.regions.iter_mut().enumerate().skip(hits[0]) {
            let range = region.result.clone();
            let removed = range.end.min(old.end).saturating_sub(range.start.max(old.start));
            let count = range.len() - removed + if index == owner { added } else { 0 };
            region.result = start..start + count;
            start += count;
        }
        let is_conflict = |index: &usize| self.regions[*index].kind == RegionKind::Conflict;
        hits.retain(is_conflict);
        hits
    }

    fn recognize(&mut self, index: usize) {
        use MergeSide::{Current, Incoming};
        let region = &self.regions[index];
        let written = &self.result[region.result.clone()];
        let [current, incoming] = [Current, Incoming].map(|side| region.whole(side));
        let known = [
            region.picks.clone(),
            vec![],
            vec![current.clone()],
            vec![incoming.clone()],
            vec![current.clone(), incoming.clone()],
            vec![incoming, current],
        ];
        let picks = known.into_iter().find(|picks| self.lines_of(region, picks) == written);
        let picks = picks.or_else(|| self.some_lines(region, written, [Current, Incoming]));
        let picks = picks.or_else(|| self.some_lines(region, written, [Incoming, Current]));
        let region = &mut self.regions[index];
        region.by_hand = picks.is_none();
        region.picks = picks.unwrap_or_default();
    }

    /// The lines that give this text, if they are all from these sides and in this order.
    fn some_lines(
        &self,
        region: &Region,
        written: &[String],
        sides: [MergeSide; 2],
    ) -> Option<Vec<Pick>> {
        let mut written = written.iter().peekable();
        let mut picks = Vec::new();
        for side in sides {
            let mut lines = BTreeSet::new();
            for (at, line) in self.side(side)[region.side(side)].iter().enumerate() {
                if written.next_if_eq(&line).is_some() {
                    lines.insert(at);
                }
            }
            if !lines.is_empty() {
                picks.push(Pick { side, lines });
            }
        }
        (written.next().is_none() && !picks.is_empty()).then_some(picks)
    }

    /// The result with Git's markers around what still waits, as `git merge-file --diff3` writes.
    pub fn marked_text(&self, current: &str, base: &str, incoming: &str) -> String {
        let mut lines = Vec::new();
        for region in &self.regions {
            if !region.is_pending() {
                lines.extend_from_slice(&self.result[region.result.clone()]);
                continue;
            }
            lines.push(format!("<<<<<<< {current}"));
            lines.extend_from_slice(&self.current[region.current.clone()]);
            lines.push(format!("||||||| {base}"));
            lines.extend_from_slice(&self.base[region.base.clone()]);
            lines.push("=======".to_owned());
            lines.extend_from_slice(&self.incoming[region.incoming.clone()]);
            lines.push(format!(">>>>>>> {incoming}"));
        }
        lines.join("\n")
    }

    /// Goes on from a file that may be partly solved already. A file whose markers are not around
    /// these conflicts says nothing, and the merge starts over.
    pub fn resume(&mut self, text: &str) {
        let Some((text, marked)) = self.without_markers(text) else { return };
        self.set_text(&text);
        // One without markers was accepted, even if it is as it was in the base.
        for (index, region) in self.regions.iter_mut().enumerate() {
            region.by_hand |= region.is_pending() && !marked.contains(&index);
        }
    }

    /// The text with each marked conflict as the result shows one that waits, and which they are.
    fn without_markers(&self, text: &str) -> Option<(String, BTreeSet<usize>)> {
        #[derive(PartialEq)]
        enum Part {
            Outside,
            Current,
            Base,
            Incoming,
        }
        let mut part = Part::Outside;
        let (mut ours, mut theirs, mut found) = (Vec::new(), Vec::new(), Vec::new());
        let mut conflicts = self.conflicts();
        let mut marked = BTreeSet::new();
        for line in text.split('\n') {
            match part {
                Part::Outside if line.starts_with("<<<<<<< ") => part = Part::Current,
                Part::Outside => found.push(line),
                Part::Current if line.starts_with("|||||||") => part = Part::Base,
                Part::Current | Part::Base if line == "=======" => part = Part::Incoming,
                Part::Current => ours.push(line),
                Part::Base => {}
                Part::Incoming if line.starts_with(">>>>>>> ") => {
                    let (index, region) = conflicts.find(|(_, region)| {
                        self.current[region.current.clone()] == ours[..]
                            && self.incoming[region.incoming.clone()] == theirs[..]
                    })?;
                    found.extend(self.base[region.base.clone()].iter().map(String::as_str));
                    marked.insert(index);
                    ours.clear();
                    theirs.clear();
                    part = Part::Outside;
                }
                Part::Incoming => theirs.push(line),
            }
        }
        (part == Part::Outside).then(|| (found.join("\n"), marked))
    }
}
