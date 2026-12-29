//! Finds commits by what someone remembers of them.
//!
//! Words are looked for in the message, the author and the hash. `autor:`, `arquivo:`, `desde:` and
//! `até:` narrow it, and everything asked for must match.

use std::{
    io::{BufRead as _, BufReader, Read as _},
    ops::Range,
    process::{Child, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use thiserror::Error;

use self::filters::{AUTHOR, FILE, SINCE, UNTIL};
use super::{GitError, Repository, Tips, spawn_error};

/// What each filter is called in the field. The interface writes them for who does not know them.
pub mod filters {
    pub const AUTHOR: &str = "autor:";
    pub const FILE: &str = "arquivo:";
    pub const SINCE: &str = "desde:";
    pub const UNTIL: &str = "até:";
}

/// How many commits to look at between two times that what was found is told.
const BATCH: usize = 5_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Without case or accents.
    words: Vec<String>,
    authors: Vec<String>,
    files: Vec<String>,
    since: Option<Date>,
    until: Option<Date>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("“{0}” não é uma data. Escreva como 31/12/2026.")]
pub struct NotADate(String);

impl SearchQuery {
    pub fn parse(text: &str) -> Result<Self, NotADate> {
        let mut query = Self::default();
        for part in parts(text) {
            let filter = |names: &[&str]| {
                let has = |name: &&str| {
                    let start = part.get(..name.len())?;
                    (fold(start) == fold(name)).then(|| part[name.len()..].to_owned())
                };
                names.iter().find_map(has)
            };
            // A filter still without a value does not hide everything while it is written.
            if let Some(author) = filter(&[AUTHOR]) {
                query.authors.extend(Some(fold(&author)).filter(|it| !it.is_empty()));
            } else if let Some(file) = filter(&[FILE]) {
                query.files.extend(Some(file).filter(|it| !it.is_empty()));
            } else if let Some(date) = filter(&[SINCE]) {
                query.since = date_of(&date)?;
            } else if let Some(date) = filter(&[UNTIL, "ate:"]) {
                query.until = date_of(&date)?;
            } else {
                query.words.push(fold(&part));
            }
        }
        Ok(query)
    }

    /// Nothing was asked for.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Where the words are in a text, in bytes, to mark them.
    pub fn found_in(&self, text: &str) -> Vec<Range<usize>> {
        found(text, &self.words)
    }

    pub fn found_in_author(&self, text: &str) -> Vec<Range<usize>> {
        found(text, &[self.authors.as_slice(), &self.words].concat())
    }

    fn matches(&self, author: &str, time: Timestamp, hash: &str, message: &str) -> bool {
        let (author, message) = (fold(author), fold(message));
        let day = time.to_zoned(TimeZone::system()).date();
        self.words.iter().all(|word| {
            message.contains(word) || author.contains(word) || hash.starts_with(word.as_str())
        }) && self.authors.iter().all(|it| author.contains(it))
            && self.since.is_none_or(|since| day >= since)
            && self.until.is_none_or(|until| day <= until)
    }
}

/// Splits at the spaces, except the ones between quotes.
fn parts(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut in_quotes = false;
    for letter in text.chars() {
        match letter {
            '"' => in_quotes = !in_quotes,
            space if space.is_whitespace() && !in_quotes => parts.push(String::new()),
            letter => parts.last_mut().into_iter().for_each(|part| part.push(letter)),
        }
    }
    parts.retain(|part| !part.is_empty());
    parts
}

fn date_of(text: &str) -> Result<Option<Date>, NotADate> {
    if text.is_empty() {
        return Ok(None);
    }
    let date = ["%d/%m/%Y", "%Y-%m-%d"].iter().find_map(|format| Date::strptime(format, text).ok());
    // `%Y` takes the 26 of 31/12/26 as a year of its own.
    date.filter(|date| date.year() >= 1970).map(Some).ok_or_else(|| NotADate(text.to_owned()))
}

/// Without case or accents, so that "correcao" finds "Correção".
fn fold(text: &str) -> String {
    text.chars().flat_map(fold_letter).collect()
}

fn fold_letter(letter: char) -> impl Iterator<Item = char> {
    letter.to_lowercase().map(|letter| match letter {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    })
}

fn found(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut folded = String::new();
    // Where each byte of the folded text came from.
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for (at, letter) in text.char_indices() {
        for plain in fold_letter(letter) {
            folded.push(plain);
            starts.resize(folded.len(), at);
            ends.resize(folded.len(), at + letter.len_utf8());
        }
    }
    let mut ranges: Vec<Range<usize>> = words
        .iter()
        .flat_map(|word| folded.match_indices(word.as_str()))
        .map(|(at, word)| starts[at]..ends[at + word.len() - 1])
        .collect();
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut apart: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match apart.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => apart.push(range),
        }
    }
    apart
}

/// Stops a search from another thread. Dropping it stops the search too.
#[derive(Debug, Default)]
pub struct Canceller(Arc<Mutex<State>>);

/// The side of a [`Canceller`] that goes with the search.
#[derive(Debug, Clone)]
pub struct Cancelled(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    is_cancelled: bool,
    child: Option<Child>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Canceller {
    pub fn listener(&self) -> Cancelled {
        Cancelled(self.0.clone())
    }
}

impl Drop for Canceller {
    fn drop(&mut self) {
        let mut state = lock(&self.0);
        state.is_cancelled = true;
        if let Some(child) = &mut state.child {
            // It may have just ended by itself. Who runs the search waits for it.
            child.kill().ok();
        }
    }
}

impl Repository {
    /// Looks at every commit of the history, from the newest one, and tells the hashes it finds as it
    /// goes. Ends early, without an error, when cancelled.
    pub fn search(
        &self,
        query: &SearchQuery,
        tips: &Tips,
        head: Option<&str>,
        cancelled: &Cancelled,
        mut tell: impl FnMut(Vec<String>),
    ) -> Result<(), GitError> {
        let mut command = self.command();
        // The names of files are patterns here, and not exact paths.
        command.env("GIT_LITERAL_PATHSPECS", "0");
        command.args(["log", "--date-order", "-z", "--format=%H%x1f%an <%ae>%x1f%at%x1f%B"]);
        command.args(tips.arguments()).args(head).arg("--");
        command.args(query.files.iter().map(|file| format!(":(icase)*{file}*")));
        let mut output = {
            let mut state = lock(&cancelled.0);
            if state.is_cancelled {
                return Ok(());
            }
            let mut child = command
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(spawn_error)?;
            let output = child.stdout.take();
            state.child = Some(child);
            BufReader::new(output.ok_or_else(|| GitError::Unexpected(String::new()))?)
        };
        let mut found = Vec::new();
        let mut record = Vec::new();
        for looked in 1.. {
            record.clear();
            if output.read_until(0, &mut record)? == 0 {
                break;
            }
            let text = String::from_utf8_lossy(record.strip_suffix(&[0]).unwrap_or(&record));
            let mut fields = text.splitn(4, '\u{1f}');
            let mut field = || fields.next().unwrap_or_default();
            let (hash, author, time, message) = (field(), field(), field(), field());
            let time = time.parse().ok().and_then(|time| Timestamp::from_second(time).ok());
            if time.is_some_and(|time| query.matches(author, time, hash, message)) {
                found.push(hash.to_owned());
            }
            if looked % BATCH == 0 && !found.is_empty() {
                tell(std::mem::take(&mut found));
            }
        }
        let (child, is_cancelled) = {
            let mut state = lock(&cancelled.0);
            (state.child.take(), state.is_cancelled)
        };
        let Some(mut child) = child else { return Ok(()) };
        let mut problem = String::new();
        if let Some(mut errors) = child.stderr.take() {
            errors.read_to_string(&mut problem).ok();
        }
        let status = child.wait()?;
        if is_cancelled {
            return Ok(());
        }
        if !status.success() {
            return Err(GitError::Failed(problem.trim().to_owned()));
        }
        if !found.is_empty() {
            tell(found);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Sandbox;
    use super::*;

    fn query(text: &str) -> SearchQuery {
        SearchQuery::parse(text).unwrap()
    }

    /// The subjects of what a search finds.
    fn search(sandbox: &Sandbox, text: &str) -> Vec<String> {
        let mut hashes = Vec::new();
        let canceller = Canceller::default();
        let tell = |found| hashes.extend(found);
        sandbox
            .repository
            .search(&query(text), &Tips::default(), None, &canceller.listener(), tell)
            .unwrap();
        let subject = |hash: String| sandbox.git(&["show", "-s", "--format=%s", &hash]);
        hashes.into_iter().map(|hash| subject(hash).trim().to_owned()).collect()
    }

    fn sandbox() -> Sandbox {
        let sandbox = Sandbox::new();
        sandbox.commit("src/frete.rs", "um\n", "Calcula o frete");
        sandbox.commit("LEIAME.md", "um\n", "Correção do texto\n\nFala do frete também.");
        sandbox.git(&["switch", "-qc", "outra"]);
        sandbox.write("src/Grafo.rs", "um\n");
        sandbox.git(&["add", "."]);
        let author = "--author=Bruno Lima <bruno@example.com>";
        sandbox.git(&["commit", "-qm", "Desenha", author, "--date=2020-05-10T12:00:00"]);
        sandbox.git(&["switch", "-q", "main"]);
        sandbox
    }

    #[test]
    fn finds_by_message_author_and_hash_in_every_branch() {
        let sandbox = sandbox();
        assert_eq!(search(&sandbox, "FRETE"), ["Correção do texto", "Calcula o frete"]);
        assert_eq!(search(&sandbox, "correcao"), ["Correção do texto"]);
        assert_eq!(search(&sandbox, "bruno"), ["Desenha"]);
        let hash = sandbox.git(&["rev-parse", "--short", "outra"]);
        assert_eq!(search(&sandbox, &hash), ["Desenha"]);
        assert!(search(&sandbox, "nada disso").is_empty());
    }

    #[test]
    fn filters_go_together() {
        let sandbox = sandbox();
        assert_eq!(search(&sandbox, "arquivo:grafo"), ["Desenha"]);
        assert_eq!(search(&sandbox, "arquivo:src/"), ["Desenha", "Calcula o frete"]);
        assert_eq!(search(&sandbox, "Arquivo:src/ autor:ana"), ["Calcula o frete"]);
        assert_eq!(search(&sandbox, "autor:\"bruno lima\""), ["Desenha"]);
        assert_eq!(search(&sandbox, "desde:10/05/2020 até:2020-05-10"), ["Desenha"]);
        assert!(search(&sandbox, "ate:09/05/2020").is_empty());
        assert_eq!(search(&sandbox, "frete desde:11/05/2020 texto"), ["Correção do texto"]);
    }

    #[test]
    fn a_filter_without_a_value_asks_for_nothing_and_a_bad_date_says_so() {
        assert!(query(" autor: arquivo: desde: ").is_empty());
        let error = SearchQuery::parse("desde:ontem").unwrap_err();
        assert!(error.to_string().contains("“ontem” não é uma data"));
        assert!(SearchQuery::parse("até:31/12/26").is_err());
    }

    #[test]
    fn tells_where_the_words_are() {
        let marked = |text: &'static str, words: &str| -> Vec<&str> {
            query(words).found_in(text).into_iter().map(|range| &text[range]).collect()
        };
        assert_eq!(marked("Correção da correção", "CORRECAO"), ["Correção", "correção"]);
        assert_eq!(marked("abcd e", "bc abc"), ["abc"]);
        assert_eq!(query("autor:an").found_in_author("Ana").first(), Some(&(0..2)));
    }

    #[test]
    fn a_cancelled_search_finds_nothing() {
        let sandbox = sandbox();
        let canceller = Canceller::default();
        let cancelled = canceller.listener();
        drop(canceller);
        let tell = |_| panic!("cancelled");
        sandbox
            .repository
            .search(&query("frete"), &Tips::default(), None, &cancelled, tell)
            .unwrap();
    }
}
