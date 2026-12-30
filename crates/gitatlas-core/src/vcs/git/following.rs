//! What each branch follows on a server, and how far apart the two are.

use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Commit, GitError, Repository, log};

/// What to do when the branch and the one of the server both have commits of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullMode {
    Merge,
    /// Put the ones that are only here on top.
    Rebase,
    /// Join nothing: only a branch without commits of its own receives.
    OnlyForward,
}

/// The branch of a server that a local one follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Following {
    pub remote: String,
    /// What it is called there.
    pub name: String,
    /// The copy of it that is here, as in `refs/remotes/origin/main`.
    pub reference: String,
    /// It is not on the server any more.
    pub is_gone: bool,
}

/// What a forced push would take out of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlyThere {
    /// What the branch of the server was when this was read.
    pub tip: String,
    pub count: usize,
    /// The newest ones.
    pub commits: Vec<Commit>,
}

/// As many as fit in a dialog.
const SHOWN: &str = "--max-count=5";

impl Repository {
    /// `None` when it follows nothing.
    pub fn following(&self, branch: &str) -> Result<Option<Following>, GitError> {
        let format = "--format=%(upstream:remotename)%00%(upstream:remoteref)%00%(upstream)%00\
                      %(upstream:track)";
        let output = self.run(["for-each-ref", format, &format!("refs/heads/{branch}")])?;
        let output = String::from_utf8_lossy(&output);
        let fields: Vec<_> = output.trim_end_matches('\n').split('\0').collect();
        let [remote, name, reference, track] = fields[..] else {
            return self.following_before_commits(branch);
        };
        let name = name.strip_prefix("refs/heads/").unwrap_or(name);
        // `.` is for the ones that follow another branch of here.
        if [remote, name, reference].contains(&"") || remote == "." {
            return Ok(None);
        }
        let [remote, name, reference] = [remote, name, reference].map(str::to_owned);
        Ok(Some(Following { remote, name, reference, is_gone: track == "[gone]" }))
    }

    /// The branch of a clone that came empty is only in the configuration.
    fn following_before_commits(&self, branch: &str) -> Result<Option<Following>, GitError> {
        if self.status()?.branch.as_deref() != Some(branch) {
            return Ok(None);
        }
        let remote = self.setting(&format!("branch.{branch}.remote"));
        let name = self.setting(&format!("branch.{branch}.merge"));
        let (Some(remote), Some(name)) = (remote.filter(|it| it != "."), name) else {
            return Ok(None);
        };
        let name = name.strip_prefix("refs/heads/").unwrap_or(&name).to_owned();
        let upstream = format!("{branch}@{{upstream}}");
        // It fails while the server has nothing.
        let reference = self.run(["rev-parse", "--symbolic-full-name", &upstream, "--"]);
        let reference = reference.ok().and_then(|it| {
            let it = String::from_utf8_lossy(&it);
            it.lines().next().filter(|it| it.starts_with("refs/")).map(str::to_owned)
        });
        let is_gone = reference.is_none();
        let reference = reference.unwrap_or_else(|| format!("refs/remotes/{remote}/{name}"));
        Ok(Some(Following { remote, name, reference, is_gone }))
    }

    /// Where Git was told to send the branch, when that is not where it comes from.
    pub(crate) fn push_remote(&self, branch: &str) -> Option<String> {
        let own = self.setting(&format!("branch.{branch}.pushRemote"));
        own.or_else(|| self.setting("remote.pushDefault"))
    }

    /// Where the branch is sent, always with the same name. It may be another server than the one it
    /// follows, such as a fork. `is_gone` also tells that it was never there.
    pub fn destination(&self, branch: &str) -> Result<Following, GitError> {
        let configured = self.push_remote(branch);
        // A branch made from one of the server follows it, and what is sent must not go there.
        let following = self.following(branch)?.filter(|it| {
            it.name == branch && configured.as_ref().is_none_or(|remote| *remote == it.remote)
        });
        if let Some(following) = following {
            return Ok(following);
        }
        let remote = configured.map_or_else(|| self.main_remote(), Ok)?;
        // Git knows where the copy of it is, once told of the same place.
        let default = format!("remote.pushDefault={remote}");
        let head = format!("refs/heads/{branch}");
        let output = self.run([
            "-c",
            "push.default=current",
            "-c",
            &default,
            "for-each-ref",
            "--format=%(push)",
            &head,
        ])?;
        let reference = String::from_utf8_lossy(&output).trim().to_owned();
        let is_there = !reference.is_empty()
            && self.run(["rev-parse", "--verify", "--quiet", &reference]).is_ok();
        let name = branch.to_owned();
        Ok(Following { remote, name, reference, is_gone: !is_there })
    }

    fn setting(&self, name: &str) -> Option<String> {
        let value = self.run(["config", "--get", name]).ok()?;
        let value = String::from_utf8_lossy(&value).trim().to_owned();
        Some(value).filter(|value| !value.is_empty())
    }

    /// How many commits only `one` has, and how many only `other` has.
    pub(crate) fn apart(&self, one: &str, other: &str) -> Result<(usize, usize), GitError> {
        let range = format!("{one}...{other}");
        let output = self.run(["rev-list", "--left-right", "--count", &range, "--"])?;
        let output = String::from_utf8_lossy(&output);
        let mut counts = output.split_whitespace().map(str::parse);
        match (counts.next(), counts.next()) {
            (Some(Ok(one)), Some(Ok(other))) => Ok((one, other)),
            _ => Err(GitError::Unexpected(output.into_owned())),
        }
    }

    pub(crate) fn count(&self, revision: &str) -> Result<usize, GitError> {
        let count = self.run(["rev-list", "--count", revision, "--"])?;
        let count = String::from_utf8_lossy(&count).trim().to_owned();
        count.parse().map_err(|_| GitError::Unexpected(count))
    }

    /// Of where it is sent.
    pub fn only_on_server(&self, branch: &str) -> Result<OnlyThere, GitError> {
        let there = self.destination(branch)?;
        if there.is_gone {
            return Err(GitError::NoUpstream(branch.to_owned()));
        }
        let tip = self.run(["rev-parse", "--verify", &there.reference])?;
        let tip = String::from_utf8_lossy(&tip).trim().to_owned();
        let range = format!("refs/heads/{branch}..{tip}");
        let output = self.run(["log", "-z", SHOWN, log::FORMAT, &range, "--"])?;
        let (_, count) = self.apart(&format!("refs/heads/{branch}"), &tip)?;
        Ok(OnlyThere { tip, count, commits: log::parse_all(&output) })
    }

    /// What the user configured in Git.
    pub fn pull_mode(&self, branch: &str) -> PullMode {
        let value = |name: &str| self.setting(name).map(|value| value.to_lowercase());
        if value("pull.ff").as_deref() == Some("only") {
            return PullMode::OnlyForward;
        }
        let rebase = value(&format!("branch.{branch}.rebase")).or_else(|| value("pull.rebase"));
        match rebase.as_deref() {
            None | Some("false" | "no" | "off" | "0") => PullMode::Merge,
            Some(_) => PullMode::Rebase,
        }
    }

    /// The server for a branch without one, as Git picks it.
    fn main_remote(&self) -> Result<String, GitError> {
        let remotes = self.run(["remote"])?;
        let remotes = String::from_utf8_lossy(&remotes);
        let origin = remotes.lines().find(|name| *name == "origin");
        origin.or_else(|| remotes.lines().next()).map(str::to_owned).ok_or(GitError::NoRemote)
    }

    /// The other folders of this repository, each with the branch it has checked out.
    pub(crate) fn other_folders(&self) -> Result<Vec<(PathBuf, String)>, GitError> {
        let output = self.run(["worktree", "list", "--porcelain"])?;
        let output = String::from_utf8_lossy(&output);
        let folders = output.split("\n\n").filter_map(|folder| {
            let line = |name| folder.lines().find_map(|line| line.strip_prefix(name));
            Some((PathBuf::from(line("worktree ")?), line("branch refs/heads/")?.to_owned()))
        });
        Ok(folders.filter(|(folder, _)| folder != self.root()).collect())
    }

    /// When something was last fetched, by whatever program.
    pub fn last_fetch(&self) -> Option<Timestamp> {
        let path = self.run(["rev-parse", "--git-path", "FETCH_HEAD"]).ok()?;
        let path = self.root().join(String::from_utf8_lossy(&path).trim_end());
        let file = path.metadata().ok()?;
        // Git empties it before starting, and it stays like that when nothing came.
        (file.len() > 0).then_some(())?;
        file.modified().ok()?.try_into().ok()
    }
}
