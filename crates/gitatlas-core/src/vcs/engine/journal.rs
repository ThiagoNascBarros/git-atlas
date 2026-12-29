//! What was done, in a file with one line for each entry.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Write as _},
    path::PathBuf,
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{super::git::GitError, copies::Copies, runner::Command, state::Delta};
use crate::support::fs::write_atomic;

/// When there are more than the first number, only the second one stays.
const ENTRIES: (usize, usize) = (300, 200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    Do,
    /// Took back the entry with this id.
    Undo(u64),
    /// Did again the entry with this id.
    Redo(u64),
}

/// Why it did not work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub code: String,
    pub text: String,
}

impl From<&GitError> for Failure {
    fn from(error: &GitError) -> Self {
        Self { code: error.code().to_owned(), text: error.to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub time: Timestamp,
    pub kind: EntryKind,
    /// What the user asked for, in their words.
    pub label: String,
    pub commands: Vec<Command>,
    pub can_undo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
    pub(super) before: String,
    pub(super) after: String,
    pub(super) delta: Delta,
}

#[derive(Debug)]
pub struct Journal {
    file: PathBuf,
    entries: Vec<Entry>,
    /// The size of the file when it was read, to know if another window wrote in it.
    size: Option<u64>,
}

impl Journal {
    pub fn new(file: PathBuf) -> Self {
        Self { file, entries: Vec::new(), size: None }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn next_id(&self) -> u64 {
        self.entries.last().map_or(1, |entry| entry.id + 1)
    }

    /// Reads the file, if it is not what is in memory.
    pub fn load(&mut self) -> io::Result<()> {
        let text = match fs::metadata(&self.file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
            Ok(about) if self.size == Some(about.len()) => return Ok(()),
            Ok(_) => fs::read_to_string(&self.file)?,
        };
        self.size = Some(text.len() as u64);
        // A line that a power loss left in half is only history.
        self.entries = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        Ok(())
    }

    pub fn add(&mut self, entry: Entry, copies: &Copies) -> io::Result<()> {
        self.entries.push(entry);
        if self.entries.len() > ENTRIES.0 {
            self.entries.drain(..self.entries.len() - ENTRIES.1);
            let lines: Result<Vec<_>, _> = self.entries.iter().map(line).collect();
            let text = lines?.concat();
            write_atomic(&self.file, &text)?;
            let copies_of = |entry| Entry::copies(entry).collect::<Vec<_>>();
            let needed: HashSet<&str> = self.entries.iter().flat_map(copies_of).collect();
            copies.clean(&needed);
        } else if let Some(entry) = self.entries.last() {
            let mut file = File::options().create(true).append(true).open(&self.file)?;
            // After a line left in half, this one must start on its own.
            let is_whole = fs::read(&self.file)?.last().is_none_or(|byte| *byte == b'\n');
            if !is_whole {
                file.write_all(b"\n")?;
            }
            file.write_all(&line(entry)?)?;
            file.sync_all()?;
        }
        self.size = Some(fs::metadata(&self.file)?.len());
        Ok(())
    }

    /// What can be undone and what can be done again, each with the next one at the end.
    pub fn stacks(&self) -> (Vec<&Entry>, Vec<&Entry>) {
        let (mut undo, mut redo) = (Vec::<&Entry>::new(), Vec::<&Entry>::new());
        for entry in self.entries.iter().filter(|entry| entry.error.is_none()) {
            match entry.kind {
                EntryKind::Do if entry.delta.is_empty() => {}
                EntryKind::Do => {
                    undo.push(entry);
                    redo.clear();
                }
                EntryKind::Undo(id) => redo.extend(undo.pop_if(|it| it.id == id)),
                EntryKind::Redo(id) => undo.extend(redo.pop_if(|it| it.id == id)),
            }
        }
        (undo, redo)
    }
}

impl Entry {
    /// What talked to a server.
    pub(super) fn without_way_back(
        id: u64,
        label: String,
        command: Command,
        result: &Result<(), GitError>,
    ) -> Self {
        Self {
            id,
            time: Timestamp::now(),
            kind: EntryKind::Do,
            label,
            commands: vec![command],
            can_undo: false,
            error: result.as_ref().err().map(Failure::from),
            before: String::new(),
            after: String::new(),
            delta: Delta::default(),
        }
    }

    /// `undo` has something to take back.
    pub fn has_way_back(&self) -> bool {
        self.can_undo && !self.delta.is_empty()
    }

    fn copies(&self) -> impl Iterator<Item = &str> {
        self.delta.copies().map(|copy| copy.content.as_str())
    }
}

fn line(entry: &Entry) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(entry)?;
    line.push(b'\n');
    Ok(line)
}
