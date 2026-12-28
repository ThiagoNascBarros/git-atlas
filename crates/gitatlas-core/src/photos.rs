//! Photos of the authors of commits. Asking for one tells a server about its author, so nobody
//! should call this without the permission of the user.

use std::{
    fs, io,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use sha2::{Digest as _, Sha256};

use crate::support::fs::write_atomic;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// People change their photos, but not often.
const PHOTO_LASTS: Duration = Duration::from_secs(30 * DAY.as_secs());
/// Who had none may have made one.
const NONE_LASTS: Duration = Duration::from_secs(7 * DAY.as_secs());
/// A photo this small has much less. The rest is not a photo.
const MOST_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Photos {
    folder: PathBuf,
    gravatar: String,
    github: String,
    agent: ureq::Agent,
}

impl Photos {
    /// Keeps the photos in this folder, which can be deleted at any time.
    pub fn new(folder: PathBuf) -> Self {
        let github = "https://avatars.githubusercontent.com";
        Self::with_servers(folder, "https://gravatar.com", github)
    }

    fn with_servers(folder: PathBuf, gravatar: &str, github: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .user_agent("GitAtlas")
            .build();
        Self { folder, gravatar: gravatar.into(), github: github.into(), agent: config.into() }
    }

    /// The file with the photo of who uses this email. `None` when there is none. Blocks: it may go
    /// to the network.
    pub fn get(&self, email: &str) -> io::Result<Option<PathBuf>> {
        let email = email.trim().to_lowercase();
        let hash: String =
            Sha256::digest(&email).iter().map(|byte| format!("{byte:02x}")).collect();
        let file = self.folder.join(&hash);
        let kept = fs::metadata(&file).ok();
        // An empty file remembers that there is none.
        let found = |size: u64| (size > 0).then(|| file.clone());
        if let Some(kept) = &kept {
            let age = SystemTime::now().duration_since(kept.modified()?).unwrap_or_default();
            if age < if kept.len() > 0 { PHOTO_LASTS } else { NONE_LASTS } {
                return Ok(found(kept.len()));
            }
        }
        let address = match github_user(&email) {
            Some(user) => format!("{}/u/{user}?s=64", self.github),
            None => format!("{}/avatar/{hash}?s=64&d=404", self.gravatar),
        };
        let photo = match (self.download(&address), kept) {
            (Ok(photo), _) => photo,
            // An old photo is better than none.
            (Err(_), Some(kept)) => return Ok(found(kept.len())),
            (Err(error), None) => return Err(error),
        };
        fs::create_dir_all(&self.folder)?;
        write_atomic(&file, &photo)?;
        Ok(found(photo.len() as u64))
    }

    /// Empty when the server says that there is none.
    fn download(&self, address: &str) -> io::Result<Vec<u8>> {
        let mut response = self.agent.get(address).call().map_err(ureq::Error::into_io)?;
        match response.status().as_u16() {
            200 => {
                let body = response.body_mut().with_config().limit(MOST_BYTES);
                body.read_to_vec().map_err(ureq::Error::into_io)
            }
            404 => Ok(Vec::new()),
            status => Err(io::Error::other(format!("HTTP {status}"))),
        }
    }
}

/// The number in the email that GitHub gives to who hides their own.
fn github_user(email: &str) -> Option<&str> {
    let (user, _) = email.strip_suffix("@users.noreply.github.com")?.split_once('+')?;
    (!user.is_empty() && user.bytes().all(|byte| byte.is_ascii_digit())).then_some(user)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead as _, BufReader, Write as _},
        net::TcpListener,
        sync::mpsc::{Receiver, channel},
        thread,
    };

    use super::*;

    /// Answers each request with the next answer and tells which address was asked for.
    fn server(answers: Vec<(u16, &'static str)>) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (sender, receiver) = channel();
        thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
                sender.send(first.split(' ').nth(1).unwrap().to_owned()).ok();
                let size = body.len();
                let head = format!("HTTP/1.1 {status} x\r\nContent-Length: {size}\r\n");
                write!(stream, "{head}Connection: close\r\n\r\n{body}").unwrap();
            }
        });
        (address, receiver)
    }

    #[test]
    fn asks_once_and_keeps_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("fotos");
        let (address, asked) = server(vec![(200, "foto"), (404, ""), (200, "github")]);
        let photos = Photos::with_servers(folder, &address, &address);
        let file = photos.get(" Ana@Example.com").unwrap().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"foto");
        assert_eq!(photos.get("ana@example.com").unwrap(), Some(file));
        assert_eq!(photos.get("bia@example.com").unwrap(), None);
        assert_eq!(photos.get("bia@example.com").unwrap(), None);
        assert!(photos.get("42+ana@users.noreply.github.com").unwrap().is_some());

        let asked: Vec<_> = asked.iter().collect();
        assert_eq!(asked.len(), 3);
        // The email itself is never sent.
        assert!(asked[0].starts_with("/avatar/") && asked[0].ends_with("?s=64&d=404"), "{asked:?}");
        assert!(!asked[0].contains("ana"));
        assert_eq!(asked[2], "/u/42?s=64");
    }

    #[test]
    fn a_failure_is_not_an_answer_and_an_old_photo_is_better_than_none() {
        let dir = tempfile::tempdir().unwrap();
        let (address, _asked) = server(vec![(500, ""), (200, "foto"), (500, "")]);
        let photos = Photos::with_servers(dir.path().into(), &address, &address);
        assert!(photos.get("ana@example.com").is_err());
        let file = photos.get("ana@example.com").unwrap().unwrap();
        let old = SystemTime::now() - 2 * PHOTO_LASTS;
        fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
        assert_eq!(photos.get("ana@example.com").unwrap(), Some(file));
    }

    #[test]
    fn only_a_number_is_a_github_user() {
        assert_eq!(github_user("42+ana@users.noreply.github.com"), Some("42"));
        assert_eq!(github_user("../x+ana@users.noreply.github.com"), None);
        assert_eq!(github_user("ana@users.noreply.github.com"), None);
    }
}
