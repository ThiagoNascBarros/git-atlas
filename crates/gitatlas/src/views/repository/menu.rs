//! What a right click offers on a branch, a tag, a commit or the local changes. The shortcuts of the
//! lists come from here too, so that both always do the same.

use gitatlas_core::vcs::{engine::Place, git::References};
use gpui_kit::{
    Action, App, ClipboardItem, Context, InteractiveElement,
    component::menu::{PopupMenu, PopupMenuItem},
};

use super::StashAction;
use crate::{actions, assets::AppIcon};

/// What the menu is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Branch {
        name: String,
        is_current: bool,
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
    /// What no commit has yet.
    Changes,
}

/// What there is around, that changes what can be done.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Around {
    /// An old Git only reads.
    pub is_read_only: bool,
    /// The branch that is checked out.
    pub current: Option<String>,
}

impl Around {
    pub fn set_references(&mut self, references: &References) {
        let current = references.local.iter().find(|branch| branch.is_current);
        self.current = current.map(|branch| branch.name.clone());
    }
}

/// Something to do that needs the repository or a question to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Switch(Place),
    /// From here or, without it, from what is checked out.
    CreateBranch(Option<Origin>),
    /// Ask whether to take what is checked out to the top of this.
    Rebase(Origin),
    /// Arrange the commits before taking them there.
    Arrange(Origin),
    /// Arrange this commit and the ones after it, where they are.
    ArrangeFrom(String),
    Rename(String),
    Delete(String),
    DeleteRemote {
        remote: String,
        name: String,
    },
    Merge {
        from: Place,
        into: String,
    },
    Stash(StashAction, String),
    StageAll,
    DiscardAll,
    /// Ask what to put away.
    PutAway,
    Copied(&'static str),
}

/// Where a new branch comes from, or where a rebase goes to.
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
    Arrange,
}

impl Shortcut {
    fn action(self) -> Box<dyn Action> {
        match self {
            Self::Switch => Box::new(actions::Switch),
            Self::CreateBranch => Box::new(actions::CreateBranch),
            Self::Rename => Box::new(actions::Rename),
            Self::Delete => Box::new(actions::Delete),
            Self::Copy => Box::new(actions::Copy),
            Self::Arrange => Box::new(actions::Arrange),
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

/// The items, in groups with a line between them.
pub fn items(target: &Target, around: &Around) -> Vec<Vec<Item>> {
    let switch = |label: &str, place| item(AppIcon::Checkmark, label, Request::Switch(place));
    let create = |label: &str, revision: String, name: String| {
        let request = Request::CreateBranch(Some(Origin { revision, name }));
        item(AppIcon::Branch, label, request).on(Shortcut::CreateBranch)
    };
    // Out of a branch, there is nowhere to join it.
    let merge = |from: Place| {
        let into = around.current.clone()?;
        let label = format!("Mesclar em {into}");
        Some(item(AppIcon::Merge, label, Request::Merge { from, into }))
    };
    let rebase = |revision: String, name: String| {
        let label = format!("Rebasear {} aqui", around.current.as_ref()?);
        Some(item(AppIcon::ArrowSwap, label, Request::Rebase(Origin { revision, name })))
    };
    let arrange = |label: &str, request: Request| {
        let is_in_branch = around.current.is_some();
        is_in_branch.then(|| item(AppIcon::List, label, request).on(Shortcut::Arrange))
    };
    let arrange_onto = |revision: String, name: String| {
        arrange("Rebase interativo até aqui", Request::Arrange(Origin { revision, name }))
    };
    let copy_name = |name: &str| copy("Copiar nome", name, "Nome copiado");
    let mut groups = match target {
        Target::Branch { name, is_current } => {
            let go = switch("Mudar para esta branch", Place::Branch(name.clone()));
            let delete = item(AppIcon::Delete, "Excluir branch", Request::Delete(name.clone()));
            let rename = item(AppIcon::Rename, "Renomear", Request::Rename(name.clone()));
            let mut join: Vec<_> = merge(Place::Branch(name.clone())).into_iter().collect();
            join.extend(rebase(format!("refs/heads/{name}"), name.clone()));
            join.extend(arrange_onto(format!("refs/heads/{name}"), name.clone()));
            let others = |items: Vec<Item>| if *is_current { Vec::new() } else { items };
            vec![
                others(vec![go.on(Shortcut::Switch)]),
                others(join),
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
            let mut first =
                vec![switch("Mudar para esta branch", place.clone()).on(Shortcut::Switch)];
            first.extend(merge(place));
            first.extend(rebase(format!("refs/remotes/{full}"), full.clone()));
            first.extend(arrange_onto(format!("refs/remotes/{full}"), full.clone()));
            let label = format!("Excluir do {remote}");
            let delete = item(AppIcon::Delete, label, Request::DeleteRemote { remote, name });
            vec![
                first,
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
            rebase(format!("refs/tags/{name}"), name.clone()).into_iter().collect(),
            vec![copy_name(name)],
        ],
        Target::Commit(hash) => {
            let short = hash.get(..7).unwrap_or(hash).to_owned();
            vec![
                vec![
                    switch("Mudar para este commit", Place::Commit(hash.clone())),
                    create("Criar branch aqui", hash.clone(), format!("commit {short}")),
                ],
                rebase(hash.clone(), format!("commit {short}"))
                    .into_iter()
                    .chain(arrange(
                        "Rebase interativo a partir daqui",
                        Request::ArrangeFrom(hash.clone()),
                    ))
                    .collect(),
                vec![copy("Copiar hash", hash, "Hash copiado")],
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
        Target::Changes => vec![
            vec![
                item(AppIcon::Add, "Preparar tudo", Request::StageAll),
                item(AppIcon::Archive, "Guardar alterações", Request::PutAway),
            ],
            vec![item(AppIcon::Delete, "Descartar tudo", Request::DiscardAll).danger()],
        ],
    };
    if around.is_read_only {
        groups.iter_mut().for_each(|items| {
            items.retain(|item| matches!(item.does, Does::Copy(..)));
        });
    }
    groups.retain(|items| !items.is_empty());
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
    around: &Around,
    cx: &mut App,
) -> Option<Request> {
    let groups = items(target, around);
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
    listen!(element, Switch, CreateBranch, Rename, Delete, Copy, Arrange)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(target: &Target, is_read_only: bool) -> Vec<String> {
        let groups = items(target, &Around { is_read_only, current: Some("main".into()) });
        let line = |items: &Vec<Item>| {
            let labels: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
            labels.join(", ")
        };
        groups.iter().map(line).collect()
    }

    #[test]
    fn the_current_branch_has_nowhere_to_go_and_stays() {
        let branch = |is_current| Target::Branch { name: "x".into(), is_current };
        let common = "Criar branch daqui, Renomear, Copiar nome";
        let join = "Mesclar em main, Rebasear main aqui, Rebase interativo até aqui";
        let other = ["Mudar para esta branch", join, common, "Excluir branch"];
        assert_eq!(labels(&branch(false), false), other);
        assert_eq!(labels(&branch(true), false), [common]);
        // Out of a branch, there is nowhere to join it.
        let nowhere = items(&branch(false), &Around::default());
        assert!(nowhere.iter().flatten().all(|item| !item.label.starts_with("Mesclar")));
    }

    #[test]
    fn an_old_git_only_copies() {
        let targets = [
            (Target::Branch { name: "x".into(), is_current: false }, "Copiar nome"),
            (Target::Remote { remote: "origin".into(), name: "x".into() }, "Copiar nome"),
            (Target::Tag { name: "v1".into(), hash: "a1".into() }, "Copiar nome"),
            (Target::Commit("a1".into()), "Copiar hash"),
        ];
        for (target, expected) in targets {
            assert_eq!(labels(&target, true), [expected]);
        }
        assert!(labels(&Target::Changes, true).is_empty());
        assert!(labels(&Target::Stash("a1".into()), true).is_empty());
    }
}
