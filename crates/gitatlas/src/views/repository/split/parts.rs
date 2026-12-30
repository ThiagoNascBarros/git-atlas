//! What goes to the first commit, file by file and piece by piece. No interface.

use gitatlas_core::vcs::{
    engine::Part,
    git::{Change, Lines, Pieces},
};

pub(super) struct FilePart {
    pub change: Change,
    /// `None` until they are read, which only happens when someone looks at the file.
    pub pieces: Option<Pieces>,
    /// For each piece, whether it goes to the first commit. A file that goes whole has only one.
    chosen: Vec<bool>,
}

impl FilePart {
    pub fn new(change: Change) -> Self {
        Self { change, pieces: None, chosen: vec![false] }
    }

    pub fn loaded(&mut self, pieces: Pieces) {
        self.chosen = vec![self.is_all(); pieces.pieces.len().max(1)];
        self.pieces = Some(pieces);
    }

    pub fn has(&self, piece: usize) -> bool {
        self.chosen.get(piece).copied().unwrap_or_default()
    }

    pub fn is_all(&self) -> bool {
        self.chosen.iter().all(|it| *it)
    }

    pub fn is_none(&self) -> bool {
        !self.chosen.contains(&true)
    }

    pub fn toggle_all(&mut self) {
        let goes = !self.is_all();
        self.chosen.fill(goes);
    }

    pub fn toggle(&mut self, piece: usize) {
        if let Some(chosen) = self.chosen.get_mut(piece) {
            *chosen = !*chosen;
        }
    }

    /// `2 de 3 trechos`, when the file is in both commits.
    pub fn count(&self, is_first: bool) -> Option<String> {
        let count = self.chosen.iter().filter(|it| **it == is_first).count();
        let is_in_both = !self.is_all() && !self.is_none();
        is_in_both.then(|| format!("{count} de {} trechos", self.chosen.len()))
    }

    /// What of this file goes to the first commit.
    pub fn part(&self) -> Option<Part> {
        if self.is_none() {
            return None;
        }
        let pieces = self.pieces.as_ref().filter(|_| !self.is_all());
        let lines = pieces.map(|Pieces { patch, pieces }| {
            let mut lines = Lines::default();
            for (piece, _) in pieces.iter().zip(&self.chosen).filter(|(_, goes)| **goes) {
                lines.old.extend(piece.block.old.clone());
                lines.new.extend(piece.block.new.clone());
            }
            (patch.clone(), lines)
        });
        Some(Part { change: self.change.clone(), lines })
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{Block, ChangeKind, Piece};

    use super::*;

    #[test]
    fn a_file_goes_whole_or_in_pieces() {
        let change = Change { path: "a.txt".into(), original: None, kind: ChangeKind::Modified };
        let mut file = FilePart::new(change);
        assert_eq!(file.part(), None);
        file.toggle_all();
        assert_eq!(file.part().unwrap().lines, None);
        let piece =
            |at: usize| Piece { block: Block { old: at..at, new: at..at + 2 }, lines: Vec::new() };
        // What was already chosen is still chosen once the pieces come.
        file.loaded(Pieces { patch: "patch".into(), pieces: vec![piece(1), piece(9)] });
        assert!(file.is_all() && file.count(true).is_none());
        file.toggle(0);
        assert_eq!(file.count(true).as_deref(), Some("1 de 2 trechos"));
        let (patch, lines) = file.part().unwrap().lines.unwrap();
        assert_eq!(
            (patch.as_str(), lines.new.into_iter().collect::<Vec<_>>()),
            ("patch", vec![9, 10])
        );
        file.toggle_all();
        assert!(file.is_all());
        file.toggle_all();
        assert!(file.is_none());
    }
}
