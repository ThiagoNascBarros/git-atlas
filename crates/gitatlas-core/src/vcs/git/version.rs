use std::fmt;

/// Oldest Git that GitAtlas writes with. Below it, repositories open read-only.
pub const MIN_SUPPORTED: GitVersion = GitVersion::new(2, 20, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl GitVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self { major, minor, patch }
    }

    /// Reads the output of `git version`, such as `git version 2.39.3 (Apple Git-146)`.
    pub fn parse(output: &str) -> Option<Self> {
        let number = output.trim().strip_prefix("git version ")?.split_whitespace().next()?;
        let mut parts = number.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        // A release candidate has `rc1` here.
        let patch = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
        Some(Self::new(major, minor, patch))
    }

    pub fn can_write(self) -> bool {
        self >= MIN_SUPPORTED
    }
}

impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::GitVersion;

    #[test]
    fn parses_what_each_system_prints() {
        for (output, expected) in [
            ("git version 2.43.0\n", Some(GitVersion::new(2, 43, 0))),
            ("git version 2.39.3 (Apple Git-146)", Some(GitVersion::new(2, 39, 3))),
            ("git version 2.45.1.windows.1", Some(GitVersion::new(2, 45, 1))),
            ("git version 2.50.0.rc1", Some(GitVersion::new(2, 50, 0))),
            ("git version 2.20", Some(GitVersion::new(2, 20, 0))),
            ("not git", None),
            ("", None),
        ] {
            assert_eq!(GitVersion::parse(output), expected, "{output:?}");
        }
    }

    #[test]
    fn only_writes_from_2_20_on() {
        assert!(!GitVersion::new(2, 19, 9).can_write());
        assert!(GitVersion::new(2, 20, 0).can_write());
        assert!(GitVersion::new(3, 0, 0).can_write());
    }
}
