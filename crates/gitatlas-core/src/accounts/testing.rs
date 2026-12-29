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

pub fn program(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A computer whose home is this folder. `ssh` is a shell script.
pub fn computer(home: &Path, ssh: &str) -> Computer {
    let programs = home.join("programs");
    let (vault, server) = (programs.join("secret-tool"), programs.join("ssh"));
    program(&vault, VAULT);
    program(&server, &format!("#!/bin/sh\n{ssh}\n"));
    Computer::new(home).with_programs(server, vault)
}
