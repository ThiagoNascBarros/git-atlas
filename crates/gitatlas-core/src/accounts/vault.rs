//! The password vault of the system (GNOME Keyring, KWallet), through `secret-tool`.

use std::{
    ffi::OsString,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vault {
    program: PathBuf,
}

/// The same attribute the SSH agent of GNOME uses for the password of a key.
fn attribute(key: &Path) -> [OsString; 2] {
    let mut value = OsString::from("ssh-store:");
    value.push(key);
    ["unique".into(), value]
}

impl Vault {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self { program: program.into() }
    }

    pub fn is_there(&self) -> bool {
        // It only tells how it is used.
        Command::new(&self.program).stdin(Stdio::null()).output().is_ok()
    }

    /// Keeps the password of this key. Blocks: the system may ask to unlock it.
    pub fn keep(&self, key: &Path, password: &str) -> io::Result<()> {
        let mut child = Command::new(&self.program)
            .args(["store", "--label"])
            .arg(format!("Senha da chave SSH {}", key.display()))
            .args(attribute(key))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let written = child.stdin.take().map(|mut input| input.write_all(password.as_bytes()));
        let status = child.wait()?;
        written.transpose()?;
        if status.success() { Ok(()) } else { Err(io::Error::other(status.to_string())) }
    }

    /// The password of this key. Blocks: the system may ask to unlock it.
    pub fn find(&self, key: &Path) -> Option<String> {
        let output = Command::new(&self.program)
            .arg("lookup")
            .args(attribute(key))
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        let password = String::from_utf8(output.stdout).ok()?;
        (!password.is_empty()).then_some(password)
    }

    pub fn forget(&self, key: &Path) {
        let mut command = Command::new(&self.program);
        command.arg("clear").args(attribute(key)).stdin(Stdio::null());
        // It fails when there was nothing to forget, or there is no vault.
        command.output().ok();
    }
}
