//! What talks to a server: it tells its progress, can be cancelled and does not wait forever.

use std::{
    io::{self, Read as _},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

use rustix::process::{Pid, Signal, kill_process_group};

use super::{
    Askpass, GitError,
    askpass::ask_nothing,
    lacks_lfs,
    progress::{Lines, Progress},
    spawn,
};

/// How long the programs have to clean up after being asked to stop.
const GRACE: Duration = Duration::from_secs(3);
/// How long Git may say nothing. The hooks that check what is sent may take minutes.
const SILENCE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    Cancelled,
    Silent,
}

/// Stops the operation it was given to.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<Mutex<Running>>);

#[derive(Debug, Default)]
pub(super) struct Running {
    pub stopped: Option<Reason>,
    /// The group with Git and what it started.
    pub group: Option<Pid>,
}

impl Cancel {
    pub(super) fn with<R>(&self, act: impl FnOnce(&mut Running) -> R) -> R {
        act(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Does nothing to an operation that ended.
    pub fn cancel(&self) {
        self.stop(Reason::Cancelled);
    }

    fn stop(&self, reason: Reason) {
        let group = self.with(|running| {
            running.stopped.get_or_insert(reason);
            running.group.inspect(|group| {
                kill_process_group(*group, Signal::TERM).ok();
            })
        });
        let Some(group) = group else { return };
        let this = self.clone();
        thread::spawn(move || {
            thread::sleep(GRACE);
            this.with(|running| {
                if running.group == Some(group) {
                    kill_process_group(group, Signal::KILL).ok();
                }
            });
        });
    }
}

/// How an operation talks to who asked for it.
pub struct Network {
    pub cancel: Cancel,
    /// Without it, what needs a password fails.
    pub askpass: Option<Askpass>,
    pub on_progress: Box<dyn Fn(Progress) + Send + Sync>,
    silence: Duration,
}

impl Network {
    pub fn new(cancel: Cancel, on_progress: impl Fn(Progress) + Send + Sync + 'static) -> Self {
        Self { cancel, askpass: None, on_progress: Box::new(on_progress), silence: SILENCE }
    }

    /// Progress goes nowhere and nothing can be asked.
    pub fn silent() -> Self {
        Self::new(Cancel::default(), |_| {})
    }

    fn is_with_user(&self) -> bool {
        self.askpass.as_ref().is_some_and(|askpass| askpass.is_with_user(self.silence))
    }

    /// Runs Git in a session of its own: nothing it starts can ask in the terminal the app came from.
    pub(crate) fn run(&self, git: &Command) -> Result<(), GitError> {
        // A server that goes silent does not hold the operation forever.
        let limits = ["-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=60"];
        let (status, said) = self.listen(git, &limits)?;
        // For Git that is not a failure.
        let is_gone = |line: &String| line.contains("deleting a non-existent ref");
        match status.success() {
            true if said.iter().any(is_gone) => Err(GitError::AlreadyGone),
            true => Ok(()),
            false => Err(explain(&said)),
        }
    }

    /// Runs another program the same way, and tells how it ended and what it said.
    pub(crate) fn listen(
        &self,
        program: &Command,
        first: &[&str],
    ) -> Result<(ExitStatus, Vec<String>), GitError> {
        let mut detached = Command::new("setsid");
        detached.arg("--wait").arg(program.get_program()).args(first).args(program.get_args());
        for (name, value) in program.get_envs() {
            match value {
                Some(value) => detached.env(name, value),
                None => detached.env_remove(name),
            };
        }
        // The progress and the reasons for a failure are recognized by their text.
        detached.env("LC_ALL", "C.UTF-8").env_remove("LANGUAGE").stdin(Stdio::null());
        // Git LFS only tells it to terminals.
        detached.env("GIT_LFS_FORCE_PROGRESS", "1");
        detached.current_dir(program.get_current_dir().unwrap_or(Path::new("/")));
        match &self.askpass {
            Some(askpass) => askpass.apply(&mut detached),
            None => ask_nothing(&mut detached),
        }
        let (mut reader, writer) = io::pipe()?;
        detached.stdout(writer.try_clone()?).stderr(writer);
        let mut child = self.cancel.with(|running| {
            if running.stopped.is_some() {
                return Err(GitError::Cancelled);
            }
            let child = spawn(&mut detached)?;
            running.group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
            Ok(child)
        })?;
        // It holds the writing side, and the reading only ends when nobody does.
        drop(detached);

        let mut said = Vec::new();
        thread::scope(|scope| {
            let (alive, heard) = mpsc::channel();
            scope.spawn(move || {
                loop {
                    match heard.recv_timeout(self.silence) {
                        Ok(()) => {}
                        // It is the user who is taking long.
                        Err(mpsc::RecvTimeoutError::Timeout) if self.is_with_user() => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => self.cancel.stop(Reason::Silent),
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            });
            let mut lines = Lines::default();
            let mut bytes = [0; 4096];
            let mut keep = |line: String| match Progress::parse(&line) {
                Some(progress) => (self.on_progress)(progress),
                None => said.push(line),
            };
            while let Ok(count @ 1..) = reader.read(&mut bytes) {
                alive.send(()).ok();
                lines.push(bytes.get(..count).unwrap_or_default()).into_iter().for_each(&mut keep);
            }
            lines.finish().into_iter().for_each(&mut keep);
        });
        let status = child.wait();
        let stopped = self.cancel.with(|running| {
            running.group = None;
            running.stopped
        });
        let status = status?;
        match stopped.filter(|_| !status.success()) {
            Some(Reason::Cancelled) => Err(GitError::Cancelled),
            Some(Reason::Silent) => Err(GitError::TimedOut),
            None => Ok((status, said)),
        }
    }
}

/// The common reasons for a failure, or what Git said.
pub(crate) fn explain(said: &[String]) -> GitError {
    let text = said.join("\n");
    let has = |part: &str| text.contains(part);
    let any = |parts: &[&str]| parts.iter().any(|part| text.contains(part));
    if has("Clone succeeded, but checkout failed") {
        GitError::FilesMissing(answer(said))
    } else if has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        GitError::ServerChanged
    } else if lacks_lfs(&text) {
        GitError::LfsMissing
    } else if any(&["remote missing object", "Object does not exist on the server"]) {
        GitError::ContentMissing
    } else if has("Host key verification failed") {
        GitError::ServerUnknown
    } else if has("(stale info)") {
        GitError::LeaseBroken
    } else if any(&["(fetch first)", "(non-fast-forward)"]) {
        GitError::PushRejected
    } else if has("[remote rejected]") {
        GitError::PushRefused(answer(said))
    } else if any(&[
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "Permission denied",
        "The requested URL returned error: 403",
        "Authentication required",
    ]) {
        GitError::AccessDenied
    } else if any(&[
        "Could not resolve host",
        "Failed to connect",
        "Couldn't connect to server",
        "Connection refused",
        "Connection timed out",
        "Connection reset",
        "Network is unreachable",
        "No route to host",
        "unable to connect to",
    ]) {
        GitError::Unreachable
    } else if any(&["Operation too slow", "Operation timed out"]) {
        GitError::TimedOut
    } else if any(&[
        "does not appear to be a git repository",
        "Repository not found",
        "' not found",
        "does not exist",
    ]) {
        GitError::RepositoryMissing
    } else {
        GitError::Failed(answer(said))
    }
}

/// Without what Git suggests to type, that is not for who is in a window, nor how the sending went.
fn answer(said: &[String]) -> String {
    let lines = said.iter().map(|line| line.trim_start_matches("remote: ").trim_end());
    let is_useful = |line: &&str| {
        let others = [
            "hint:",
            "To ",
            "Cloning into",
            "error: failed to push",
            "Errors logged to",
            "Use `git",
            "Delta compression",
            "done.",
            "warning: Clone succeeded",
            "You can inspect what was checked out",
            "and retry with ",
        ];
        !others.iter().any(|it| line.starts_with(it))
            && !(line.starts_with("Total ") && line.contains(" (delta "))
            && !line.is_empty()
    };
    lines.filter(is_useful).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{
        super::{ask, testing::Sandbox},
        *,
    };

    fn code(text: &str) -> &'static str {
        explain(&text.lines().map(str::to_owned).collect::<Vec<_>>()).code()
    }

    #[test]
    fn failures_are_explained() {
        for (said, expected) in [
            ("fatal: Authentication failed for 'https://x/'", "access-denied"),
            ("git@github.com: Permission denied (publickey).", "access-denied"),
            ("fatal: unable to access 'https://x/': Could not resolve host: x", "unreachable"),
            ("ssh: connect to host x port 22: Connection refused", "unreachable"),
            (
                "ERROR: Repository not found.\nfatal: Could not read from remote",
                "repository-missing",
            ),
            ("fatal: '/x' does not appear to be a git repository", "repository-missing"),
            ("Host key verification failed.", "server-unknown"),
            ("git: 'lfs' is not a git command. See 'git --help'.", "lfs-missing"),
            ("git-lfs filter-process: 1: git-lfs: not found", "lfs-missing"),
            (
                "[404] Object does not exist on the server or you don't have permissions",
                "content-missing",
            ),
            (" ! [rejected] main -> main (fetch first)", "push-rejected"),
            (" ! [rejected] main -> main (stale info)", "lease-broken"),
            (" ! [remote rejected] main -> main (protected)", "push-refused"),
            ("fatal: outra coisa", "git-failed"),
        ] {
            assert_eq!(code(said), expected, "{said}");
        }
        let said = [
            "Delta compression using up to 4 threads",
            "Total 2 (delta 0), reused 0 (delta 0), pack-reused 0",
            "hint: tente",
            "remote: A regra é esta.",
            "fatal: outra coisa",
        ];
        let said: Vec<_> = said.iter().map(|it| (*it).to_owned()).collect();
        assert_eq!(explain(&said).to_string(), "A regra é esta.\nfatal: outra coisa");
    }

    /// A server that never answers.
    fn stuck() -> (Sandbox, Command) {
        let sandbox = Sandbox::new();
        sandbox.git(&["config", "protocol.ext.allow", "always"]);
        let mut git = sandbox.repository.command();
        git.args(["fetch", "ext::sleep 100"]);
        (sandbox, git)
    }

    #[test]
    fn a_server_that_says_nothing_is_left() {
        let (_sandbox, git) = stuck();
        let network = Network { silence: Duration::from_millis(300), ..Network::silent() };
        let started = Instant::now();
        assert_eq!(network.run(&git).unwrap_err().code(), "timed-out");
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn it_waits_for_who_was_asked() {
        let sandbox = Sandbox::new();
        let place = sandbox.path().join("place");
        let alias =
            format!("alias.wait=!printf %s \"$GITATLAS_ASKPASS\" > '{}'; sleep 2", place.display());
        let mut git = sandbox.repository.command();
        git.args(["-c", &alias, "wait"]);
        let (sender, receiver) = mpsc::channel();
        let askpass = Askpass::start("/x".into(), move |it| sender.send(it).unwrap()).unwrap();
        let silence = Duration::from_millis(600);
        let network = Network { silence, askpass: Some(askpass), ..Network::silent() };
        let running = thread::spawn(move || network.run(&git));
        let socket = loop {
            match std::fs::read_to_string(&place) {
                Ok(socket) if !socket.is_empty() => break socket,
                _ => thread::sleep(Duration::from_millis(10)),
            }
        };
        let asking = thread::spawn(move || ask(socket.as_ref(), "Username for 'https://x': "));
        let request = receiver.recv().unwrap();
        thread::sleep(Duration::from_millis(1600));
        request.reply.send("ana");
        assert_eq!(asking.join().unwrap().as_deref(), Some("ana"));
        running.join().unwrap().unwrap();
    }

    #[test]
    fn without_a_window_nothing_is_asked() {
        let sandbox = Sandbox::new();
        let mut git = sandbox.repository.command();
        let alias = "alias.look=![ -z \"$GIT_ASKPASS\" ] && [ \"$SSH_ASKPASS_REQUIRE\" = never ]";
        git.args(["-c", alias, "look"]);
        Network::silent().run(&git).unwrap();
    }

    #[test]
    fn it_can_be_cancelled_before_and_while_it_runs() {
        let (_sandbox, git) = stuck();
        let network = Network::silent();
        let cancel = network.cancel.clone();
        let running = thread::spawn(move || (network.run(&git), network.run(&git)));
        thread::sleep(Duration::from_millis(300));
        cancel.cancel();
        let (first, second) = running.join().unwrap();
        assert_eq!(first.unwrap_err().code(), "cancelled");
        assert_eq!(second.unwrap_err().code(), "cancelled");
    }

    #[test]
    fn tells_how_it_is_going() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        let server = sandbox.with_server();
        let other = Sandbox::new();
        let stages = Arc::new(Mutex::new(Vec::new()));
        let seen = stages.clone();
        let tell = move |progress: Progress| seen.lock().unwrap().push(progress.stage);
        let mut git = other.repository.command();
        git.args(["fetch", "--progress"]).arg(format!("file://{}", server.path().display()));
        Network::new(Cancel::default(), tell).run(&git).unwrap();
        assert!(stages.lock().unwrap().contains(&"Contando objetos"));
    }
}
