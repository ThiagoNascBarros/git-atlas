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

/// Takes the place of a secret.
const HIDDEN: &str = "***";
/// How the keys start in the services that people use the most.
const KEYS: [&str; 13] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "gldt-",
    "glrt-",
    "gloas-",
    "ATBB",
    "ATCTT",
    "ATATT",
];
/// No service has names as long as the keys that start in no special way.
const LONGEST_NAME: usize = 39;

/// An address in parts: the scheme, who enters, and the rest, that starts with `@`.
fn parts(address: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    let end = rest.find('/').unwrap_or(rest.len());
    let (user, _) = rest[..end].rsplit_once('@')?;
    Some((scheme, user, &rest[user.len()..]))
}

/// Many services take a key in the place of the name.
fn is_key(name: &str) -> bool {
    KEYS.iter().any(|start| name.starts_with(start))
        || name.len() > LONGEST_NAME && name.chars().all(|it| it.is_ascii_alphanumeric())
}

/// For showing and for keeping: the password or the key that may be in it is not for who looks at
/// the screen, nor for a file.
pub fn without_password(address: &str) -> String {
    let Some((scheme, user, rest)) = parts(address) else { return address.to_owned() };
    let (name, password) = match user.split_once(':') {
        Some((name, _)) => (name, ":***"),
        None => (user, ""),
    };
    let name = if is_key(name) { HIDDEN } else { name };
    format!("{scheme}://{name}{password}{rest}")
}

/// The same address without what was hidden in it, so that Git asks for it. `None` when nothing was.
pub(crate) fn without_hidden(address: &str) -> Option<String> {
    let (scheme, user, rest) = parts(address)?;
    let name = user.strip_suffix(":***");
    match name.unwrap_or(user) {
        HIDDEN => Some(format!("{scheme}://{}", &rest[1..])),
        _ => name.map(|name| format!("{scheme}://{name}{rest}")),
    }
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
    fn hides_the_password_of_an_address() {
        for (address, shown) in [
            ("https://ana:segredo@servidor/loja.git", "https://ana:***@servidor/loja.git"),
            ("https://ana:a@b@servidor/loja.git", "https://ana:***@servidor/loja.git"),
            ("https://ana@servidor/loja.git", "https://ana@servidor/loja.git"),
            ("https://ghp_x1@github.com/a/b.git", "https://***@github.com/a/b.git"),
            ("https://github_pat_x1:@github.com/b.git", "https://***:***@github.com/b.git"),
            ("https://glpat-x1:x-oauth-basic@servidor/b", "https://***:***@servidor/b"),
            (
                "https://0123456789abcdef0123456789abcdef01234567@servidor/b",
                "https://***@servidor/b",
            ),
            ("https://servidor:8080/a@b", "https://servidor:8080/a@b"),
            ("git@servidor:ana/loja.git", "git@servidor:ana/loja.git"),
        ] {
            assert_eq!(without_password(address), shown);
            assert_eq!(without_password(shown), shown);
        }
    }

    #[test]
    fn an_address_works_without_what_was_hidden() {
        for (shown, address) in [
            ("https://ana:***@servidor/b", Some("https://ana@servidor/b")),
            ("https://***@servidor/b", Some("https://servidor/b")),
            ("https://***:***@servidor/b", Some("https://servidor/b")),
            ("https://ana@servidor/b", None),
            ("git@servidor:b", None),
        ] {
            assert_eq!(without_hidden(shown).as_deref(), address, "{shown}");
        }
    }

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
