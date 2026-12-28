//! Portuguese texts that depend on a value.

use std::path::Path;

use gitatlas_core::vcs::git::Status;

/// `1 arquivo alterado`, `3 arquivos alterados`.
pub fn count(number: usize, one: &str, many: &str) -> String {
    match number {
        1 => format!("1 {one}"),
        _ => format!("{number} {many}"),
    }
}

/// With `~` in place of the user's folder.
pub fn short_path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// What is checked out.
pub fn branch(status: &Status) -> String {
    status.branch.clone().unwrap_or_else(|| "fora de uma branch".into())
}

/// What most needs attention in a repository, in a few words.
pub fn situation(status: &Status) -> String {
    match (status.changed_files(), status.ahead, status.behind) {
        (0, 0, 0) => "em dia".into(),
        (0, ahead, 0) => format!("{ahead} à frente"),
        (0, 0, behind) => format!("{behind} atrás"),
        (0, ahead, behind) => format!("{ahead} à frente, {behind} atrás"),
        (changed, ..) => count(changed, "alterado", "alterados"),
    }
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{Change, ChangeKind};

    use super::*;

    #[test]
    fn the_situation_shows_what_matters_most() {
        let mut status = Status { ahead: 2, behind: 1, ..Status::default() };
        assert_eq!(situation(&status), "2 à frente, 1 atrás");
        status.behind = 0;
        assert_eq!(situation(&status), "2 à frente");
        let change = Change { path: "a".into(), original: None, kind: ChangeKind::Modified };
        status.changes.push(change);
        assert_eq!(situation(&status), "1 alterado");
        assert_eq!(situation(&Status::default()), "em dia");
    }

    #[test]
    fn the_home_folder_is_a_tilde() {
        let home = Path::new("/home/ana");
        assert_eq!(short_path(Path::new("/home/ana/a/b"), home), "~/a/b");
        assert_eq!(short_path(home, home), "~");
        assert_eq!(short_path(Path::new("/home/anabela"), home), "/home/anabela");
    }
}
