use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    GitHub,
    GitLab,
    Bitbucket,
}

impl Site {
    pub const ALL: [Self; 3] = [Self::GitHub, Self::GitLab, Self::Bitbucket];

    pub fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Bitbucket => "Bitbucket",
        }
    }

    /// Of its pages, and of the addresses with `https://`.
    pub fn web(self) -> &'static str {
        match self {
            Self::GitHub => "github.com",
            Self::GitLab => "gitlab.com",
            Self::Bitbucket => "bitbucket.org",
        }
    }

    /// Who answers SSH.
    pub fn host(self) -> &'static str {
        match self {
            // The other one stopped answering in December 2026.
            Self::Bitbucket => "ssh.bitbucket.org",
            site => site.web(),
        }
    }

    pub fn of_host(host: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|site| [site.host(), site.web()].contains(&host))
    }

    /// Where the user pastes a public key.
    pub fn keys_page(self) -> &'static str {
        match self {
            Self::GitHub => "https://github.com/settings/ssh/new",
            Self::GitLab => "https://gitlab.com/-/user_settings/ssh_keys",
            Self::Bitbucket => "https://bitbucket.org/account/settings/ssh-keys/",
        }
    }

    /// The identities the site publishes, by its documentation in December 2026:
    /// docs.github.com/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints,
    /// docs.gitlab.com/user/gitlab_com and
    /// support.atlassian.com/bitbucket-cloud/kb/bitbucket-cloud-ssh-host-key-rotation-faq.
    fn fingerprints(self) -> &'static [&'static str] {
        match self {
            Self::GitHub => &[
                "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU",
                "SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM",
                "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s",
            ],
            Self::GitLab => &[
                "SHA256:eUXGGm1YGsMAS7vkcx6JOJdOGHPem5gQp4taiCfCLB8",
                "SHA256:GPQejtZppT30ZIAkUg/zDhPJ8CDF7Zrn7bBE0EJO+co",
                "SHA256:HbW3g8zUjNSksFbqTiUWPWg2Bq1x8xdGUrliXFzSnUw",
                "SHA256:ROQFvPThGrW4RuWLoL9tq9I9zJ42fK4XywyRtbOz/EQ",
            ],
            Self::Bitbucket => &[
                "SHA256:ybgmFkzwOSotHTHLJgHO0QN8L0xErw6vd0VhFA9m3SM",
                "SHA256:FC73VB6C4OQLSCrjEayhMp9UMxS97caD/Yyi2bhW/J0",
                "SHA256:46OSHA1Rmj8E8ERTC6xkNcmGOw9oFxYr0WF6zWW8l1E",
            ],
        }
    }
}

/// This is the identity that the site publishes for its server, so nobody is in the middle.
pub fn is_published(host: &str, fingerprint: &str) -> bool {
    Site::of_host(host).is_some_and(|site| site.fingerprints().contains(&fingerprint))
}

/// Where an account is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Place {
    /// What goes in the address, after `git@`. It is not the server when it is a second account.
    pub host: String,
    pub server: String,
    #[serde(default)]
    pub port: Option<u16>,
}

impl From<Site> for Place {
    fn from(site: Site) -> Self {
        Self { host: site.host().to_owned(), server: site.host().to_owned(), port: None }
    }
}

impl Place {
    /// From `servidor` or `servidor:porta`. The nickname tells a second account of the same server
    /// from the first. `None` when it does not work as an address.
    pub fn new(server: &str, nickname: &str) -> Option<Self> {
        let (server, port) = match server.trim().split_once(':') {
            Some((server, port)) => (server, Some(port.parse().ok().filter(|port| *port > 0)?)),
            None => (server.trim(), None),
        };
        // Neither the servers nor the sites tell the capitals apart.
        let server = &server.to_ascii_lowercase();
        // The one of the pages of Bitbucket does not answer SSH.
        let server = Site::of_host(server).map_or(server.as_str(), |site| site.host());
        let host = if nickname.trim().is_empty() { server } else { nickname.trim() };
        let is_name = |text: &str| {
            text.starts_with(|c: char| c.is_ascii_alphanumeric())
                && text.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c))
        };
        // It would take the addresses of another site.
        let is_taken = host != server && Site::of_host(&host.to_ascii_lowercase()).is_some();
        let is_valid = is_name(server) && is_name(host) && !is_taken;
        is_valid.then(|| Self { host: host.to_owned(), server: server.to_owned(), port })
    }

    pub fn site(&self) -> Option<Site> {
        Site::of_host(&self.server)
    }

    /// It is the only account of its site that addresses with the name of the site reach.
    pub fn is_main(&self) -> bool {
        self.host == self.server
    }

    /// As in "GitHub".
    pub fn name(&self) -> String {
        match self.site() {
            Some(site) if self.is_main() => site.name().to_owned(),
            Some(site) => format!("{} ({})", site.name(), self.host),
            None => self.host.clone(),
        }
    }

    /// Other addresses that should go to the same server.
    pub(super) fn other_names(&self) -> Vec<&'static str> {
        let site = self.site().filter(|site| self.is_main() && site.web() != site.host());
        site.map(Site::web).into_iter().collect()
    }

    /// The start of its addresses with `https://`. `None` when they belong to another account.
    pub fn https(&self) -> Option<String> {
        let web = self.site().map_or(self.server.as_str(), |site| site.web());
        self.is_main().then(|| format!("https://{web}/"))
    }

    /// The start of its addresses through SSH.
    pub fn ssh(&self) -> String {
        format!("git@{}:", self.host)
    }

    /// The name of the file with its key.
    pub(super) fn key_name(&self) -> String {
        match self.site() {
            Some(site) if self.is_main() => format!("gitatlas_{}", site.name().to_lowercase()),
            _ => format!("gitatlas_{}", self.host),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_a_server_and_a_second_account() {
        let own = Place::new(" git.loja.com:2222 ", "").unwrap();
        assert_eq!((own.host.as_str(), own.port), ("git.loja.com", Some(2222)));
        assert_eq!((own.name().as_str(), own.site()), ("git.loja.com", None));
        assert_eq!(own.https().unwrap(), "https://git.loja.com/");

        let second = Place::new("github.com", "trabalho").unwrap();
        assert_eq!((second.site(), second.ssh().as_str()), (Some(Site::GitHub), "git@trabalho:"));
        assert_eq!((second.name().as_str(), second.https()), ("GitHub (trabalho)", None));

        let bitbucket = Place::new("bitbucket.org", "").unwrap();
        assert_eq!(bitbucket, Site::Bitbucket.into());
        assert_eq!(bitbucket.https().unwrap(), "https://bitbucket.org/");

        let github = Place::new("GitHub.com", "").unwrap();
        assert_eq!((github.site(), github.host.as_str()), (Some(Site::GitHub), "github.com"));
        assert_eq!(Place::new("Git.Loja.com", "").unwrap().host, "git.loja.com");

        for bad in ["", "-oProxyCommand=x", "a b", "loja.com:x", "loja.com:0", "a\nHost *", "*"] {
            assert_eq!(Place::new(bad, ""), None, "{bad}");
        }
        assert_eq!(Place::new("github.com", "a b"), None);
        assert_eq!(Place::new("github.com", "gitlab.com"), None);
        assert_eq!(Place::new("github.com", "GitLab.com"), None);
    }

    #[test]
    fn knows_the_identity_each_site_publishes() {
        let github = "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU";
        assert!(is_published("github.com", github));
        assert!(!is_published("gitlab.com", github) && !is_published("github.com.br", github));
        assert!(!is_published("github.com", "SHA256:x"));
        assert!(!is_published("github.com", ""));
    }
}
