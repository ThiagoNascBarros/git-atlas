//! Git Flow: which branches a repository starts and finishes, and what the next one is called.

use std::{collections::BTreeSet, path::PathBuf};

use super::{GitError, References, Repository};

/// The names that a repository uses. The same keys as the `git-flow` tool, so that both agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub main: String,
    pub develop: String,
    pub feature: String,
    pub release: String,
    pub hotfix: String,
    pub tag: String,
}

impl Default for Flow {
    fn default() -> Self {
        let [main, develop, feature, release, hotfix, tag] =
            ["main", "develop", "feature/", "release/", "hotfix/", "v"].map(str::to_owned);
        Self { main, develop, feature, release, hotfix, tag }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    Feature,
    Release,
    Hotfix,
}

impl FlowKind {
    pub const ALL: [Self; 3] = [Self::Feature, Self::Release, Self::Hotfix];

    pub fn name(self) -> &'static str {
        match self {
            Self::Feature => "feature",
            Self::Release => "release",
            Self::Hotfix => "hotfix",
        }
    }
}

/// Where something starts, as Git knows it and as the user reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowOrigin {
    pub revision: String,
    pub name: String,
    /// The branch on the server has more than the one that is here, by this much.
    pub ahead: usize,
}

/// What finishing a branch is going to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishPlan {
    pub branch: String,
    pub kind: FlowKind,
    /// `None` for a feature.
    pub tag: Option<String>,
    /// In the order they get it.
    pub receivers: Vec<Receiver>,
}

/// A branch that gets what was made in another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receiver {
    pub name: String,
    pub(crate) state: ReceiverState,
    /// The files that both changed in the same place. `None` when this Git is too old to tell.
    pub conflicts: Option<Vec<PathBuf>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReceiverState {
    Ready,
    /// The one that it follows only has more, so it goes there first.
    Behind(String),
    /// It is only on the server.
    Missing(String),
}

impl Receiver {
    /// The branch on the server that it goes to first.
    pub fn follows(&self) -> Option<&str> {
        match &self.state {
            ReceiverState::Ready => None,
            ReceiverState::Behind(there) | ReceiverState::Missing(there) => Some(there),
        }
    }

    /// The commit it will be at, before getting anything.
    pub(crate) fn tip(&self) -> String {
        match &self.state {
            ReceiverState::Ready => format!("refs/heads/{}", self.name),
            ReceiverState::Behind(there) | ReceiverState::Missing(there) => {
                format!("refs/remotes/{there}")
            }
        }
    }
}

impl Flow {
    /// The value and the key of each name.
    pub(crate) fn keys(&self) -> [(&'static str, &String); 6] {
        [
            ("gitflow.branch.master", &self.main),
            ("gitflow.branch.develop", &self.develop),
            ("gitflow.prefix.feature", &self.feature),
            ("gitflow.prefix.release", &self.release),
            ("gitflow.prefix.hotfix", &self.hotfix),
            ("gitflow.prefix.versiontag", &self.tag),
        ]
    }

    /// `text` is the answer of `git config -z`.
    fn read(text: &str, references: &References) -> Self {
        let mut flow = Self::default();
        if !references.has_branch("main") && references.has_branch("master") {
            flow.main = "master".to_owned();
        }
        for (key, value) in text.split('\0').filter_map(|entry| entry.split_once('\n')) {
            let name = match key {
                "gitflow.branch.master" => &mut flow.main,
                "gitflow.branch.develop" => &mut flow.develop,
                "gitflow.prefix.feature" => &mut flow.feature,
                "gitflow.prefix.release" => &mut flow.release,
                "gitflow.prefix.hotfix" => &mut flow.hotfix,
                "gitflow.prefix.versiontag" => &mut flow.tag,
                _ => continue,
            };
            // Only the tags may have nothing before the version.
            if !value.is_empty() || key == "gitflow.prefix.versiontag" {
                value.clone_into(name);
            }
        }
        flow
    }

    /// No name is taken for another.
    pub(crate) fn is_clear(&self) -> bool {
        let prefixes = FlowKind::ALL.map(|kind| self.prefix(kind));
        let different: BTreeSet<_> = prefixes.into_iter().collect();
        self.main != self.develop && different.len() == 3 && !different.contains("")
    }

    pub fn prefix(&self, kind: FlowKind) -> &str {
        match kind {
            FlowKind::Feature => &self.feature,
            FlowKind::Release => &self.release,
            FlowKind::Hotfix => &self.hotfix,
        }
    }

    /// Where it starts.
    pub fn base(&self, kind: FlowKind) -> &str {
        match kind {
            FlowKind::Feature | FlowKind::Release => &self.develop,
            FlowKind::Hotfix => &self.main,
        }
    }

    /// Where it goes when it is finished, in this order.
    pub fn targets(&self, kind: FlowKind) -> Vec<&str> {
        match kind {
            FlowKind::Feature => vec![&self.develop],
            FlowKind::Release | FlowKind::Hotfix => vec![&self.main, &self.develop],
        }
    }

    /// What this branch is, and its name without the prefix.
    pub fn of<'a>(&self, branch: &'a str) -> Option<(FlowKind, &'a str)> {
        let mut kinds = FlowKind::ALL.into_iter();
        kinds.find_map(|kind| {
            let name = branch.strip_prefix(self.prefix(kind))?;
            (!name.is_empty()).then_some((kind, name))
        })
    }

    /// The tag that finishing this branch makes.
    pub fn tag_of(&self, branch: &str) -> Option<String> {
        let (kind, name) = self.of(branch)?;
        (kind != FlowKind::Feature).then(|| format!("{}{name}", self.tag))
    }

    /// `None` when the branch is nowhere. When the server only has more, that is the one: starting
    /// from what is old would only be to join it later.
    pub fn origin(&self, kind: FlowKind, references: &References) -> Option<FlowOrigin> {
        let base = self.base(kind);
        let on_server = |name: &str, ahead| FlowOrigin {
            revision: format!("refs/remotes/{name}"),
            name: name.to_owned(),
            ahead,
        };
        if let Some(local) = references.local.iter().find(|it| it.name == base) {
            return Some(match &local.upstream {
                Some(upstream) if local.behind > 0 && local.ahead == 0 => {
                    on_server(upstream, local.behind)
                }
                _ => {
                    let revision = format!("refs/heads/{base}");
                    FlowOrigin { revision, name: base.to_owned(), ahead: 0 }
                }
            });
        }
        references.on_server(base).map(|name| on_server(&name, 0))
    }

    /// The next number after the ones there are, such as `Atlas-023`, or the next version.
    pub fn suggestion(&self, kind: FlowKind, references: &References) -> Option<String> {
        if kind == FlowKind::Feature {
            let local = references.local.iter().map(|it| it.name.as_str());
            let all = local.chain(references.remote.iter().map(|it| it.name.as_str()));
            let numbered = all.filter_map(|name| numbered(name.strip_prefix(&self.feature)?));
            let (word, number, width) = numbered.max_by_key(|(_, number, _)| *number)?;
            return Some(format!("{word}-{:0width$}", number.checked_add(1)?));
        }
        let versions = references.tags.iter();
        let last = versions.filter_map(|it| version(it.name.strip_prefix(&self.tag)?)).max();
        let [major, minor, patch] = last.unwrap_or_default();
        Some(match kind {
            FlowKind::Hotfix => format!("{major}.{minor}.{}", patch.checked_add(1)?),
            _ => format!("{major}.{}.0", minor.checked_add(1)?),
        })
    }
}

/// `Atlas-022` is the word, the number and how many digits it has.
fn numbered(name: &str) -> Option<(&str, u64, usize)> {
    let (word, digits) = name.rsplit_once('-')?;
    let is_plain = !word.is_empty() && !word.contains('/');
    let is_number = !digits.is_empty() && digits.bytes().all(|it| it.is_ascii_digit());
    (is_plain && is_number).then(|| Some((word, digits.parse().ok()?, digits.len())))?
}

/// Three numbers. What is still being tried, such as `1.0.0-rc.1`, does not count.
fn version(name: &str) -> Option<[u64; 3]> {
    let numbers: Option<Vec<_>> = name.split('.').map(|part| part.parse().ok()).collect();
    numbers?.try_into().ok()
}

impl Repository {
    pub(super) fn flow_config(&self) -> Result<String, GitError> {
        match self.run(["config", "-z", "--get-regexp", r"^gitflow\."]) {
            // Quiet: there is nothing about it.
            Err(GitError::Failed(text)) if text.is_empty() => Ok(String::new()),
            output => Ok(String::from_utf8_lossy(&output?).into_owned()),
        }
    }

    /// What finishing this branch would do. Fails when there is something to solve before.
    pub fn finish_plan(&self, branch: &str) -> Result<FinishPlan, GitError> {
        let references = self.references()?;
        let flow = &references.flow;
        if !flow.is_clear() {
            return Err(GitError::BadFlow);
        }
        let not_flow = || GitError::NotFlow(branch.to_owned());
        let (kind, _) = flow.of(branch).ok_or_else(not_flow)?;
        let own = references.local.iter().find(|it| it.name == branch).ok_or_else(not_flow)?;
        if let Some(upstream) = own.upstream.as_ref().filter(|_| own.behind > 0) {
            return Err(GitError::BranchBehind(branch.to_owned(), upstream.clone()));
        }
        let tag = flow.tag_of(branch);
        if let Some(tag) =
            tag.as_ref().filter(|tag| references.tags.iter().any(|it| it.name == **tag))
        {
            return Err(GitError::TagExists(tag.clone()));
        }
        let mut receivers = Vec::new();
        for name in flow.targets(kind) {
            let state = match references.local.iter().find(|it| it.name == name) {
                None => {
                    let missing = || GitError::BranchMissing(name.to_owned());
                    ReceiverState::Missing(references.on_server(name).ok_or_else(missing)?)
                }
                Some(local) => match &local.upstream {
                    Some(upstream) if local.behind > 0 && local.ahead > 0 => {
                        return Err(GitError::BranchesApart(name.to_owned(), upstream.clone()));
                    }
                    Some(upstream) if local.behind > 0 => ReceiverState::Behind(upstream.clone()),
                    _ => ReceiverState::Ready,
                },
            };
            let mut receiver = Receiver { name: name.to_owned(), state, conflicts: None };
            let preview = self.merge_preview(&receiver.tip(), &format!("refs/heads/{branch}"))?;
            // The way back always has at least the commit of the merge.
            if preview.incoming == 0 && receivers.is_empty() {
                return Err(GitError::NothingToMerge(name.to_owned()));
            }
            receiver.conflicts = preview.conflicts;
            receivers.push(receiver);
        }
        // It only may stop at the last one: in the middle, nobody would do what is left.
        if let [first, _, ..] = receivers.as_slice()
            && let Some(files) = first.conflicts.as_ref().filter(|files| !files.is_empty())
        {
            let (into, from) = (first.name.clone(), branch.to_owned());
            return Err(GitError::FlowConflicts { into, from, files: files.clone() });
        }
        Ok(FinishPlan { branch: branch.to_owned(), kind, tag, receivers })
    }

    pub(super) fn flow(&self, references: &References) -> Result<Flow, GitError> {
        Ok(Flow::read(&self.flow_config()?, references))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{LocalBranch, RemoteBranch, Tag, testing::Sandbox};
    use super::*;

    fn local(name: &str) -> LocalBranch {
        LocalBranch { name: name.into(), ..LocalBranch::default() }
    }

    fn remote(name: &str) -> RemoteBranch {
        RemoteBranch { remote: "origin".into(), name: name.into(), hash: "a".into() }
    }

    fn references(local_names: &[&str], remote_names: &[&str], tags: &[&str]) -> References {
        References {
            local: local_names.iter().map(|it| local(it)).collect(),
            remote: remote_names.iter().map(|it| remote(it)).collect(),
            tags: tags.iter().map(|it| Tag { name: it.to_string(), hash: "a".into() }).collect(),
            remotes: vec!["origin".into()],
            ..References::default()
        }
    }

    #[test]
    fn suggests_what_comes_next() {
        let flow = Flow::default();
        let of = |kind, references: &References| flow.suggestion(kind, references);
        let known = references(
            &["feature/Atlas-009", "feature/x", "fix/Atlas-900", "feature/a/b-990"],
            &["feature/Atlas-022"],
            &["v0.3.0", "v0.10.2", "v1.0.0-rc.1", "0.99.0", "v2"],
        );
        assert_eq!(of(FlowKind::Feature, &known).as_deref(), Some("Atlas-023"));
        assert_eq!(of(FlowKind::Release, &known).as_deref(), Some("0.11.0"));
        assert_eq!(of(FlowKind::Hotfix, &known).as_deref(), Some("0.10.3"));
        let none = References::default();
        assert_eq!(of(FlowKind::Feature, &none), None);
        assert_eq!(of(FlowKind::Release, &none).as_deref(), Some("0.1.0"));
    }

    #[test]
    fn starts_from_the_newest_of_the_two() {
        let flow = Flow::default();
        let name = |references: &References| {
            flow.origin(FlowKind::Feature, references).map(|it| (it.revision, it.ahead))
        };
        let mut known = references(&["develop"], &["develop"], &[]);
        assert_eq!(name(&known), Some(("refs/heads/develop".into(), 0)));
        known.local[0].upstream = Some("origin/develop".into());
        known.local[0].behind = 2;
        assert_eq!(name(&known), Some(("refs/remotes/origin/develop".into(), 2)));
        known.local[0].ahead = 1;
        assert_eq!(name(&known), Some(("refs/heads/develop".into(), 0)));
        known.local.clear();
        assert_eq!(name(&known), Some(("refs/remotes/origin/develop".into(), 0)));
        known.remote.clear();
        assert_eq!(name(&known), None);
    }

    #[test]
    fn knows_a_branch_by_its_prefix() {
        let flow = Flow { hotfix: "fix/".into(), tag: String::new(), ..Flow::default() };
        assert_eq!(flow.of("feature/x"), Some((FlowKind::Feature, "x")));
        assert_eq!(flow.of("fix/1.0.1"), Some((FlowKind::Hotfix, "1.0.1")));
        assert_eq!(flow.of("hotfix/1.0.1"), None);
        assert_eq!(flow.of("release/"), None);
        assert_eq!(flow.tag_of("fix/1.0.1").as_deref(), Some("1.0.1"));
        assert_eq!(flow.tag_of("feature/x"), None);
    }

    #[test]
    fn reads_the_same_names_as_the_git_flow_tool() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        sandbox.git(&["branch", "-m", "master"]);
        let flow = || sandbox.repository.references().unwrap().flow;
        assert_eq!(flow(), Flow { main: "master".into(), ..Flow::default() });
        let state = sandbox.repository.references_state().unwrap();
        sandbox.git(&["config", "gitflow.prefix.feature", "tarefa/"]);
        sandbox.git(&["config", "gitflow.prefix.release", ""]);
        sandbox.git(&["config", "gitflow.prefix.versiontag", ""]);
        sandbox.git(&["config", "gitflow.branch.develop", "dev"]);
        assert_ne!(state, sandbox.repository.references_state().unwrap());
        let names = Flow {
            main: "master".into(),
            develop: "dev".into(),
            feature: "tarefa/".into(),
            tag: String::new(),
            ..Flow::default()
        };
        assert_eq!(flow(), names);
    }
}
