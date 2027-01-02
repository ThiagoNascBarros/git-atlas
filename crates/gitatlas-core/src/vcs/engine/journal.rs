//! What was done, in a file with one line for each entry.

use std::{
    collections::HashSet,
    fs::{self, File, Metadata, Permissions},
    io::{self, Write as _},
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{
    super::git::GitError,
    copies::Copies,
    operation::Started,
    runner::Command,
    state::{Delta, State},
};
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
    /// It is the end of an operation: also takes the place of the entries since this one, which are
    /// the middle of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) since: Option<u64>,
    /// There was still something to finish after it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_halfway: bool,
    /// Why Git stopped in the middle, when it was not for a conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
    pub(super) before: String,
    pub(super) after: String,
    pub(super) delta: Delta,
}

#[derive(Debug)]
pub struct Journal {
    file: PathBuf,
    /// About the operation that is halfway.
    started: PathBuf,
    entries: Vec<Entry>,
    /// The size of the file when it was read, to know if another window wrote in it.
    size: Option<u64>,
}

impl Journal {
    pub fn new(folder: &Path) -> Self {
        let (file, started) = (folder.join("journal.jsonl"), folder.join("operation.json"));
        Self { file, started, entries: Vec::new(), size: None }
    }

    /// The operation that this app saw starting or going on. It may be over by now.
    pub fn started(&self) -> Option<Started> {
        serde_json::from_slice(&fs::read(&self.started).ok()?).ok()
    }

    pub fn start(&self, started: &Started) -> io::Result<()> {
        // The new one gets the permissions of this one.
        Self::open(&self.started)?;
        write_atomic(&self.started, &serde_json::to_vec(started)?)
    }

    pub fn end(&self) {
        // One left behind is not taken for another operation.
        fs::remove_file(&self.started).ok();
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries().iter().rfind(|entry| entry.id == id)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn next_id(&self) -> u64 {
        self.entries.last().map_or(1, |entry| entry.id + 1)
    }

    /// The names and the messages in it are not for the other users of the computer.
    fn open(path: &Path) -> io::Result<File> {
        let file = File::options().create(true).append(true).mode(0o600).open(path)?;
        close_to_others(path, &file.metadata()?);
        Ok(file)
    }

    /// Reads the file, if it is not what is in memory.
    pub fn load(&mut self) -> io::Result<()> {
        if let Ok(about) = fs::metadata(&self.file) {
            close_to_others(&self.file, &about);
        }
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
            let mut needed: HashSet<&str> = self.entries.iter().flat_map(copies_of).collect();
            let started = self.started();
            let before = started.as_ref().and_then(|it| it.before.as_ref());
            needed.extend(before.into_iter().flat_map(State::copies));
            copies.clean(&needed);
        } else if let Some(entry) = self.entries.last() {
            let mut file = Self::open(&self.file)?;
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
            if let Some(since) = entry.since {
                while undo.pop_if(|it| it.id >= since).is_some() {}
            }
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
        commands: Vec<Command>,
        is_halfway: bool,
        result: &Result<(), GitError>,
    ) -> Self {
        Self {
            id,
            time: Timestamp::now(),
            kind: EntryKind::Do,
            label,
            commands,
            can_undo: false,
            since: None,
            is_halfway,
            notice: None,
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

    /// What had stopped halfway is over.
    pub fn ends_operation(&self) -> bool {
        self.since.is_some()
    }

    fn copies(&self) -> impl Iterator<Item = &str> {
        self.delta.copies().map(|copy| copy.content.as_str())
    }
}

/// Takes the permissions that only the user should have. Some disks have none, and there it stays.
pub fn close_to_others(path: &Path, about: &Metadata) {
    let mode = about.permissions().mode();
    if mode & 0o077 != 0 {
        fs::set_permissions(path, Permissions::from_mode(mode & 0o700)).ok();
    }
}

fn line(entry: &Entry) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(entry)?;
    line.push(b'\n');
    Ok(line)
}
