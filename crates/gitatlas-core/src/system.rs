use std::{env, fs};

/// The system the app runs on, for a problem report: `Ubuntu 24.04 LTS, GNOME, wayland`.
pub fn describe() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = pretty_name(&release).unwrap_or(env::consts::OS).to_owned();
    let variables = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"];
    let session = variables.into_iter().filter_map(|name| env::var(name).ok());
    let parts: Vec<_> = [name].into_iter().chain(session.filter(|it| !it.is_empty())).collect();
    parts.join(", ")
}

fn pretty_name(release: &str) -> Option<&str> {
    let name = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="))?;
    Some(name.trim_matches('"')).filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::pretty_name;

    #[test]
    fn reads_the_name_of_the_distribution() {
        assert_eq!(pretty_name("ID=ubuntu\nPRETTY_NAME=\"Ubuntu 24.04\"\n"), Some("Ubuntu 24.04"));
        assert_eq!(pretty_name("PRETTY_NAME=Arch"), Some("Arch"));
        assert_eq!(pretty_name("ID=x"), None);
    }
}
