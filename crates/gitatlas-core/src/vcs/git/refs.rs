//! Branches, remote branches and tags, each with the commit it points to.

use super::{Flow, GitError, Repository, Stash, without_password};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct References {
    pub local: Vec<LocalBranch>,
    pub remote: Vec<RemoteBranch>,
    pub tags: Vec<Tag>,
    /// The names of the servers, even the ones nothing was read from yet.
    pub remotes: Vec<String>,
    /// The commit that is checked out; `None` before the first one.
    pub head: Option<String>,
    /// What was put away, starting with the newest.
    pub stashes: Vec<Stash>,
    /// The names that Git Flow uses here.
    pub flow: Flow,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalBranch {
    pub name: String,
    pub hash: String,
    pub is_current: bool,
    /// With the name of the server, as in `origin/main`.
    pub upstream: Option<String>,
    /// The server that gets it, when the configuration settles that. With a fork, it is not the one
    /// that it follows.
    pub sends_to: Option<String>,
    /// Its branch on the server was deleted.
    pub upstream_gone: bool,
    /// Commits that only exist here.
    pub ahead: usize,
    /// Commits that only exist on the server.
    pub behind: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub remote: String,
    /// Without the name of the server.
    pub name: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    /// The commit, even when the tag has a message of its own.
    pub hash: String,
}

impl LocalBranch {
    /// The whole name, that no other thing has.
    pub fn reference(&self) -> String {
        format!("refs/heads/{}", self.name)
    }
}

impl Tag {
    /// The whole name, that no other thing has.
    pub fn reference(&self) -> String {
        format!("refs/tags/{}", self.name)
    }
}

impl RemoteBranch {
    /// The whole name, that no other thing has.
    pub fn reference(&self) -> String {
        format!("refs/remotes/{}/{}", self.remote, self.name)
    }

    pub fn full_name(&self) -> String {
        format!("{}/{}", self.remote, self.name)
    }
}

impl References {
    pub fn current(&self) -> Option<&LocalBranch> {
        self.local.iter().find(|branch| branch.is_current)
    }

    /// Here or on a server.
    pub fn has_branch(&self, name: &str) -> bool {
        self.local.iter().any(|it| it.name == name) || self.on_server(name).is_some()
    }

    /// The branch with this name on a server, as in `origin/main`.
    pub fn on_server(&self, name: &str) -> Option<String> {
        let mut there = self.remote.iter().filter(|it| it.name == name);
        let main = self.main_remote();
        let first = there.clone().find(|it| Some(it.remote.as_str()) == main);
        first.or_else(|| there.next()).map(RemoteBranch::full_name)
    }

    /// The server that people mean when they do not say which one.
    pub fn main_remote(&self) -> Option<&str> {
        let upstream = self.current().and_then(|branch| branch.upstream.as_deref());
        let is_followed = |remote: &&String| {
            let rest = upstream.and_then(|name| name.strip_prefix(remote.as_str()));
            rest.is_some_and(|rest| rest.starts_with('/'))
        };
        let followed = self.remotes.iter().filter(is_followed).max_by_key(|it| it.len());
        let origin = || self.remotes.iter().find(|remote| *remote == "origin");
        followed.or_else(origin).or(self.remotes.first()).map(String::as_str)
    }
}

const FORMAT: &str = "--format=%(HEAD)%00%(refname)%00%(symref)%00%(objectname)%00%(*objectname)\
                      %00%(upstream:short)%00%(upstream:track,nobracket)%00%(push:remotename)";

impl Repository {
    pub fn references(&self) -> Result<References, GitError> {
        let kinds = ["refs/heads", "refs/remotes", "refs/tags"];
        // The last version first: it is the one people look for.
        let arguments = ["for-each-ref", "--sort=-version:refname", FORMAT];
        let output = self.run(arguments.into_iter().chain(kinds))?;
        // The name of a server may have a slash, so it does not end at the first one.
        let remotes = self.run(["remote"])?;
        let remotes = String::from_utf8_lossy(&remotes);
        let mut references = parse(&String::from_utf8_lossy(&output), &remotes);
        references.remotes = remotes.lines().map(str::to_owned).collect();
        references.head = self.head()?;
        references.stashes = self.stashes()?;
        references.flow = self.flow(&references)?;
        Ok(references)
    }

    /// The commit that is checked out; `None` before the first one.
    pub fn head(&self) -> Result<Option<String>, GitError> {
        match self.run(["rev-parse", "--verify", "--quiet", "HEAD"]) {
            Ok(hash) => Ok(Some(String::from_utf8_lossy(&hash).trim().to_owned())),
            // Quiet: there is nothing to say when there are no commits.
            Err(GitError::Failed(text)) if text.is_empty() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// How many commits would have no branch or tag without this one.
    pub fn only_in_branch(&self, name: &str) -> Result<usize, GitError> {
        let (branch, exclude) = (format!("refs/heads/{name}"), format!("--exclude={name}"));
        let arguments = ["rev-list", "--count", &branch, "--not", &exclude, "--branches"];
        let count = self.run(arguments.into_iter().chain(["--remotes", "--tags"]))?;
        let count = String::from_utf8_lossy(&count).trim().to_owned();
        count.parse().map_err(|_| GitError::Unexpected(count))
    }

    /// Changes whenever a branch, a tag, a stash, a server, what is checked out or a name of Git Flow
    /// does. Cheaper than reading them, because it does not compare each branch with its server.
    pub fn references_state(&self) -> Result<String, GitError> {
        let format = "--format=%(HEAD)%(objectname)%(refname)%(upstream) %(push:remotename)";
        let kinds = ["refs/heads", "refs/remotes", "refs/tags"];
        let output = self.run(["for-each-ref", format].into_iter().chain(kinds))?;
        let head = self.head()?.unwrap_or_default();
        let stashes = self.run(["stash", "list", "--format=%H%gs"])?;
        let text = |output: &[u8]| String::from_utf8_lossy(output).into_owned();
        // One without branches is also in the list.
        let remotes = self.run(["remote"])?;
        let flow = self.flow_config()?;
        let [output, stashes, remotes] = [&output, &stashes, &remotes].map(|it| text(it));
        Ok(format!("{head}\n{output}\n{stashes}\n{remotes}\n{flow}"))
    }
}

fn parse(text: &str, remotes: &str) -> References {
    let mut references = References::default();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\0').collect();
        let [head, name, symref, object, peeled, upstream, track, push] = fields[..] else {
            continue;
        };
        let hash = if peeled.is_empty() { object } else { peeled }.to_owned();
        if let Some(name) = name.strip_prefix("refs/heads/") {
            let count = |what: &str| {
                let part = track.split(", ").find_map(|part| part.strip_prefix(what));
                part.and_then(|count| count.trim().parse().ok()).unwrap_or(0)
            };
            references.local.push(LocalBranch {
                name: name.to_owned(),
                hash,
                sends_to: Some(without_password(push))
                    .filter(|push| !push.is_empty() && !is_of_another(upstream, push, name)),
                is_current: head == "*",
                upstream: Some(upstream.to_owned()).filter(|name| !name.is_empty()),
                upstream_gone: track == "gone",
                ahead: count("ahead"),
                behind: count("behind"),
            });
        } else if let Some(name) = name.strip_prefix("refs/tags/") {
            references.tags.push(Tag { name: name.to_owned(), hash });
        } else if let Some(name) = name.strip_prefix("refs/remotes/")
            // `origin/HEAD` is just an alias for another one.
            && symref.is_empty()
        {
            let known = remotes.lines().filter_map(|remote| {
                let rest = name.strip_prefix(remote)?.strip_prefix('/')?;
                Some((remote, rest))
            });
            let longest = known.max_by_key(|(remote, _)| remote.len());
            if let Some((remote, name)) = longest.or_else(|| name.split_once('/')) {
                let (remote, name) = (remote.to_owned(), name.to_owned());
                references.remote.push(RemoteBranch { remote, name, hash });
            }
        }
    }
    // Only the tags have versions.
    references.local.sort_by(|a, b| a.name.cmp(&b.name));
    references.remote.sort_by(|a, b| (&a.remote, &a.name).cmp(&(&b.remote, &b.name)));
    references
}

/// Made from another branch of this server, which does not get what is sent.
fn is_of_another(upstream: &str, remote: &str, name: &str) -> bool {
    let there = upstream.strip_prefix(remote).and_then(|it| it.strip_prefix('/'));
    there.is_some_and(|there| there != name)
}

#[cfg(test)]
mod tests {
    use super::super::testing::Sandbox;
    use super::*;

    #[test]
    fn tells_how_far_each_branch_is_from_its_server() {
        let sandbox = Sandbox::new();
        assert_eq!(sandbox.repository.references().unwrap(), References::default());
        sandbox.commit("a.txt", "um\n", "Um");
        let _server = sandbox.with_server();
        let state = sandbox.repository.references_state().unwrap();
        assert_eq!(state, sandbox.repository.references_state().unwrap());
        sandbox.git(&["remote", "add", "fork", "/nada"]);
        let with_fork = sandbox.repository.references_state().unwrap();
        assert_ne!(state, with_fork);
        sandbox.git(&["config", "remote.pushDefault", "fork"]);
        assert_ne!(with_fork, sandbox.repository.references_state().unwrap());
        sandbox.git(&["config", "--unset", "remote.pushDefault"]);
        sandbox.git(&["remote", "remove", "fork"]);
        sandbox.commit("a.txt", "dois\n", "Dois");
        assert_ne!(state, sandbox.repository.references_state().unwrap());
        sandbox.git(&["switch", "-q", "-c", "feature/x", "HEAD~1"]);
        sandbox.git(&["tag", "v1"]);
        sandbox.git(&["tag", "-m", "Com mensagem", "v10"]);
        sandbox.git(&["tag", "v2"]);

        let references = sandbox.repository.references().unwrap();
        let names: Vec<_> = references.local.iter().map(|branch| branch.name.as_str()).collect();
        assert_eq!(names, ["feature/x", "main"]);
        assert_eq!(references.current().unwrap().name, "feature/x");
        let main = &references.local[1];
        assert_eq!((main.ahead, main.behind, main.upstream_gone), (1, 0, false));
        assert_eq!(main.upstream.as_deref(), Some("origin/main"));
        assert_eq!(references.remote[0].full_name(), "origin/main");
        let tags: Vec<_> = references.tags.iter().map(|tag| tag.name.as_str()).collect();
        assert_eq!(tags, ["v10", "v2", "v1"]);
        // The tag with a message points to the same commit.
        assert_eq!(references.tags[0].hash, references.tags[1].hash);
        assert_eq!(references.head.as_ref(), Some(&references.local[0].hash));
    }

    #[test]
    fn suggests_the_server_of_the_branch_or_origin() {
        let branch = |upstream: &str| LocalBranch {
            is_current: true,
            upstream: Some(upstream.into()),
            ..LocalBranch::default()
        };
        let remotes = |names: &[&str]| names.iter().map(|it| it.to_string()).collect();
        let mut references = References {
            remotes: remotes(&["ana", "ana/casa", "origin"]),
            ..References::default()
        };
        assert_eq!(references.main_remote(), Some("origin"));
        references.local = vec![branch("ana/casa/x")];
        assert_eq!(references.main_remote(), Some("ana/casa"));
        references.local = vec![branch("anais/x")];
        references.remotes = remotes(&["ana"]);
        assert_eq!(references.main_remote(), Some("ana"));
        assert_eq!(References::default().main_remote(), None);
    }

    #[test]
    fn reads_what_only_a_server_can_cause() {
        let line = |name: &str, track: &str| {
            format!(" \0refs/heads/{name}\0\0a1\0\0origin/{name}\0{track}\0origin\n")
        };
        let mut text = line("a", "ahead 2, behind 13") + &line("b", "gone");
        text += " \0refs/remotes/origin/HEAD\0refs/remotes/origin/a\0a1\0\0\0\0\n";
        text += " \0refs/remotes/ana/casa/x/y\0\0a1\0\0\0\0\n";
        let references = parse(&text, "ana\nana/casa\norigin\n");
        assert_eq!((references.local[0].ahead, references.local[0].behind), (2, 13));
        assert!(references.local[1].upstream_gone);
        assert_eq!(references.local[0].sends_to.as_deref(), Some("origin"));
        let other = " \0refs/heads/x\0\0a1\0\0origin/main\0\0";
        for (push, expected) in [("origin", None), ("fork", Some("fork")), ("", None)] {
            let references = parse(&format!("{other}{push}\n"), "origin\nfork\n");
            assert_eq!(references.local[0].sends_to.as_deref(), expected, "{push}");
        }
        assert_eq!(references.remote.len(), 1);
        assert_eq!(references.remote[0].remote, "ana/casa");
        assert_eq!(references.remote[0].name, "x/y");
    }
}
