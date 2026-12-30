//! Portuguese texts that depend on a value.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::git::{Progress, Status};
use jiff::{Timestamp, tz::TimeZone};

/// `1 arquivo alterado`, `3 arquivos alterados`.
pub fn count(number: usize, one: &str, many: &str) -> String {
    match number {
        1 => format!("1 {one}"),
        _ => format!("{number} {many}"),
    }
}

/// How far something is from where it should be, as in `3 à frente, 1 atrás`.
pub fn apart(ahead: usize, behind: usize) -> String {
    let part = |number: usize, side| (number > 0).then(|| format!("{number} {side}"));
    let parts = [part(ahead, "à frente"), part(behind, "atrás")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// `12 bytes`, `3,4 MB`.
pub fn size(bytes: u64) -> String {
    if bytes < 1000 {
        return count(bytes as usize, "byte", "bytes");
    }
    let mut value = bytes as f64 / 1000.;
    let mut units = ["KB", "MB", "GB"].into_iter().peekable();
    // What would round to 1000 is already the next one.
    while value >= 999.95 && units.len() > 1 {
        value /= 1000.;
        units.next();
    }
    let value = format!("{value:.1}").replace('.', ",");
    format!("{} {}", value.trim_end_matches(",0"), units.next().unwrap_or_default())
}

/// How long ago, in a few letters: `2 h`, `ontem`, `3 dias`, `2 sem.` and then the date.
pub fn ago(time: Timestamp, now: Timestamp) -> String {
    let minutes = now.duration_since(time).as_secs() / 60;
    match minutes {
        ..1 => "agora".into(),
        1..60 => format!("{minutes} min"),
        _ => {
            let zone = TimeZone::system();
            let (time, now) = (time.to_zoned(zone.clone()), now.to_zoned(zone));
            // Days of the calendar: at 9 am, 11 pm was yesterday.
            let days = now.date().duration_since(time.date()).as_hours() / 24;
            match days {
                ..1 => format!("{} h", minutes / 60),
                1 => "ontem".into(),
                2..7 => format!("{days} dias"),
                7..35 => format!("{} sem.", days / 7),
                _ => time.strftime("%d/%m/%y").to_string(),
            }
        }
    }
}

/// When something was last fetched.
pub fn fetched(time: Timestamp, now: Timestamp) -> String {
    let ago = ago(time, now);
    match ago.as_str() {
        "agora" | "ontem" => format!("Buscou {ago}"),
        date if date.contains('/') => format!("Buscou em {date}"),
        _ => format!("Buscou há {ago}"),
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

/// The other way around. `None` when it does not say where it starts.
pub fn long_path(text: &str, home: &Path) -> Option<PathBuf> {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) => home.join(rest.strip_prefix('/')?),
        None => PathBuf::from(text),
    };
    path.is_absolute().then_some(path)
}

/// As in `Recebendo objetos, 62%, 4,1 MB por segundo`.
pub fn progress_text(progress: &Progress) -> String {
    let mut text = progress.stage.to_owned();
    if let Some(percent) = progress.percent {
        text += &format!(", {percent}%");
    }
    // `12,40 MiB | 4,10 MiB/s`
    let speed = progress.detail.split_once(" | ").and_then(|(_, it)| it.strip_suffix("/s"));
    if let Some(speed) = speed {
        text += &format!(", {} por segundo", speed.replace("iB", "B").replace("bytes", "B"));
    }
    text
}

/// What is checked out. During a rebase, the branch that will be.
pub fn branch(status: &Status) -> String {
    let rebased = || status.operation.as_ref()?.branch.clone();
    let outside = || match &status.bisect {
        Some(bisect) => format!("bisect em {}", &bisect.head[..7]),
        None => "fora de uma branch".into(),
    };
    status.branch.clone().or_else(rebased).unwrap_or_else(outside)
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
    fn times_get_less_exact_as_they_get_older() {
        let zone = TimeZone::system();
        let at = |text: &str| {
            let time: jiff::civil::DateTime = text.parse().unwrap();
            time.to_zoned(zone.clone()).unwrap().timestamp()
        };
        let now = at("2026-12-28T09:00");
        for (time, expected) in [
            ("2026-12-28T08:59:30", "agora"),
            ("2026-12-28T08:20", "40 min"),
            ("2026-12-28T01:00", "8 h"),
            ("2026-12-27T23:00", "ontem"),
            ("2026-12-25T10:00", "3 dias"),
            ("2026-12-10T10:00", "2 sem."),
            ("2026-01-02T10:00", "02/01/26"),
            // A clock that is ahead.
            ("2026-12-28T10:00", "agora"),
        ] {
            assert_eq!(ago(at(time), now), expected, "{time}");
        }
        assert_eq!(fetched(at("2026-12-28T08:56"), now), "Buscou há 4 min");
        assert_eq!(fetched(at("2026-12-27T08:56"), now), "Buscou ontem");
        assert_eq!(fetched(at("2026-01-02T08:56"), now), "Buscou em 02/01/26");
    }

    #[test]
    fn the_home_folder_is_a_tilde() {
        let home = Path::new("/home/ana");
        assert_eq!(short_path(Path::new("/home/ana/a/b"), home), "~/a/b");
        assert_eq!(short_path(home, home), "~");
        assert_eq!(short_path(Path::new("/home/anabela"), home), "/home/anabela");
        assert_eq!(long_path(" ~/a/b ", home).unwrap(), Path::new("/home/ana/a/b"));
        assert_eq!(long_path("~", home).unwrap(), home);
        assert_eq!(long_path("/srv/a", home).unwrap(), Path::new("/srv/a"));
        for wrong in ["", "a/b", "~bruno/a"] {
            assert_eq!(long_path(wrong, home), None, "{wrong}");
        }
    }

    #[test]
    fn progress_is_told_in_words() {
        let progress = |percent, detail: &str| {
            progress_text(&Progress { stage: "Recebendo objetos", percent, detail: detail.into() })
        };
        assert_eq!(
            progress(Some(62), "12,40 MiB | 4,10 MiB/s"),
            "Recebendo objetos, 62%, 4,10 MB por segundo"
        );
        assert_eq!(progress(None, ""), "Recebendo objetos");
        assert_eq!(progress(Some(5), "212 bytes"), "Recebendo objetos, 5%");
    }
}
