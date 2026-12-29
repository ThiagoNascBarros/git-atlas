//! What a right click offers on a branch, a tag, a commit or the local changes. The shortcuts of the
//! lists come from here too, so that both always do the same.

use std::path::PathBuf;

use gitatlas_core::{
    config::GraphChange,
    vcs::{
        engine::Place,
        git::{LocalBranch, Mark},
    },
};
use gpui_kit::{
    Action, App, ClipboardItem, Context, InteractiveElement,
    component::menu::{PopupMenu, PopupMenuItem},
};

use super::{StashAction, seen::Seen};
use crate::{actions, assets::AppIcon};

/// What the menu is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Branch {
        name: String,
        is_current: bool,
        /// It follows one of a server.
        can_pull: bool,
    },
    Remote {
        remote: String,
        name: String,
    },
    Tag {
        name: String,
        hash: String,
    },
    Commit(String),
    Stash(String),
    /// A folder where the repository is open.
    Worktree {
        path: PathBuf,
        is_here: bool,
        is_main: bool,
        is_missing: bool,
    },
    /// Another repository inside this one.
    Submodule {
        path: PathBuf,
        url: Option<String>,
        is_started: bool,
        /// It is not at the commit of the project, and could be.
        can_update: bool,
    },
    /// All of them.
    Submodules,
    /// All that is under a name, as in `refs/remotes/origin/`.
    Group(String),
    /// What no commit has yet.
    Changes,
}

impl Target {
    pub fn branch(branch: &LocalBranch) -> Self {
        Self::Branch {
            name: branch.name.clone(),
            is_current: branch.is_current,
            can_pull: branch.upstream.is_some() && !branch.upstream_gone,
        }
    }

    /// The whole name, that no other thing has.
    pub fn reference(&self) -> Option<String> {
        match self {
            Self::Branch { name, .. } => Some(format!("refs/heads/{name}")),
            Self::Remote { remote, name } => Some(format!("refs/remotes/{remote}/{name}")),
            Self::Tag { name, .. } => Some(format!("refs/tags/{name}")),
            Self::Group(name) => Some(name.clone()),
            Self::Commit(_)
            | Self::Stash(_)
            | Self::Worktree { .. }
            | Self::Submodule { .. }
            | Self::Submodules
            | Self::Changes => None,
        }
    }
}

/// Something to do that needs the repository or a question to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Switch(Place),
    /// These are for branches of here, that may not be the one that is checked out.
    Pull(String),
    Push(String),
    /// From here or, without it, from what is checked out.
    CreateBranch(Option<Origin>),
    Rename(String),
    Delete(String),
    DeleteRemote {
        remote: String,
        name: String,
    },
    Stash(StashAction, String),
    StageAll,
    DiscardAll,
    /// Ask what to put away.
    PutAway,
    /// Show more or less in the graph.
    Graph(GraphChange),
    Bisect(BisectStep),
    /// Ask where to work at the same time, with this branch if there is one.
    CreateWorktree(Option<String>),
    RemoveWorktree(PathBuf),
    /// Ask where a new submodule comes from.
    AddSubmodule,
    /// To the commit of the project. Without any, all of them.
    UpdateSubmodules(Vec<PathBuf>),
    /// The commit of its folder is the one of the project from now on.
    UseSubmodule(PathBuf),
    RemoveSubmodule(PathBuf),
    /// In a tab.
    OpenSubmodule(PathBuf),
    /// Show what goes to Git LFS.
    LargeFiles,
    /// The repository of this folder, in a tab.
    OpenTab(PathBuf),
    /// With the file manager of the system.
    OpenFolder(PathBuf),
    Copied(&'static str),
}

/// Of the search for the commit that brought an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BisectStep {
    Start,
    /// Tell what this commit is.
    Mark(Mark, String),
    End,
}

/// Where a new branch comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// As Git knows it.
    pub revision: String,
    /// As the user does.
    pub name: String,
}

/// The keys that do the same as an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Switch,
    CreateBranch,
    Rename,
    Delete,
    Copy,
    Isolate,
    Together,
    Hide,
    Pin,
    Good,
    Bad,
}

impl Shortcut {
    fn action(self) -> Box<dyn Action> {
        match self {
            Self::Switch => Box::new(actions::Switch),
            Self::CreateBranch => Box::new(actions::CreateBranch),
            Self::Rename => Box::new(actions::Rename),
            Self::Delete => Box::new(actions::Delete),
            Self::Copy => Box::new(actions::Copy),
            Self::Isolate => Box::new(actions::Isolate),
            Self::Together => Box::new(actions::Together),
            Self::Hide => Box::new(actions::Hide),
            Self::Pin => Box::new(actions::Pin),
            Self::Good => Box::new(actions::Good),
            Self::Bad => Box::new(actions::Bad),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Does {
    Ask(Request),
    /// Copies this and says so.
    Copy(String, &'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    icon: AppIcon,
    label: String,
    shortcut: Option<Shortcut>,
    is_danger: bool,
    does: Does,
}

fn item(icon: AppIcon, label: impl Into<String>, request: Request) -> Item {
    let does = Does::Ask(request);
    Item { icon, label: label.into(), shortcut: None, is_danger: false, does }
}

fn copy(label: &str, text: &str, told: &'static str) -> Item {
    Item {
        icon: AppIcon::Copy,
        label: label.to_owned(),
        shortcut: Some(Shortcut::Copy),
        is_danger: false,
        does: Does::Copy(text.to_owned(), told),
    }
}

impl Item {
    fn on(self, shortcut: Shortcut) -> Self {
        Self { shortcut: Some(shortcut), ..self }
    }

    fn danger(self) -> Self {
        Self { is_danger: true, ..self }
    }

    /// It changes nothing in the repository.
    fn only_reads(&self) -> bool {
        matches!(
            self.does,
            Does::Copy(..)
                | Does::Ask(
                    Request::OpenTab(_) | Request::OpenFolder(_) | Request::OpenSubmodule(_)
                )
        )
    }

    /// What there is to ask for, once what this module does by itself is done.
    fn act(&self, cx: &mut App) -> Request {
        match &self.does {
            Does::Ask(request) => request.clone(),
            Does::Copy(text, told) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Request::Copied(told)
            }
        }
    }
}

/// What the graph can have more or less of. It changes nothing in the repository.
fn graph_items(target: &Target, seen: &Seen) -> Vec<Item> {
    let Some(name) = target.reference() else { return Vec::new() };
    let item = |icon, label: &str, change: fn(String) -> GraphChange, shortcut| {
        item(icon, label, Request::Graph(change(name.clone()))).on(shortcut)
    };
    let filter = &seen.filter;
    let mut items = Vec::new();
    if !matches!(target, Target::Group(_)) {
        let is_there = filter.only.contains(&name);
        let has_others = filter.only.len() > usize::from(is_there);
        if !is_there || has_others {
            let label = "Ver só esta no grafo";
            items.push(item(AppIcon::Filter, label, GraphChange::Only, Shortcut::Isolate));
        }
        items.extend(match (is_there, has_others) {
            (true, true) => {
                let label = "Tirar esta do grafo";
                Some(item(AppIcon::Subtract, label, GraphChange::Leave, Shortcut::Together))
            }
            (true, false) => {
                let label = "Mostrar tudo no grafo";
                Some(item(AppIcon::Eye, label, |_| GraphChange::ShowAll, Shortcut::Isolate))
            }
            (false, true) => {
                let label = "Ver esta junto";
                Some(item(AppIcon::Add, label, GraphChange::Join, Shortcut::Together))
            }
            (false, false) => None,
        });
    }
    if filter.is_hidden(&name) {
        items.push(item(AppIcon::Eye, "Mostrar no grafo", GraphChange::Show, Shortcut::Hide));
    } else if !matches!(target, Target::Branch { is_current: true, .. }) {
        items.push(item(AppIcon::Eye, "Ocultar do grafo", GraphChange::Hide, Shortcut::Hide));
    }
    if !matches!(target, Target::Group(_)) {
        items.push(match filter.pinned.contains(&name) {
            true => item(AppIcon::PinOff, "Soltar do topo", GraphChange::Unpin, Shortcut::Pin),
            false => item(AppIcon::Pin, "Fixar no topo", GraphChange::Pin, Shortcut::Pin),
        });
    }
    items
}

/// The items, in groups with a line between them. An old Git only reads.
pub fn items(target: &Target, is_read_only: bool, seen: &Seen) -> Vec<Vec<Item>> {
    let switch = |label: &str, place| item(AppIcon::Checkmark, label, Request::Switch(place));
    let create = |label: &str, revision: String, name: String| {
        let request = Request::CreateBranch(Some(Origin { revision, name }));
        item(AppIcon::Branch, label, request).on(Shortcut::CreateBranch)
    };
    let copy_name = |name: &str| copy("Copiar nome", name, "Nome copiado");
    let mut groups = match target {
        Target::Branch { name, is_current, can_pull } => {
            let go = switch("Mudar para esta branch", Place::Branch(name.clone()));
            let delete = item(AppIcon::Delete, "Excluir branch", Request::Delete(name.clone()));
            let rename = item(AppIcon::Rename, "Renomear", Request::Rename(name.clone()));
            let pull = item(AppIcon::ArrowDown, "Puxar", Request::Pull(name.clone()));
            let push = item(AppIcon::ArrowUp, "Enviar", Request::Push(name.clone()));
            let server = can_pull.then_some(pull).into_iter().chain([push]).collect();
            let request = Request::CreateWorktree(Some(name.clone()));
            let elsewhere = item(AppIcon::FolderOpen, "Abrir em outra pasta", request);
            let others = |items: Vec<Item>| if *is_current { Vec::new() } else { items };
            vec![
                others(vec![go.on(Shortcut::Switch), elsewhere]),
                server,
                vec![
                    create("Criar branch daqui", format!("refs/heads/{name}"), name.clone()),
                    rename.on(Shortcut::Rename),
                    copy_name(name),
                ],
                others(vec![delete.on(Shortcut::Delete).danger()]),
            ]
        }
        Target::Remote { remote, name } => {
            let (remote, name) = (remote.clone(), name.clone());
            let full = format!("{remote}/{name}");
            let place = Place::Remote { remote: remote.clone(), name: name.clone() };
            let label = format!("Excluir do {remote}");
            let delete = item(AppIcon::Delete, label, Request::DeleteRemote { remote, name });
            vec![
                vec![switch("Mudar para esta branch", place).on(Shortcut::Switch)],
                vec![
                    create("Criar branch daqui", format!("refs/remotes/{full}"), full.clone()),
                    copy_name(&full),
                ],
                vec![delete.on(Shortcut::Delete).danger()],
            ]
        }
        Target::Tag { name, hash } => vec![
            vec![
                switch("Mudar para este commit", Place::Commit(hash.clone())).on(Shortcut::Switch),
                create("Criar branch daqui", format!("refs/tags/{name}"), name.clone()),
            ],
            vec![copy_name(name)],
        ],
        Target::Commit(hash) => {
            let short = hash.get(..7).unwrap_or(hash).to_owned();
            let mark = |icon, label: &str, mark| {
                item(icon, label, Request::Bisect(BisectStep::Mark(mark, hash.clone())))
            };
            vec![
                vec![
                    switch("Mudar para este commit", Place::Commit(hash.clone())),
                    create("Criar branch aqui", hash.clone(), format!("commit {short}")),
                ],
                vec![copy("Copiar hash", hash, "Hash copiado")],
                vec![
                    mark(AppIcon::Beaker, "Aqui ainda funcionava (bom)", Mark::Good)
                        .on(Shortcut::Good),
                    mark(AppIcon::Bug, "Aqui já tem o erro (ruim)", Mark::Bad).on(Shortcut::Bad),
                ],
            ]
        }
        Target::Stash(hash) => {
            let of = |action: StashAction| {
                let icon = match action {
                    StashAction::Apply => AppIcon::ArchiveBack,
                    StashAction::Pop => AppIcon::ArrowUp,
                    StashAction::Drop => AppIcon::Delete,
                };
                item(icon, action.name(), Request::Stash(action, hash.clone()))
            };
            vec![
                vec![of(StashAction::Apply), of(StashAction::Pop)],
                vec![of(StashAction::Drop).on(Shortcut::Delete).danger()],
            ]
        }
        Target::Worktree { path, is_here, is_main, is_missing } => {
            let open = item(AppIcon::Add, "Abrir em nova aba", Request::OpenTab(path.clone()));
            let folder =
                item(AppIcon::FolderOpen, "Abrir a pasta", Request::OpenFolder(path.clone()));
            let remove = Request::RemoveWorktree(path.clone());
            let remove = item(AppIcon::Delete, "Remover worktree", remove);
            let when = |is: bool, item: Item| is.then_some(item);
            let there = [
                when(!is_here && !is_missing, open.on(Shortcut::Switch)),
                when(!is_missing, folder),
                Some(copy("Copiar caminho", &path.to_string_lossy(), "Caminho copiado")),
            ];
            let leaves = when(!is_here && !is_main, remove.on(Shortcut::Delete).danger());
            vec![there.into_iter().flatten().collect(), leaves.into_iter().collect()]
        }
        Target::Submodule { path, url, is_started, can_update } => {
            let update = Request::UpdateSubmodules(vec![path.clone()]);
            let update = match is_started {
                true => item(AppIcon::ArrowSync, "Atualizar para o commit do projeto", update),
                false => item(AppIcon::ArrowDown, "Iniciar e baixar", update),
            };
            let open = Request::OpenSubmodule(path.clone());
            let open = item(AppIcon::Add, "Abrir em nova aba", open).on(Shortcut::Switch);
            let remove = Request::RemoveSubmodule(path.clone());
            let remove = item(AppIcon::Delete, "Remover submódulo", remove);
            let there = [can_update.then_some(update), is_started.then_some(open)];
            let address = url.iter().map(|url| copy("Copiar endereço", url, "Endereço copiado"));
            vec![
                there.into_iter().flatten().collect(),
                address.collect(),
                vec![remove.on(Shortcut::Delete).danger()],
            ]
        }
        Target::Submodules => vec![vec![
            item(AppIcon::Add, "Adicionar submódulo", Request::AddSubmodule),
            item(
                AppIcon::ArrowDown,
                "Iniciar e atualizar todos",
                Request::UpdateSubmodules(Vec::new()),
            ),
        ]],
        Target::Group(_) => Vec::new(),
        Target::Changes => vec![
            vec![
                item(AppIcon::Add, "Preparar tudo", Request::StageAll),
                item(AppIcon::Archive, "Guardar alterações", Request::PutAway),
            ],
            vec![item(AppIcon::Delete, "Descartar tudo", Request::DiscardAll).danger()],
        ],
    };
    if is_read_only {
        groups.iter_mut().for_each(|items| {
            items.retain(Item::only_reads);
        });
    }
    groups.retain(|items| !items.is_empty());
    let graph = graph_items(target, seen);
    if !graph.is_empty() {
        // After going there, and before what is about the name.
        let is_copy = |item: &Item| matches!(item.does, Does::Copy(..));
        let at = groups.iter().position(|items| items.iter().any(is_copy));
        groups.insert(at.unwrap_or(groups.len()), graph);
    }
    groups
}

/// Fills the menu. `keys` is for when the shortcuts of the list are about the same thing.
pub fn build(
    menu: PopupMenu,
    groups: &[Vec<Item>],
    keys: bool,
    ask: impl Fn(Request, &mut App) + Clone + 'static,
) -> PopupMenu {
    groups.iter().enumerate().fold(menu, |menu, (at, items)| {
        let menu = if at > 0 { menu.separator() } else { menu };
        items.iter().fold(menu, |menu, item| {
            let mut row = PopupMenuItem::new(item.label.clone()).icon(item.icon);
            if item.is_danger {
                row = row.danger();
            }
            if let Some(shortcut) = item.shortcut.filter(|_| keys) {
                row = row.action(shortcut.action());
            }
            let (item, ask) = (item.clone(), ask.clone());
            menu.item(row.on_click(move |_, _, cx| {
                let request = item.act(cx);
                ask(request, cx);
            }))
        })
    })
}

/// What these keys ask for, if they do something here.
pub fn request_for(
    shortcut: Shortcut,
    target: &Target,
    is_read_only: bool,
    seen: &Seen,
    cx: &mut App,
) -> Option<Request> {
    let groups = items(target, is_read_only, seen);
    let item = groups.iter().flatten().find(|item| item.shortcut == Some(shortcut))?;
    Some(item.act(cx))
}

/// Listens to the shortcuts. `act` tells whether they did something: if not, they go on to who is
/// around.
pub fn with_shortcuts<V: 'static, E: InteractiveElement>(
    element: E,
    cx: &mut Context<V>,
    act: fn(&mut V, Shortcut, &mut Context<V>) -> bool,
) -> E {
    macro_rules! listen {
        ($element:expr, $($name:ident),*) => {
            $element$(.on_action(cx.listener(move |this, _: &actions::$name, _, cx| {
                if !act(this, Shortcut::$name, cx) {
                    cx.propagate();
                }
            })))*
        };
    }
    listen!(
        element,
        Switch,
        CreateBranch,
        Rename,
        Delete,
        Copy,
        Isolate,
        Together,
        Hide,
        Pin,
        Good,
        Bad
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(target: &Target, is_read_only: bool) -> Vec<String> {
        lines(&items(target, is_read_only, &Seen::default()))
    }

    fn lines(groups: &[Vec<Item>]) -> Vec<String> {
        let line = |items: &Vec<Item>| {
            let labels: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
            labels.join(", ")
        };
        groups.iter().map(line).collect()
    }

    #[test]
    fn the_current_branch_has_nowhere_to_go_and_stays() {
        let branch =
            |is_current| Target::Branch { name: "x".into(), is_current, can_pull: !is_current };
        let common = "Criar branch daqui, Renomear, Copiar nome";
        let graph = "Ver só esta no grafo, Ocultar do grafo, Fixar no topo";
        let other = [
            "Mudar para esta branch, Abrir em outra pasta",
            "Puxar, Enviar",
            graph,
            common,
            "Excluir branch",
        ];
        assert_eq!(labels(&branch(false), false), other);
        assert_eq!(
            labels(&branch(true), false),
            ["Enviar", "Ver só esta no grafo, Fixar no topo", common]
        );
    }

    #[test]
    fn the_graph_offers_what_can_change() {
        let filter = |names: &[&str]| {
            let mut seen = Seen::default();
            for name in names {
                seen.filter.change(GraphChange::Join(format!("refs/heads/{name}")));
            }
            seen
        };
        let of = |name: &str, seen: &Seen| {
            let target = Target::Branch { name: name.into(), is_current: false, can_pull: false };
            lines(&[graph_items(&target, seen)]).concat()
        };
        let end = "Ocultar do grafo, Fixar no topo";
        let one = filter(&["x"]);
        assert_eq!(of("x", &one), format!("Mostrar tudo no grafo, {end}"));
        assert_eq!(of("y", &one), format!("Ver só esta no grafo, Ver esta junto, {end}"));
        let two = filter(&["x", "y"]);
        assert_eq!(of("x", &two), format!("Ver só esta no grafo, Tirar esta do grafo, {end}"));
        let mut hidden = Seen::default();
        hidden.filter.change(GraphChange::Hide("refs/remotes/origin/".into()));
        hidden.filter.change(GraphChange::Pin("refs/heads/x".into()));
        assert!(of("x", &hidden).ends_with("Ocultar do grafo, Soltar do topo"));
        let group = Target::Group("refs/remotes/origin/".into());
        assert_eq!(lines(&[graph_items(&group, &hidden)]), ["Mostrar no grafo"]);
    }

    #[test]
    fn an_old_git_only_copies() {
        let targets = [
            (Target::Branch { name: "x".into(), is_current: false, can_pull: true }, "Copiar nome"),
            (Target::Remote { remote: "origin".into(), name: "x".into() }, "Copiar nome"),
            (Target::Tag { name: "v1".into(), hash: "a1".into() }, "Copiar nome"),
            (Target::Commit("a1".into()), "Copiar hash"),
        ];
        for (target, expected) in targets {
            // And looks: the graph is not in the repository.
            assert_eq!(labels(&target, true).last().unwrap(), expected);
        }
        assert!(labels(&Target::Changes, true).is_empty());
        assert!(labels(&Target::Stash("a1".into()), true).is_empty());
    }
}
