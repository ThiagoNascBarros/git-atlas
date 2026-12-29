//! What GitAtlas writes in `~/.ssh/config`: one section for each account, between marks. The rest
//! of the file belongs to the user and stays as it is.

use std::path::{Path, PathBuf};

use super::Place;

/// How the section of any account starts.
const START: &str = "# >>> GitAtlas:";

fn start(place: &Place) -> String {
    format!("{START} {}", place.host)
}

fn end(place: &Place) -> String {
    format!("# <<< GitAtlas: {}", place.host)
}

/// `~/.ssh/x` when it is in the home folder, as people write it.
pub(super) fn short(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The lines for this account, without the marks.
pub(super) fn lines(place: &Place, key: &Path, home: &Path) -> Vec<String> {
    let mut hosts = place.host.clone();
    for other in place.other_names() {
        hosts = format!("{hosts} {other}");
    }
    let mut lines = vec![format!("Host {hosts}")];
    if place.server != place.host || !place.other_names().is_empty() {
        lines.push(format!("  HostName {}", place.server));
    }
    if let Some(port) = place.port {
        lines.push(format!("  Port {port}"));
    }
    lines.push("  User git".to_owned());
    // The quotes are for a home folder with spaces.
    let key = short(key, home);
    let key = if key.contains(char::is_whitespace) { format!("\"{key}\"") } else { key };
    lines.push(format!("  IdentityFile {key}"));
    lines.push("  IdentitiesOnly yes".to_owned());
    lines
}

/// The lines of the section that starts in the first of these. `None` when it is not one of this
/// account, or lost its end: then there is no telling where it stops.
fn section_in<'a>(lines: &'a [&'a str], place: &Place) -> Option<&'a [&'a str]> {
    let (first, rest) = lines.split_first()?;
    if first.trim() != start(place) {
        return None;
    }
    let is_mark = |line: &&str| line.trim() == end(place) || line.trim().starts_with(START);
    let last = rest.iter().position(is_mark)?;
    (rest[last].trim() == end(place)).then(|| &rest[..last])
}

/// The file without the section of this account.
pub(super) fn without(text: &str, place: &Place) -> String {
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let (mut kept, mut at) = (String::new(), 0);
    while let Some(line) = lines.get(at) {
        match section_in(&lines[at..], place) {
            Some(section) => {
                // With its marks, and the empty lines after it.
                at += section.len() + 2;
                at += lines[at..].iter().take_while(|line| line.trim().is_empty()).count();
            }
            None => {
                kept.push_str(line);
                at += 1;
            }
        }
    }
    kept
}

/// The key that the section of this account gives to SSH.
pub(super) fn key_in(text: &str, place: &Place, home: &Path) -> Option<PathBuf> {
    let lines: Vec<_> = text.lines().collect();
    let section = (0..lines.len()).find_map(|at| section_in(&lines[at..], place))?;
    let key = section.iter().find_map(|line| line.trim().strip_prefix("IdentityFile "))?;
    let key = key.trim().trim_matches('"');
    Some(match key.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => key.into(),
    })
}

/// The file with these lines as the section of this account. SSH uses the first value it finds, so
/// it goes before the other hosts, but after what the user set for all of them, which would
/// otherwise become part of the section.
pub(super) fn with(text: &str, place: &Place, lines: &[String]) -> String {
    let text = without(text, place);
    let mut place_of_it = text.len();
    let (mut at, mut comments) = (0, None);
    for line in text.split_inclusive('\n') {
        let word = line.trim_start().split([' ', '\t', '=', '\n', '\r']).next().unwrap_or_default();
        if word.starts_with('#') {
            comments.get_or_insert(at);
        } else if word.eq_ignore_ascii_case("host") || word.eq_ignore_ascii_case("match") {
            // With the comments that are about it.
            place_of_it = comments.unwrap_or(at);
            break;
        } else {
            comments = None;
        }
        at += line.len();
    }
    let (before, after) = text.split_at(place_of_it);
    let mut result = before.to_owned();
    if !result.is_empty() && !result.ends_with('\n') {
        result.push('\n');
    }
    result.push_str(&format!("{}\n{}\n{}\n", start(place), lines.join("\n"), end(place)));
    if !after.is_empty() {
        result.push('\n');
        result.push_str(after);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{super::Site, *};

    fn section(place: &Place) -> Vec<String> {
        lines(place, Path::new("/casa/.ssh/gitatlas_x"), Path::new("/casa"))
    }

    #[test]
    fn tells_ssh_which_key_goes_to_each_server() {
        let expected = "Host github.com\n  User git\n  IdentityFile ~/.ssh/gitatlas_x\n  \
                        IdentitiesOnly yes";
        assert_eq!(section(&Site::GitHub.into()).join("\n"), expected);
        // The old address of Bitbucket no longer answers SSH.
        let bitbucket = section(&Site::Bitbucket.into());
        assert_eq!(bitbucket[0], "Host ssh.bitbucket.org bitbucket.org");
        assert_eq!(bitbucket[1], "  HostName ssh.bitbucket.org");
        let own = Place::new("git.loja.com:2222", "").unwrap();
        assert_eq!(section(&own)[..2], ["Host git.loja.com", "  Port 2222"]);
        let second = Place::new("github.com", "trabalho").unwrap();
        assert_eq!(section(&second)[..2], ["Host trabalho", "  HostName github.com"]);
        let spaces = lines(&own, Path::new("/minha casa/x"), Path::new("/casa"));
        assert!(spaces.contains(&"  IdentityFile \"/minha casa/x\"".to_owned()));
    }

    #[test]
    fn the_rest_of_the_file_is_not_touched() {
        let mine = "Include ~/.outro/config\nServerAliveInterval 30\n\n# Do trabalho\nHost *.loja.com\n  \
                    User ana\n";
        let (hub, lab) = (Place::from(Site::GitHub), Place::from(Site::GitLab));
        let one = with(mine, &hub, &section(&hub));
        let place = |text: &str, part: &str| text.find(part).unwrap();
        assert!(place(&one, "ServerAliveInterval") < place(&one, "Host github.com"));
        assert!(place(&one, "IdentitiesOnly") < place(&one, "# Do trabalho"));
        // Again, it changes the same section.
        assert_eq!(with(&one, &hub, &section(&hub)), one);
        let both = with(&one, &lab, &section(&lab));
        assert_eq!(without(&without(&both, &hub), &lab), mine);
        assert!(without(&both, &hub).contains("Host gitlab.com"));

        let key = |text: &str, place: &Place| key_in(text, place, Path::new("/casa"));
        assert_eq!(key(&both, &lab), Some("/casa/.ssh/gitatlas_x".into()));
        assert_eq!(key(&one, &lab), None);
        let spaces = lines(&lab, Path::new("/minha casa/x"), Path::new("/casa"));
        assert_eq!(key(&with("", &lab, &spaces), &lab), Some("/minha casa/x".into()));

        let alone = with("", &hub, &section(&hub));
        assert_eq!(without(&alone, &hub), "");
        // The user took the end mark out.
        let broken = one.replace("# <<<", "#");
        assert_eq!(without(&broken, &hub), broken);
        assert_eq!(key_in(&broken, &hub, Path::new("/casa")), None);
        // Connecting twice and leaving only touches the new section.
        let old = "# >>> GitAtlas: github.com\nHost github.com\n  IdentityFile ~/.ssh/velha\n\n\
                   Host trabalho\n  HostName x.com\n";
        let once = with(old, &hub, &section(&hub));
        assert!(once.ends_with(old), "{once}");
        assert_eq!(with(&once, &hub, &section(&hub)), once);
        assert_eq!(without(&once, &hub), old);
        // Not even when another account comes after it.
        let twice = with(&once, &lab, &section(&lab));
        assert_eq!(without(&without(&twice, &hub), &lab), old);
        let no_line_break = with("Compression yes", &hub, &section(&hub));
        assert!(no_line_break.starts_with("Compression yes\n# >>> GitAtlas"));
    }
}
