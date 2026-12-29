//! Runs Git while someone watches what the hooks of the repository do.

use std::{
    fs::File,
    io::{self, Read as _, Write as _},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::retry_on_intr,
    process::Pid,
};
use serde::Deserialize;

use super::{Cancel, GitError, spawn_error};

/// How often to look for a hook that says nothing.
const LOOK: Duration = Duration::from_millis(100);

/// What happened with a hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookNews {
    Started(String),
    /// A line.
    Said(String),
    Ended,
}

/// How a command with hooks talks to who asked for it.
pub struct Watcher {
    pub cancel: Cancel,
    pub tell: Box<dyn Fn(HookNews) + Send + Sync>,
}

impl Default for Watcher {
    fn default() -> Self {
        Self { cancel: Cancel::default(), tell: Box::new(|_| {}) }
    }
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub code: Option<i32>,
    /// Everything that Git and the hooks said, without colors.
    pub said: String,
    /// The hook that said no, and how it ended.
    pub refused: Option<(String, i32)>,
}

impl Watcher {
    /// In a session of its own, so that stopping it also stops what the hooks started, and so that
    /// nothing asks in the terminal the app came from.
    pub(crate) fn run(&self, git: &Command, input: &[u8]) -> Result<Ended, GitError> {
        // Git tells here when each hook starts and ends. Older ones than 2.22 do not.
        let events = tempfile::NamedTempFile::new()?;
        let mut command = Command::new("setsid");
        command.arg("--wait").arg(git.get_program()).args(git.get_args());
        for (name, value) in git.get_envs() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command.env("GIT_TRACE2_EVENT", events.path());
        command.current_dir(git.get_current_dir().unwrap_or(Path::new("/")));
        let (reader, writer) = io::pipe()?;
        command.stdin(Stdio::piped()).stdout(writer.try_clone()?).stderr(writer);
        let mut child = self.cancel.with(|running| {
            if running.stopped.is_some() {
                return Err(GitError::Cancelled);
            }
            let child = command.spawn().map_err(spawn_error)?;
            running.group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
            Ok(child)
        })?;
        // It holds the writing side, and the reading only ends when nobody does.
        drop(command);
        if let Some(mut stdin) = child.stdin.take() {
            let input = input.to_vec();
            // If Git left without reading it all, its answer tells why.
            thread::spawn(move || stdin.write_all(&input).ok());
        }
        let mut trace = Trace::new(events.reopen()?);
        let (mut said, mut told) = (Vec::new(), 0);
        let has_ended = || Ok(child.try_wait()?.is_some());
        hear(reader, has_ended, |chunk| {
            trace.look().into_iter().for_each(&self.tell);
            said.extend_from_slice(chunk);
            let end = chunk.iter().rposition(|byte| *byte == b'\n');
            if let Some(end) = end.map(|end| said.len() - chunk.len() + end + 1) {
                let lines = said.get(told..end).unwrap_or_default();
                for line in plain(&String::from_utf8_lossy(lines)).lines() {
                    (self.tell)(HookNews::Said(line.to_owned()));
                }
                told = end;
            }
        })?;
        let status = child.wait()?;
        trace.look().into_iter().for_each(&self.tell);
        let stopped = self.cancel.with(|running| {
            running.group = None;
            running.stopped.is_some()
        });
        if stopped && !status.success() {
            return Err(GitError::Cancelled);
        }
        let refused = trace.refused.filter(|_| !status.success());
        Ok(Ended { code: status.code(), said: plain(&String::from_utf8_lossy(&said)), refused })
    }
}

/// Gives what comes, and from time to time nothing, until who writes has ended.
fn hear(
    mut reader: io::PipeReader,
    mut has_ended: impl FnMut() -> io::Result<bool>,
    mut heard: impl FnMut(&[u8]),
) -> io::Result<()> {
    let mut bytes = [0; 4096];
    loop {
        // Before looking, as what it wrote until the end is then already here.
        let is_over = has_ended()?;
        if has_something(&reader, if is_over { Duration::ZERO } else { LOOK })? {
            match reader.read(&mut bytes)? {
                0 => return Ok(()),
                count => heard(bytes.get(..count).unwrap_or_default()),
            }
            continue;
        }
        heard(&[]);
        // A hook may leave something running that never lets go of the output.
        if is_over {
            return Ok(());
        }
    }
}

/// To read, even if it is only the end.
fn has_something(reader: &io::PipeReader, wait: Duration) -> io::Result<bool> {
    let wait = Timespec::try_from(wait).map_err(io::Error::other)?;
    let mut waiting = [PollFd::new(reader, PollFlags::IN)];
    Ok(retry_on_intr(|| poll(&mut waiting, Some(&wait)))? > 0)
}

/// Follows the events that Git writes with `GIT_TRACE2_EVENT`.
#[derive(Debug, Default)]
struct Trace {
    file: Option<File>,
    pending: Vec<u8>,
    /// The Git that was asked, as the hooks may run others.
    session: Option<String>,
    running: Option<(u64, String)>,
    refused: Option<(String, i32)>,
}

#[derive(Debug, Deserialize)]
struct Event {
    event: String,
    sid: String,
    child_id: Option<u64>,
    child_class: Option<String>,
    hook_name: Option<String>,
    code: Option<i32>,
}

impl Trace {
    fn new(file: File) -> Self {
        Self { file: Some(file), ..Self::default() }
    }

    /// What happened since the last look.
    fn look(&mut self) -> Vec<HookNews> {
        if let Some(file) = &mut self.file {
            file.read_to_end(&mut self.pending).ok();
        }
        let Some(end) = self.pending.iter().rposition(|byte| *byte == b'\n') else {
            return Vec::new();
        };
        let rest = self.pending.split_off(end + 1);
        let lines = std::mem::replace(&mut self.pending, rest);
        String::from_utf8_lossy(&lines).lines().filter_map(|line| self.read(line)).collect()
    }

    /// `None` for what is not about a hook.
    fn read(&mut self, line: &str) -> Option<HookNews> {
        let event: Event = serde_json::from_str(line).ok()?;
        if *self.session.get_or_insert_with(|| event.sid.clone()) != event.sid {
            return None;
        }
        match event.event.as_str() {
            "child_start" if event.child_class.as_deref() == Some("hook") => {
                let name = event.hook_name?;
                self.running = Some((event.child_id?, name.clone()));
                Some(HookNews::Started(name))
            }
            "child_exit" => {
                let (_, name) = self.running.take_if(|(id, _)| Some(*id) == event.child_id)?;
                if let Some(code) = event.code.filter(|code| *code != 0) {
                    self.refused = Some((name, code));
                }
                Some(HookNews::Ended)
            }
            _ => None,
        }
    }
}

/// As a terminal would leave it: without colors, and with only the last text of each line.
fn plain(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '\u{1b}' {
            clean.push(letter);
            continue;
        }
        match letters.next() {
            // `[1;31m`: ends with a letter.
            Some('[') => drop(letters.find(|it| ('@'..='~').contains(it))),
            // Links and titles: end with a bell, or with another escape and a bar.
            Some(']') => {
                let end = letters.find(|it| matches!(it, '\u{7}' | '\u{1b}'));
                end.filter(|end| *end == '\u{1b}').and_then(|_| letters.next());
            }
            _ => {}
        }
    }
    let last = |line: &str| {
        let (line, end) = line.strip_suffix('\n').map_or((line, ""), |line| (line, "\n"));
        let line = line.trim_end_matches('\r');
        line.rsplit('\r').next().unwrap_or_default().to_owned() + end
    };
    clean.split_inclusive('\n').map(last).collect()
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        thread,
        time::{Duration, Instant},
    };

    use super::super::testing::{Sandbox, script};
    use super::*;

    #[test]
    fn knows_the_hooks_from_what_git_writes() {
        let mut trace = Trace::default();
        let mut read = |line: &str| trace.read(line);
        assert_eq!(read(r#"{"event":"version","sid":"a/b"}"#), None);
        let start = r#"{"event":"child_start","sid":"a/b","child_id":3,"child_class":"hook","hook_name":"pre-commit"}"#;
        assert_eq!(read(start), Some(HookNews::Started("pre-commit".into())));
        // What the hook runs is also Git.
        assert_eq!(read(&start.replace("a/b", "a/b/c")), None);
        assert_eq!(read(r#"{"event":"child_exit","sid":"a/b","child_id":2,"code":9}"#), None);
        let exit = r#"{"event":"child_exit","sid":"a/b","child_id":3,"code":4}"#;
        assert_eq!(read(exit), Some(HookNews::Ended));
        assert_eq!(read("não é JSON"), None);
        assert_eq!(trace.refused, Some(("pre-commit".to_owned(), 4)));
    }

    #[test]
    fn leaves_only_what_someone_would_read() {
        assert_eq!(plain("\u{1b}[1;31merro\u{1b}[0m: a\n"), "erro: a\n");
        assert_eq!(plain("10%\r50%\r100%\nfim"), "100%\nfim");
        assert_eq!(plain("linha\r\n\r\noutra\r\n"), "linha\n\noutra\n");
        assert_eq!(plain("\u{1b}]8;;http://x\u{7}aqui\u{1b}]8;;\u{7}"), "aqui");
    }

    /// Commits with this as the `pre-commit`.
    fn commit(hook: &str, watcher: &Watcher) -> (Sandbox, Result<Ended, GitError>) {
        let sandbox = Sandbox::new();
        sandbox.write("a.txt", "um\n");
        sandbox.git(&["add", "a.txt"]);
        script(&sandbox.path().join(".git/hooks/pre-commit"), hook);
        let mut git = sandbox.repository.command();
        git.args(["commit", "-q", "-F", "-"]);
        let ended = watcher.run(&git, b"Um");
        (sandbox, ended)
    }

    #[test]
    fn tells_what_the_hook_says_while_it_runs() {
        let news = Arc::new(Mutex::new(Vec::new()));
        let seen = news.clone();
        let started = Instant::now();
        let watcher = Watcher {
            tell: Box::new(move |it| seen.lock().unwrap().push((started.elapsed(), it))),
            ..Watcher::default()
        };
        let hook = "echo um; echo dois >&2; git status --short; sleep 1; echo três";
        let (sandbox, ended) = commit(hook, &watcher);
        let ended = ended.unwrap();
        assert_eq!((ended.code, ended.refused), (Some(0), None));
        assert_eq!(ended.said, "um\ndois\nA  a.txt\ntrês\n");
        assert_eq!(sandbox.git(&["log", "-1", "--format=%s"]), "Um\n");
        let news = news.lock().unwrap();
        assert!(news.iter().any(|(_, it)| *it == HookNews::Ended));
        let news: Vec<_> = news.iter().filter(|(_, it)| *it != HookNews::Ended).collect();
        let what: Vec<_> = news.iter().map(|(_, it)| it.clone()).collect();
        let said = |text: &str| HookNews::Said(text.to_owned());
        let expected = [
            HookNews::Started("pre-commit".into()),
            said("um"),
            said("dois"),
            said("A  a.txt"),
            said("três"),
        ];
        assert_eq!(what, expected);
        // The first ones did not wait for the end.
        assert!(news[4].0 - news[3].0 > Duration::from_millis(600));
    }

    #[test]
    fn hears_what_was_said_right_before_the_end() {
        let (reader, mut writer) = io::pipe().unwrap();
        let mut said = Vec::new();
        // It still holds the writing side, as something that a hook left running.
        let mut last = Some(b"fim\n");
        let has_ended = || last.take().map_or(Ok(true), |it| writer.write_all(it).map(|()| true));
        hear(reader, has_ended, |chunk| said.extend_from_slice(chunk)).unwrap();
        assert_eq!(said, b"fim\n");
    }

    #[test]
    fn tells_which_hook_said_no() {
        let (sandbox, ended) = commit("echo não; exit 3", &Watcher::default());
        let ended = ended.unwrap();
        assert_eq!(ended.refused, Some(("pre-commit".to_owned(), 3)));
        assert_eq!((ended.code, ended.said.as_str()), (Some(1), "não\n"));
        assert!(!sandbox.repository.status().unwrap().has_commits);
    }

    #[test]
    fn a_hook_can_be_stopped() {
        let watcher = Watcher::default();
        let cancel = watcher.cancel.clone();
        let stops = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            cancel.cancel();
        });
        let started = Instant::now();
        let (sandbox, ended) = commit("sleep 60", &watcher);
        assert_eq!(ended.unwrap_err().code(), "cancelled");
        assert!(started.elapsed() < Duration::from_secs(20));
        stops.join().unwrap();
        // Git cleaned up after itself.
        assert!(!sandbox.path().join(".git/index.lock").exists());
    }

    #[test]
    fn something_that_a_hook_leaves_running_does_not_hold_it() {
        let started = Instant::now();
        let (_sandbox, ended) = commit("sleep 30 &\necho pronto", &Watcher::default());
        assert_eq!(ended.unwrap().said, "pronto\n");
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}
