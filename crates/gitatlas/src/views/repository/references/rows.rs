//! What the panel lists: the groups, and what each one has.

use std::collections::BTreeSet;

use gitatlas_core::{
    config::{ClosedGroups, STASHES, TAGS},
    vcs::git::{LocalBranch, References, Stash, Submodule, Worktree},
};

use super::super::{menu::Target, seen::Seen};
use crate::{
    assets::AppIcon,
    text::{apart, count},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Local,
    /// One for each server. They open and close together.
    Remote,
    Worktrees,
    Submodules,
    Tags,
    Stashes,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Local => "Locais",
            Self::Remote => "Remotos",
            Self::Worktrees => "Worktrees",
            Self::Submodules => "Submódulos",
            Self::Tags => "Tags",
            Self::Stashes => "Stashes",
        }
    }

    pub fn icon(self) -> AppIcon {
        match self {
            Self::Local => AppIcon::Desktop,
            Self::Remote => AppIcon::Globe,
            Self::Worktrees => AppIcon::FolderOpen,
            Self::Submodules => AppIcon::Box,
            Self::Tags => AppIcon::Tag,
            Self::Stashes => AppIcon::Archive,
        }
    }

    /// The start of the name of all that is in it. What is in the first group is only hidden one by
    /// one, and folders are not in the graph.
    pub fn reference(self, name: &str) -> Option<String> {
        match self {
            Self::Local | Self::Worktrees | Self::Submodules => None,
            Self::Remote => Some(format!("refs/remotes/{name}/")),
            Self::Tags => Some(TAGS.into()),
            Self::Stashes => Some(STASHES.into()),
        }
    }

    /// What the menu of its title is about.
    pub fn target(self, name: &str) -> Option<Target> {
        match self {
            Self::Submodules => Some(Target::Submodules),
            Self::Remote => Some(Target::Server(name.to_owned())),
            _ => self.reference(name).map(Target::Group),
        }
    }

    fn is_closed(self, closed: ClosedGroups) -> bool {
        match self {
            Self::Local => closed.local,
            Self::Remote => closed.remote,
            Self::Worktrees => closed.worktrees,
            Self::Submodules => closed.submodules,
            Self::Tags => closed.tags,
            Self::Stashes => closed.stashes,
        }
    }

    pub fn toggle(self, closed: &mut ClosedGroups) {
        let group = match self {
            Self::Local => &mut closed.local,
            Self::Remote => &mut closed.remote,
            Self::Worktrees => &mut closed.worktrees,
            Self::Submodules => &mut closed.submodules,
            Self::Tags => &mut closed.tags,
            Self::Stashes => &mut closed.stashes,
        };
        *group = !*group;
    }
}

/// How a branch is on the other side, in few signs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sign {
    #[default]
    None,
    /// The same here and on the server.
    Same,
    Apart {
        ahead: usize,
        behind: usize,
    },
    Note(&'static str),
    /// A submodule at the commit that the project uses.
    InPlace,
    /// One at another commit, with how many it has and lacks, if it knows.
    Moved(Option<(usize, usize)>),
}

impl Sign {
    fn local(branch: &LocalBranch, references: &References) -> Self {
        match (branch.ahead, branch.behind) {
            // Without a server, every branch is only here.
            _ if references.remotes.is_empty() => Self::None,
            _ if branch.upstream_gone => Self::Note("remoto apagado"),
            _ if branch.upstream.is_none() => {
                match references.remote.iter().any(|it| it.name == branch.name) {
                    true => Self::Note("sem ligação"),
                    false => Self::Note("só aqui"),
                }
            }
            (0, 0) => Self::Same,
            (ahead, behind) => Self::Apart { ahead, behind },
        }
    }

    /// The same, in words.
    fn words(self) -> Option<String> {
        let part =
            |number: usize, what: &str| (number > 0).then(|| format!("{number} para {what}"));
        match self {
            Self::None => None,
            Self::Same => Some("igual ao remoto".into()),
            Self::Note(note) => Some(note.into()),
            Self::InPlace => Some("no commit do projeto".into()),
            Self::Moved(distance) => Some(moved(distance)),
            Self::Apart { ahead, behind } => {
                let parts = [part(ahead, "enviar"), part(behind, "puxar")];
                Some(parts.into_iter().flatten().collect::<Vec<_>>().join(", "))
            }
        }
    }
}

pub fn moved(distance: Option<(usize, usize)>) -> String {
    distance.map_or_else(|| "outro commit".into(), |(ahead, behind)| apart(ahead, behind))
}

/// A branch, a folder, a tag or a stash, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// What tells it from the others of its group: two stashes may have the same message.
    pub key: String,
    pub name: String,
    pub hash: String,
    pub is_current: bool,
    pub sign: Sign,
    /// The branch of another folder.
    pub branch: Option<String>,
    /// How many files changed in it.
    pub changed: usize,
    pub is_pinned: bool,
    /// One of the few that the graph has.
    pub is_alone: bool,
    /// Out of the graph.
    pub is_hidden: bool,
    /// More about it, for when the mouse stops over it.
    pub note: Option<String>,
    pub target: Target,
}

impl Item {
    fn new(key: impl Into<String>, hash: &str, target: Target) -> Self {
        let key = key.into();
        Self {
            name: key.clone(),
            key,
            hash: hash.to_owned(),
            is_current: false,
            sign: Sign::None,
            branch: None,
            changed: 0,
            is_pinned: false,
            is_alone: false,
            is_hidden: false,
            note: None,
            target,
        }
    }

    /// The folders, with the last slash, and what comes after them.
    pub fn parts(&self) -> (&str, &str) {
        match self.target {
            Target::Stash(_) | Target::Worktree { .. } => ("", &self.name),
            _ => self.name.split_at(self.name.rfind('/').map_or(0, |slash| slash + 1)),
        }
    }

    pub fn label(&self) -> String {
        if let Target::Stash(_) = self.target {
            return format!("{}, stash", self.name);
        }
        let current = self.is_current.then(|| "atual".to_owned());
        let mark = |is: bool, text: &str| is.then(|| text.to_owned());
        let name = match self.target {
            Target::Worktree { .. } => &self.name,
            _ => &self.key,
        };
        let changed = || count(self.changed, "arquivo alterado", "arquivos alterados");
        let parts = [
            Some(name.clone()),
            current,
            self.branch.clone(),
            (self.changed > 0).then(changed),
            self.sign.words(),
            mark(self.is_pinned, "no topo"),
            mark(self.is_alone, "escolhida para o grafo"),
            mark(self.is_hidden, "fora do grafo"),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }

    pub fn about(&self) -> String {
        match &self.note {
            Some(note) => format!("{}\n{note}", self.key),
            None => self.key.clone(),
        }
    }
}

fn local(references: &References) -> Vec<Item> {
    let detached = references.head.as_ref().filter(|_| references.current().is_none());
    let detached = detached.map(|hash| Item {
        is_current: true,
        note: Some("Fora de uma branch".into()),
        ..Item::new(
            format!("HEAD em {}", hash.get(..7).unwrap_or(hash)),
            hash,
            Target::Commit(hash.clone()),
        )
    });
    let branches = references.local.iter().map(|branch| {
        let sign = Sign::local(branch, references);
        let (name, is_current) = (branch.name.clone(), branch.is_current);
        let note = match (&branch.upstream, sign) {
            (Some(upstream), _) if branch.upstream_gone => {
                Some(format!("{upstream} foi apagada no servidor"))
            }
            (Some(upstream), Sign::Same) => Some(format!("Igual a {upstream}")),
            (Some(upstream), _) => {
                let words = sign.words().unwrap_or_default();
                Some(format!("Acompanha {upstream}: {words}"))
            }
            (None, Sign::Note("só aqui")) => Some("Nunca foi enviada".into()),
            (None, Sign::Note(_)) => {
                Some("Há uma com o mesmo nome no servidor, mas esta não a acompanha".into())
            }
            (None, _) => None,
        };
        let target = Target::branch(branch);
        Item { is_current, sign, note, ..Item::new(name, &branch.hash, target) }
    });
    detached.into_iter().chain(branches).collect()
}

fn remote(references: &References, remote: &str) -> Vec<Item> {
    let branches = references.remote.iter().filter(|it| it.remote == remote);
    let item = |name: &String, hash: &str| {
        let full = format!("{remote}/{name}");
        let is_here = references
            .local
            .iter()
            .any(|it| it.name == *name || it.upstream.as_ref() == Some(&full));
        let target = Target::Remote { remote: remote.to_owned(), name: name.clone() };
        let sign = if is_here { Sign::None } else { Sign::Note("só no remoto") };
        let note = (!is_here).then(|| "Mudar para ela cria a branch neste computador".into());
        Item { name: name.clone(), sign, note, ..Item::new(full, hash, target) }
    };
    branches.map(|it| item(&it.name, &it.hash)).collect()
}

/// The folder of the repository on screen, and the others.
fn worktrees(worktrees: &[Worktree]) -> Vec<Item> {
    let item = |it: &Worktree| {
        let target = Target::Worktree {
            path: it.path.clone(),
            is_here: it.is_here,
            is_main: it.is_main,
            is_missing: it.is_missing,
        };
        let branch = it.branch.clone().unwrap_or_else(|| "fora de uma branch".into());
        Item {
            name: it.name(),
            is_current: it.is_here,
            sign: match () {
                () if it.is_here => Sign::Note("aqui"),
                () if it.is_missing => Sign::Note("pasta sumiu"),
                () => Sign::None,
            },
            note: Some(branch.clone()),
            branch: (!it.is_here).then_some(branch),
            changed: it.changed,
            ..Item::new(it.path.to_string_lossy(), it.head.as_deref().unwrap_or_default(), target)
        }
    };
    worktrees.iter().map(item).collect()
}

fn inner(submodules: &[Submodule]) -> Vec<Item> {
    let item = |it: &Submodule| {
        let target = Target::Submodule {
            path: it.path.clone(),
            url: it.url.clone(),
            is_started: it.folder.is_some(),
            can_update: !it.is_same() && !it.is_conflicted,
        };
        Item {
            sign: match () {
                () if it.is_conflicted => Sign::Note("em conflito"),
                () if it.is_same() => Sign::InPlace,
                () if it.folder.is_none() => Sign::Note("não iniciado"),
                () => Sign::Moved(it.apart),
            },
            note: it.url.clone(),
            changed: it.changed,
            // Its commits are not in this graph.
            ..Item::new(it.path.to_string_lossy(), "", target)
        }
    };
    submodules.iter().map(item).collect()
}

fn tags(references: &References) -> Vec<Item> {
    let item = |name: &String, hash: &String| {
        let target = Target::Tag { name: name.clone(), hash: hash.clone() };
        Item::new(name, hash, target)
    };
    references.tags.iter().map(|it| item(&it.name, &it.hash)).collect()
}

fn stashes(references: &References) -> Vec<Item> {
    let item = |stash: &Stash| Item {
        name: stash.message.clone(),
        ..Item::new(&stash.hash, &stash.hash, Target::Stash(stash.hash.clone()))
    };
    references.stashes.iter().map(item).collect()
}

/// What is in folders of its own.
#[derive(Debug, Default)]
pub struct Folders {
    /// Every folder of the repository, with this one.
    pub worktrees: Vec<Worktree>,
    /// Other repositories inside this one.
    pub submodules: Vec<Submodule>,
}

/// The groups in order, each with its title.
fn groups(references: &References, folders: &Folders) -> Vec<(Group, String, Vec<Item>)> {
    let title = |group: Group, items| (group, group.title().to_owned(), items);
    let mut groups = vec![title(Group::Local, local(references))];
    let read = references.remote.iter().map(|branch| &branch.remote);
    let remotes: BTreeSet<_> = references.remotes.iter().chain(read).collect();
    let of_server = |name: &String| (Group::Remote, name.clone(), remote(references, name));
    groups.extend(remotes.into_iter().map(of_server));
    // Almost every repository is in a single folder, and then there is nothing to tell.
    if folders.worktrees.len() > 1 {
        groups.push(title(Group::Worktrees, worktrees(&folders.worktrees)));
    }
    if !folders.submodules.is_empty() {
        groups.push(title(Group::Submodules, inner(&folders.submodules)));
    }
    groups.push(title(Group::Tags, tags(references)));
    groups.push(title(Group::Stashes, stashes(references)));
    groups
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Title { group: Group, name: String, count: usize, is_open: bool, is_hidden: bool },
    Item(Group, Item),
}

/// Tells a row from the others, whatever comes before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Title(Group, String),
    Item(Group, String),
}

impl Row {
    pub fn key(&self) -> Key {
        match self {
            Self::Title { group, name, .. } => Key::Title(*group, name.clone()),
            Self::Item(group, item) => Key::Item(*group, item.key.clone()),
        }
    }
}

/// The pinned ones first, and with the signs of what the graph has.
fn mark(items: &mut [Item], seen: &Seen) {
    for item in items.iter_mut() {
        let Some(name) = item.target.reference() else { continue };
        item.is_pinned = seen.filter.pinned.contains(&name);
        item.is_alone = seen.is_alone(&name);
        item.is_hidden = !item.is_current && seen.filter.is_hidden(&name);
    }
    // Out of a branch, what is checked out is not one of them.
    let is_first = |item: &Item| item.is_pinned || matches!(item.target, Target::Commit(_));
    items.sort_by_key(|item| !is_first(item));
}

pub fn rows(
    references: &References,
    folders: &Folders,
    closed: ClosedGroups,
    query: &str,
    seen: &Seen,
) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let mut rows = Vec::new();
    for (group, name, mut items) in groups(references, folders) {
        items.retain(|item| {
            let text = match (group, &item.branch) {
                (Group::Stashes, _) => item.name.clone(),
                (Group::Worktrees, branch) => {
                    format!("{} {}", item.name, branch.as_deref().unwrap_or_default())
                }
                _ => item.key.clone(),
            };
            text.to_lowercase().contains(&query)
        });
        // A search is for what is there, wherever it is.
        let is_open = !query.is_empty() || !group.is_closed(closed);
        if items.is_empty() && !query.is_empty() {
            continue;
        }
        mark(&mut items, seen);
        let is_hidden = group.reference(&name).is_some_and(|it| seen.filter.is_hidden(&it));
        rows.push(Row::Title { group, name, count: items.len(), is_open, is_hidden });
        if is_open {
            rows.extend(items.into_iter().map(|item| Row::Item(group, item)));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use gitatlas_core::{
        config::{GraphChange, GraphFilter},
        vcs::git::{RemoteBranch, Tag},
    };

    use super::*;

    fn branch(name: &str) -> LocalBranch {
        LocalBranch { name: name.into(), ..LocalBranch::default() }
    }

    fn on_server(remote: &str, name: &str) -> RemoteBranch {
        RemoteBranch { remote: remote.into(), name: name.into(), hash: "a".into() }
    }

    fn references() -> References {
        References {
            local: vec![branch("develop"), branch("feature/Atlas-009")],
            remote: vec![on_server("origin", "develop")],
            tags: vec![Tag { name: "v1".into(), hash: "a".into() }],
            remotes: vec!["origin".into()],
            ..References::default()
        }
    }

    fn drawn(closed: ClosedGroups, query: &str) -> Vec<String> {
        rows(&references(), &Folders::default(), closed, query, &Seen::default())
            .into_iter()
            .map(|row| match row {
                Row::Title { name, count, is_open, .. } => {
                    format!("{name} {count}{}", if is_open { "" } else { " ..." })
                }
                Row::Item(_, item) => item.key,
            })
            .collect()
    }

    #[test]
    fn a_closed_group_only_shows_how_many_it_has() {
        let closed = ClosedGroups { local: true, ..ClosedGroups::default() };
        let expected = ["Locais 2 ...", "origin 1", "origin/develop", "Tags 1", "v1", "Stashes 0"];
        assert_eq!(drawn(closed, ""), expected);
    }

    #[test]
    fn a_search_looks_inside_closed_groups_and_hides_the_rest() {
        let closed =
            ClosedGroups { local: true, remote: true, tags: true, ..ClosedGroups::default() };
        assert_eq!(drawn(closed, " ATLAS "), ["Locais 1", "feature/Atlas-009"]);
        let expected = ["Locais 1", "develop", "origin 1", "origin/develop"];
        assert_eq!(drawn(closed, "dev"), expected);
        assert!(drawn(closed, "nada").is_empty());
    }

    #[test]
    fn what_was_chosen_for_the_graph_has_signs() {
        let mut filter = GraphFilter::default();
        filter.change(GraphChange::Pin("refs/heads/feature/Atlas-009".into()));
        filter.change(GraphChange::Hide("refs/remotes/origin/".into()));
        filter.change(GraphChange::Hide("refs/heads/develop".into()));
        let seen = Seen::new(&filter, &references());
        let rows = rows(&references(), &Folders::default(), ClosedGroups::default(), "", &seen);
        let told = rows.iter().map(|row| match row {
            Row::Title { name, is_hidden, .. } => format!("{name} {is_hidden}"),
            Row::Item(_, item) => item.label(),
        });
        let expected = [
            "Locais false",
            "feature/Atlas-009, só aqui, no topo",
            "develop, sem ligação, fora do grafo",
            "origin true",
            "origin/develop, fora do grafo",
            "Tags false",
            "v1",
            "Stashes false",
        ];
        assert_eq!(told.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_submodule_tells_where_it_is() {
        let label = |folder: Option<&str>, apart, is_conflicted| {
            let folder = folder.map(str::to_owned);
            let (path, project) = ("vendor/lib".into(), "a".into());
            let it =
                Submodule { path, project, folder, apart, is_conflicted, ..Submodule::default() };
            inner(&[it])[0].label()
        };
        assert_eq!(label(None, None, false), "vendor/lib, não iniciado");
        assert_eq!(label(Some("a"), Some((0, 0)), false), "vendor/lib, no commit do projeto");
        assert_eq!(label(Some("b"), Some((2, 1)), false), "vendor/lib, 2 à frente, 1 atrás");
        assert_eq!(label(Some("b"), None, false), "vendor/lib, outro commit");
        assert_eq!(label(Some("a"), Some((0, 0)), true), "vendor/lib, em conflito");
    }

    #[test]
    fn each_server_has_its_group() {
        let mut references = references();
        references.remotes = vec!["ana".into(), "origin".into()];
        references.remote.push(on_server("ana", "x"));
        let groups = groups(&references, &Folders::default());
        let names = groups.iter().map(|(_, name, items)| (name.as_str(), items.len()));
        let names: Vec<_> = names.collect();
        assert_eq!(names, [("Locais", 2), ("ana", 1), ("origin", 1), ("Tags", 1), ("Stashes", 0)]);
        assert_eq!(groups[1].2[0].label(), "ana/x, só no remoto");
        assert_eq!(groups[2].2[0].label(), "origin/develop");
    }

    #[test]
    fn what_is_checked_out_shows_even_outside_a_branch() {
        let head = References { head: Some("0123456789".into()), ..references() };
        let items = local(&head);
        assert_eq!((items[0].name.as_str(), items[0].is_current), ("HEAD em 0123456", true));
    }

    #[test]
    fn tells_what_is_here_and_what_is_on_the_server() {
        let follows = |ahead, behind| LocalBranch {
            upstream: Some("origin/x".into()),
            ahead,
            behind,
            ..branch("a/b/x")
        };
        let label = |branch: LocalBranch, remotes: &[&str]| {
            let remotes = remotes.iter().map(|&it| it.to_owned()).collect();
            let all = References { local: vec![branch], remotes, ..references() };
            local(&all)[0].label()
        };
        let server = ["origin"];
        assert_eq!(label(follows(0, 0), &server), "a/b/x, igual ao remoto");
        assert_eq!(label(follows(2, 1), &server), "a/b/x, 2 para enviar, 1 para puxar");
        let gone = LocalBranch { upstream_gone: true, ..follows(0, 0) };
        assert_eq!(label(gone, &server), "a/b/x, remoto apagado");
        assert_eq!(label(branch("novo"), &server), "novo, só aqui");
        assert_eq!(label(branch("develop"), &server), "develop, sem ligação");
        assert_eq!(label(branch("novo"), &[]), "novo");
        let target = Target::Commit("a".into());
        assert_eq!(Item::new("a/b/c", "a", target).parts(), ("a/b/", "c"));
    }
}
