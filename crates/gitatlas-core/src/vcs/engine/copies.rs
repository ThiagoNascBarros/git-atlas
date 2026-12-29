//! Copies of files of the work tree, each content once, named by its hash.

use std::{
    collections::HashSet,
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    os::unix::{
        ffi::{OsStrExt as _, OsStringExt as _},
        fs::{PermissionsExt as _, symlink},
    },
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::super::git::GitError;

/// A file at some moment. The content is in [`Copies`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    pub content: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// With its permissions.
    File(u32),
    Link,
}

#[derive(Debug)]
pub struct Copies {
    folder: PathBuf,
}

/// Reads all of it into `to` and returns the hash.
fn transfer(mut from: impl Read, mut to: impl Write) -> io::Result<String> {
    let (mut hash, mut buffer) = (Sha256::new(), vec![0; 64 * 1024]);
    loop {
        match from.read(&mut buffer)? {
            0 => return Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()),
            read => {
                hash.update(&buffer[..read]);
                to.write_all(&buffer[..read])?;
            }
        }
    }
}

/// Tells how the file is now. `None` when there is none. The content goes to `to`.
pub fn look(path: &Path, to: impl Write) -> Result<Option<Copy>, GitError> {
    let about = match fs::symlink_metadata(path) {
        Ok(about) => about,
        Err(error)
            if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    };
    if about.is_symlink() {
        let target = fs::read_link(path)?;
        let content = transfer(target.as_os_str().as_bytes(), to)?;
        return Ok(Some(Copy { content, kind: Kind::Link }));
    }
    if !about.is_file() {
        return Err(GitError::NotAFile(path.to_path_buf()));
    }
    let kind = Kind::File(about.permissions().mode() & 0o7777);
    Ok(Some(Copy { content: transfer(File::open(path)?, to)?, kind }))
}

/// Removes the folders that the file was in, up to the first one with something. Git has none empty.
pub fn remove_empty_folders(file: &Path, root: &Path) {
    for folder in file.ancestors().skip(1).take_while(|folder| *folder != root) {
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
}

impl Copies {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Keeps the file as it is now.
    pub fn keep(&self, path: &Path) -> Result<Option<Copy>, GitError> {
        fs::create_dir_all(&self.folder)?;
        // Only of the user, as what they have there may be secret.
        fs::set_permissions(&self.folder, Permissions::from_mode(0o700))?;
        let mut file = tempfile::NamedTempFile::new_in(&self.folder)?;
        let copy = look(path, &mut file)?;
        if let Some(copy) = &copy {
            file.as_file().sync_all()?;
            file.persist(self.folder.join(&copy.content)).map_err(|error| error.error)?;
        }
        Ok(copy)
    }

    pub fn has(&self, copy: &Copy) -> bool {
        self.folder.join(&copy.content).is_file()
    }

    /// Leaves the file as in the copy, or without it when there is none.
    pub fn put(&self, copy: Option<&Copy>, path: &Path, root: &Path) -> Result<(), GitError> {
        let Some(copy) = copy else {
            use io::ErrorKind::{IsADirectory, NotADirectory, NotFound};
            match fs::remove_file(path) {
                // The folder leaves with the last file that is in it.
                Err(error) if !matches!(error.kind(), NotFound | NotADirectory | IsADirectory) => {
                    return Err(error.into());
                }
                _ => {}
            }
            remove_empty_folders(path, root);
            return Ok(());
        };
        let folder = path.parent().unwrap_or(root);
        fs::create_dir_all(folder)?;
        let kept = self.folder.join(&copy.content);
        match copy.kind {
            Kind::Link => {
                let target = PathBuf::from(std::ffi::OsString::from_vec(fs::read(kept)?));
                if path.is_symlink() || path.exists() {
                    fs::remove_file(path)?;
                }
                symlink(target, path)?;
            }
            Kind::File(mode) => {
                // Aside and then in place, so that there is never half a file.
                let mut file = tempfile::Builder::new().prefix(".gitatlas-").tempfile_in(folder)?;
                io::copy(&mut File::open(kept)?, &mut file)?;
                file.as_file().set_permissions(Permissions::from_mode(mode))?;
                file.persist(path).map_err(|error| error.error)?;
            }
        }
        Ok(())
    }

    /// Deletes the contents that nothing in the journal needs anymore.
    pub fn clean(&self, needed: &HashSet<&str>) {
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            if !file.file_name().to_str().is_some_and(|name| needed.contains(name)) {
                // It only takes space, and the next cleaning tries again.
                fs::remove_file(file.path()).ok();
            }
        }
    }
}
