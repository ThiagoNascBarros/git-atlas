//! What Git and SSH ask in the middle of an operation: user, password, passphrase of a key and
//! whether to trust a server.
//!
//! Both run a program to ask (`GIT_ASKPASS` and `SSH_ASKPASS`), with the question as its argument.
//! That program is GitAtlas itself, started with [`SOCKET`] in the environment: it passes the
//! question to the open window through a socket that only this user can reach. The answer goes to
//! who asked and stays nowhere.

use std::{
    env, fmt, fs,
    io::{self, Read as _, Write as _},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt as _,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// Environment variable with the address of the window that asked for the operation.
pub const SOCKET: &str = "GITATLAS_ASKPASS";

/// More than any question.
const MAX_QUESTION: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    Username {
        url: String,
    },
    Password {
        /// Without the user.
        url: String,
        username: Option<String>,
    },
    /// Of an SSH key.
    Passphrase {
        key: String,
    },
    /// First connection to an SSH server.
    Trust {
        host: String,
        /// As in `ED25519`.
        algorithm: String,
        fingerprint: String,
    },
    /// The key is a device that waits for a touch. There is nothing to answer.
    Touch,
    /// Anything else. The answer is hidden while it is typed.
    Other(String),
}

impl Question {
    fn parse(prompt: &str) -> Self {
        let quoted = |start: &str| {
            let rest = prompt.strip_prefix(start)?;
            Some(rest.split_once('\'')?.0.to_owned())
        };
        if let Some(url) = quoted("Username for '") {
            return Self::Username { url };
        }
        if let Some(url) = quoted("Password for '") {
            let (scheme, rest) = url.split_once("://").unwrap_or(("https", &url));
            let (username, place) = match rest.rsplit_once('@') {
                Some((username, place)) => (Some(username.to_owned()), place),
                None => (None, rest),
            };
            let username = username.map(|it| plain(&it));
            return Self::Password { url: format!("{scheme}://{place}"), username };
        }
        if let Some(key) = quoted("Enter passphrase for key '") {
            return Self::Passphrase { key };
        }
        if let Some(target) = prompt.trim_end().strip_suffix("'s password:")
            && let Some((username, host)) = target.rsplit_once('@')
        {
            let username = Some(username.to_owned());
            return Self::Password { url: format!("ssh://{host}"), username };
        }
        if let Some(host) = quoted("The authenticity of host '") {
            return Self::trust(&host, prompt);
        }
        if prompt.starts_with("Confirm user presence for key") {
            return Self::Touch;
        }
        Self::Other(prompt.trim().to_owned())
    }

    fn trust(host: &str, prompt: &str) -> Self {
        // `github.com (140.82.121.4)`: the name is what the user knows.
        let host = host.split(' ').next().unwrap_or(host).to_owned();
        let mut lines = prompt.lines();
        // Some versions have a colon after `is`.
        let found = lines.find_map(|line| line.split_once(" key fingerprint is"));
        let (algorithm, fingerprint) = found.unwrap_or_default();
        let fingerprint = fingerprint.trim_start_matches(':').trim().trim_end_matches('.');
        Self::Trust { host, algorithm: algorithm.to_owned(), fingerprint: fingerprint.to_owned() }
    }
}

/// Newer versions of Git show the `@` of a user as `%40`.
fn plain(username: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = username.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).filter(|_| *first == b'%');
        let code = code.and_then(|it| u8::from_str_radix(str::from_utf8(it).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    String::from_utf8(bytes).unwrap_or_else(|_| username.to_owned())
}

/// A question waiting for its [`Reply`].
#[derive(Debug)]
pub struct Request {
    pub question: Question,
    pub reply: Reply,
}

/// Dropped without an answer, who asked gives up.
pub struct Reply {
    stream: UnixStream,
    open: Arc<Mutex<Open>>,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reply")
    }
}

impl Reply {
    fn new(stream: UnixStream, open: Arc<Mutex<Open>>) -> Self {
        lock(&open).waiting += 1;
        Self { stream, open }
    }

    /// Who asked no longer wants an answer.
    pub fn is_gone(&mut self) -> bool {
        // Left out by the other side.
        self.stream.write_all(b"\0").is_err()
    }

    pub fn send(mut self, answer: &str) {
        // If the program that asked is gone, so is the operation, which says so by itself.
        self.stream.write_all(format!("+{answer}").as_bytes()).ok();
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        let mut open = lock(&self.open);
        open.waiting -= 1;
        open.answered = Some(Instant::now());
    }
}

/// What is with the user.
#[derive(Debug, Default)]
struct Open {
    waiting: usize,
    answered: Option<Instant>,
    is_closed: bool,
}

fn lock(open: &Mutex<Open>) -> MutexGuard<'_, Open> {
    open.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Receives the questions of an operation while it exists.
pub struct Askpass {
    program: PathBuf,
    socket: PathBuf,
    open: Arc<Mutex<Open>>,
    is_quiet: bool,
    /// Only this user can enter it.
    _dir: tempfile::TempDir,
}

impl Askpass {
    /// `program` is GitAtlas's executable. `ask` runs in another thread, and is dropped once there
    /// is nothing more to ask.
    pub fn start(program: PathBuf, ask: impl Fn(Request) + Send + 'static) -> io::Result<Self> {
        let runtime = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let runtime = runtime.filter(|it| it.is_dir()).unwrap_or_else(env::temp_dir);
        let only_me = fs::Permissions::from_mode(0o700);
        let mut dir = tempfile::Builder::new();
        let dir = dir.prefix("gitatlas-").permissions(only_me).tempdir_in(runtime)?;
        let socket = dir.path().join("ask");
        let listener = UnixListener::bind(&socket)?;
        let open = Arc::new(Mutex::new(Open::default()));
        let seen = open.clone();
        thread::Builder::new().name("askpass".into()).spawn(move || {
            for stream in listener.incoming() {
                if lock(&seen).is_closed {
                    return;
                }
                let question = stream.and_then(|stream| Ok((read_question(&stream)?, stream)));
                if let Ok((question, stream)) = question {
                    ask(Request { question, reply: Reply::new(stream, seen.clone()) });
                }
            }
        })?;
        Ok(Self { program, socket, open, is_quiet: false, _dir: dir })
    }

    /// Nobody is there to answer: the programs that would open a window of their own must not.
    pub fn quiet(mut self) -> Self {
        self.is_quiet = true;
        self
    }

    /// Makes Git and SSH ask here.
    pub(super) fn apply(&self, git: &mut Command) {
        git.env(SOCKET, &self.socket)
            .env("GIT_ASKPASS", &self.program)
            .env("SSH_ASKPASS", &self.program)
            // Even with a terminal, which would be the one the app was started from.
            .env("SSH_ASKPASS_REQUIRE", "force");
        if self.is_quiet {
            git.env("GCM_INTERACTIVE", "never");
        }
        if env::var_os("DISPLAY").is_none() {
            // OpenSSH before 8.4 only asks this way with a display.
            git.env("DISPLAY", ":0");
        }
    }

    /// Something is waiting for the user, or was answered less than this long ago.
    pub(super) fn is_with_user(&self, lately: Duration) -> bool {
        let open = lock(&self.open);
        open.waiting > 0 || open.answered.is_some_and(|it| it.elapsed() < lately)
    }
}

impl Drop for Askpass {
    fn drop(&mut self) {
        lock(&self.open).is_closed = true;
        // Wakes the thread, which is waiting for a connection.
        UnixStream::connect(&self.socket).ok();
    }
}

/// Nothing may be asked: neither here nor by a program the system has for it.
pub(super) fn ask_nothing(git: &mut Command) {
    git.env("GIT_ASKPASS", "").env("SSH_ASKPASS_REQUIRE", "never").env("GCM_INTERACTIVE", "never");
}

fn read_question(stream: &UnixStream) -> io::Result<Question> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut prompt = String::new();
    stream.take(MAX_QUESTION).read_to_string(&mut prompt)?;
    Ok(Question::parse(&prompt))
}

/// The program's side: takes the question to the window. `None` if it was refused.
pub fn ask(socket: &Path, prompt: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.write_all(prompt.as_bytes()).ok()?;
    stream.shutdown(Shutdown::Write).ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    answer.trim_start_matches('\0').strip_prefix('+').map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn understands_what_git_and_ssh_ask() {
        assert_eq!(
            Question::parse("Username for 'https://github.com': "),
            Question::Username { url: "https://github.com".into() }
        );
        for username in ["ana@loja.com", "ana%40loja.com"] {
            assert_eq!(
                Question::parse(&format!("Password for 'https://{username}@git.empresa.com': ")),
                Question::Password {
                    url: "https://git.empresa.com".into(),
                    username: Some("ana@loja.com".into())
                }
            );
        }
        assert_eq!(
            Question::parse("Enter passphrase for key '/home/ana/.ssh/id_ed25519': "),
            Question::Passphrase { key: "/home/ana/.ssh/id_ed25519".into() }
        );
        assert_eq!(
            Question::parse("ana@servidor's password: "),
            Question::Password { url: "ssh://servidor".into(), username: Some("ana".into()) }
        );
        assert_eq!(
            Question::parse("Confirm user presence for key ED25519-SK SHA256:abc"),
            Question::Touch
        );
        assert_eq!(Question::parse("Código: "), Question::Other("Código:".into()));
    }

    #[test]
    fn a_new_server_comes_with_its_fingerprint() {
        for is in ["is", "is:"] {
            let prompt = format!(
                "The authenticity of host 'git.loja.com (10.0.0.1)' can't be established.\n\
                 ED25519 key fingerprint {is} SHA256:abc+def/ghi.\n\
                 This key is not known by any other names.\n\
                 Are you sure you want to continue connecting (yes/no/[fingerprint])? "
            );
            let expected = Question::Trust {
                host: "git.loja.com".into(),
                algorithm: "ED25519".into(),
                fingerprint: "SHA256:abc+def/ghi".into(),
            };
            assert_eq!(Question::parse(&prompt), expected);
        }
    }

    #[test]
    fn questions_travel_to_the_window_and_back() {
        let (sender, receiver) = mpsc::channel();
        let askpass = Askpass::start("/x".into(), move |request| sender.send(request).unwrap());
        let askpass = askpass.unwrap();
        let folder = askpass.socket.parent().unwrap();
        assert_eq!(fs::metadata(folder).unwrap().permissions().mode() & 0o777, 0o700);
        let ask_there = |prompt: &'static str| {
            let socket = askpass.socket.clone();
            thread::spawn(move || ask(&socket, prompt))
        };
        let (long, short) = (Duration::from_secs(60), Duration::ZERO);
        assert!(!askpass.is_with_user(long));
        let asking = ask_there("Username for 'https://x': ");
        let mut request = receiver.recv().unwrap();
        assert_eq!(request.question, Question::Username { url: "https://x".into() });
        assert!(askpass.is_with_user(short));
        assert!(!request.reply.is_gone());
        request.reply.send("ana");
        assert_eq!(asking.join().unwrap().as_deref(), Some("ana"));
        assert!(askpass.is_with_user(long) && !askpass.is_with_user(short));

        let asking = ask_there("Password for 'https://x': ");
        drop(receiver.recv().unwrap());
        assert_eq!(asking.join().unwrap(), None);

        // It asked and left.
        let mut stream = UnixStream::connect(&askpass.socket).unwrap();
        stream.write_all(b"Confirm user presence for key X").unwrap();
        drop(stream);
        let mut request = receiver.recv().unwrap();
        assert_eq!(request.question, Question::Touch);
        assert!(request.reply.is_gone());
        drop(request);

        let socket = askpass.socket.clone();
        drop(askpass);
        assert!(!socket.exists());
        assert_eq!(ask(&socket, "?"), None);
        // Who listens knows it is over.
        assert!(receiver.recv().is_err());
    }
}
