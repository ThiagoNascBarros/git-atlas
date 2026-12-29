//! Programs that take the place of the ones of the system in the tests.
#![allow(clippy::unwrap_used, reason = "only the tests use it")]

use std::{fs, os::unix::fs::PermissionsExt as _, path::Path};

use super::Computer;

/// Keeps passwords in files next to it.
const VAULT: &str = r#"#!/bin/sh
here="$(dirname "$0")"
for last; do :; done
kept="$here/$(printf %s "$last" | tr '/:' '__')"
case "$1" in
  store) cat > "$kept" ;;
  lookup) cat "$kept" 2>/dev/null ;;
  clear) rm "$kept" ;;
esac
"#;

fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    // Replaced instead of written over, as the one before may be running.
    fs::remove_file(file).ok();
    fs::write(file, text).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
}

/// Makes `ssh` be this shell script.
pub fn ssh(home: &Path, script: &str) {
    write(&home.join("programs/ssh"), &format!("#!/bin/sh\n{script}\n"));
}

/// The computer whose home is this folder. No server lets it in until [`ssh`] says so.
pub fn computer(home: &Path) -> Computer {
    let programs = home.join("programs");
    let (vault, server) = (programs.join("secret-tool"), programs.join("ssh"));
    if !vault.exists() {
        write(&vault, VAULT);
        ssh(home, "echo 'Permission denied (publickey).' >&2; exit 255");
    }
    Computer::new(home).with_programs(server, vault)
}
