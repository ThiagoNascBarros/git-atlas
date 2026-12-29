//! Where a repository can come from.

use std::path::Path;

use super::GitError;

/// Whether an address can be used, as far as it can be told without connecting.
pub fn check_address(address: &str) -> Result<(), GitError> {
    let wrong = || Err(GitError::BadAddress);
    let address = address.trim();
    if address.is_empty() || address.starts_with('-') || address.contains(char::is_control) {
        return wrong();
    }
    if Path::new(address).is_absolute() {
        return Ok(());
    }
    if address.contains(char::is_whitespace) {
        return wrong();
    }
    if let Some((scheme, rest)) = address.split_once("://") {
        let is_known = ["https", "http", "ssh", "git", "file"].contains(&scheme);
        return if is_known && !rest.trim_matches('/').is_empty() { Ok(()) } else { wrong() };
    }
    // `ext::sh -c ...` and the like would run a program.
    let is_ssh = address.split_once(':').is_some_and(|(host, path)| {
        !host.is_empty() && !host.contains('/') && !path.is_empty() && !path.starts_with(':')
    });
    if is_ssh { Ok(()) } else { wrong() }
}

/// The name of the folder for a clone, as Git picks it.
pub fn name_in(address: &str) -> Option<&str> {
    let address = address.trim().trim_end_matches('/');
    check_address(address).ok()?;
    let path = address.split_once("://").map_or(address, |(_, rest)| rest);
    let (_, name) = path.rsplit_once(['/', ':'])?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    (!["", ".", ".."].contains(&name)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_addresses_and_the_name_in_them() {
        for (address, name) in [
            ("https://github.com/ana/loja.git", Some("loja")),
            (" git@github.com:ana/loja.git ", Some("loja")),
            ("git@servidor:loja", Some("loja")),
            ("ssh://git@servidor:2222/ana/loja/", Some("loja")),
            ("/srv/minha loja.git", Some("minha loja")),
            ("https://github.com", None),
        ] {
            assert!(check_address(address).is_ok(), "{address}");
            assert_eq!(name_in(address), name, "{address}");
        }
        for address in [
            "",
            "loja",
            "../loja",
            "--upload-pack=x",
            "ext::sh -c x",
            "ext::x",
            "ftp://x/y",
            "https://",
            "https://x/a b",
            "/srv/a\nb",
        ] {
            assert_eq!(check_address(address).unwrap_err().code(), "bad-address", "{address}");
            assert_eq!(name_in(address), None, "{address}");
        }
    }
}
