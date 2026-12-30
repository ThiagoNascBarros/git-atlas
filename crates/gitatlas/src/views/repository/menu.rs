//! What a right click offers on a branch, a tag, a commit or the local changes. The shortcuts of the
//! lists come from here too, so that both always do the same.

use gitatlas_core::vcs::{
    engine::{Joining, MergeWay, Place, Reset},
    git::{Flow, LocalBranch, MergePreview, References},
};
use gpui_kit::{
    Action, App, ClipboardItem, Context, InteractiveElement, Pixels, Point, Window,
    component::{
        Icon,
        menu::{PopupMenu, PopupMenuItem},
    },
};

use super::StashAction;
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
    /// From the newest to the oldest.
    Commits(Vec<String>),
    Stash(String),
    /// A server, by its name.
    Server(String),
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
}

/// What there is around, that changes what can be done.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Around {
    /// An old Git only reads.
    pub is_read_only: bool,
    /// The branch that is checked out.
    pub current: Option<String>,
    /// Its last commit.
    pub head: Option<String>,
    /// All the ones that are here.
    pub branches: Vec<String>,
    /// The servers. The one that people mean comes first.
    pub remotes: Vec<String>,
    pub flow: Flow,
}

impl Around {
    pub fn set_references(&mut self, references: &References) {
        let current = references.local.iter().find(|branch| branch.is_current);
        self.current = current.map(|branch| branch.name.clone());
        self.head = current.map(|branch| branch.hash.clone());
        self.branches = references.local.iter().map(|branch| branch.name.clone()).collect();
        self.flow.clone_from(&references.flow);
        let main = references.main_remote();
        self.remotes = references.remotes.clone();
        self.remotes.sort_by_key(|remote| Some(remote.as_str()) != main);
    }
}

/// Something to do that needs the repository or a question to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Switch(Place),
    /// These are for branches of here, that may not be the one that is checked out.
    Pull(String),
    Push(String),
    FetchFrom(String),
    CopyAddress(String),
    /// The servers, to change them.
    Remotes,
    /// From here or, without it, from what is checked out.
    CreateBranch(Option<Origin>),
    /// Ask whether to take what is checked out to the top of this.
    Rebase(Origin),
    /// Arrange the commits before taking them there.
    Arrange(Origin),
    /// Arrange this commit and the ones after it, where they are.
    ArrangeFrom(String),
    /// On this commit or, without it, on the one that is checked out.
    CreateTag(Option<String>),
    SendTag {
        remote: String,
        name: String,
    },
    DeleteTag(String),
    Rename(String),
    /// Write the message of this commit again.
    Reword(String),
    /// Make a single commit of these. The newest comes first.
    JoinCommits(Vec<String>),
    /// Choose what goes to each of the two commits that this one becomes.
    Split(String),
    Delete(String),
    DeleteRemote {
        remote: String,
        name: String,
    },
    Merge {
        from: Place,
        into: String,
    },
    /// The same, without asking how.
    Join(Joining),
    /// One was let go over another: ask what to do with the two.
    Drop {
        from: Place,
        into: String,
        at: Point<Pixels>,
    },
    /// Make these commits again on what is checked out. The newest comes first.
    Apply(Vec<String>),
    /// Undo them with other commits.
    Revert(Vec<String>),
    /// Take the branch back to a commit.
    Reset(String, Reset),
    /// Tell what is different between the two or, without the second, between the first and the files
    /// as they are now.
    Compare {
        old: Origin,
        new: Option<Origin>,
    },
    /// The same, with a commit that is still to be chosen.
    CompareWith(Origin),
    /// Join what Git Flow started with the branches that it is for.
    Finish(String),
    /// Ask the names that Git Flow uses.
    FlowNames,
    /// Show this menu.
    Open(Menu),
    Stash(StashAction, String),
    StageAll,
    DiscardAll,
    /// Ask what to put away.
    PutAway,
    Copied(&'static str),
}

/// A menu that does not come from a right click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub title: Option<String>,
    pub groups: Vec<Vec<Item>>,
    pub at: Point<Pixels>,
    /// The shortcuts of the list are about the same thing.
    pub keys: bool,
}

/// Where a new branch comes from, or where a rebase goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// As Git knows it.
    pub revision: String,
    /// As the user does.
    pub name: String,
}

impl Origin {
    pub fn of_commit(hash: &str) -> Self {
        let short = hash.get(..7).unwrap_or(hash);
        Self { revision: hash.to_owned(), name: short.to_owned() }
    }

    fn of_place(place: &Place) -> Self {
        match place {
            Place::Commit(hash) => Self::of_commit(hash),
            _ => Self { revision: place.reference(), name: place.full_name() },
        }
    }

    fn of_branch(name: &str) -> Self {
        Self::of_place(&Place::Branch(name.to_owned()))
    }
}

/// The keys that do the same as an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Switch,
    CreateBranch,
    CreateTag,
    Rename,
    Delete,
    Copy,
    Arrange,
    /// Several commits in one.
    Join,
}

impl Shortcut {
    fn action(self) -> Box<dyn Action> {
        match self {
            Self::Switch => Box::new(actions::Switch),
            Self::CreateBranch => Box::new(actions::CreateBranch),
            Self::CreateTag => Box::new(actions::CreateTag),
            Self::Rename => Box::new(actions::Rename),
            Self::Delete => Box::new(actions::Delete),
            Self::Copy => Box::new(actions::Copy),
            Self::Arrange => Box::new(actions::Arrange),
            Self::Join => Box::new(actions::Join),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Does {
    Ask(Request),
    /// Copies this and says so.
    Copy(String, &'static str),
    /// Shows others beside it, under a title.
    Open(Option<&'static str>, Vec<Item>),
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    icon: AppIcon,
    label: String,
    shortcut: Option<Shortcut>,
    is_danger: bool,
    is_disabled: bool,
    does: Does,
}

fn item(icon: AppIcon, label: impl Into<String>, request: Request) -> Item {
    item_that(icon, label, Does::Ask(request))
}

fn item_that(icon: AppIcon, label: impl Into<String>, does: Does) -> Item {
    let label = label.into();
    Item { icon, label, shortcut: None, is_danger: false, is_disabled: false, does }
}

fn copy(label: &str, text: &str, told: &'static str) -> Item {
    item_that(AppIcon::Copy, label, Does::Copy(text.to_owned(), told)).on(Shortcut::Copy)
}

impl Item {
    fn on(self, shortcut: Shortcut) -> Self {
        Self { shortcut: Some(shortcut), ..self }
    }

    fn danger(self) -> Self {
        Self { is_danger: true, ..self }
    }

    /// What there is to ask for, once what this module does by itself is done.
    fn act(&self, cx: &mut App) -> Option<Request> {
        Some(match &self.does {
            Does::Ask(request) => request.clone(),
            Does::Copy(text, told) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Request::Copied(told)
            }
            Does::Open(..) | Does::Nothing => return None,
        })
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
    // The same as dragging it over another.
    let merge_in_other = |from: Place| {
        let is_other = |name: &&String| {
            Some(*name) != around.current.as_ref() && from != Place::Branch((*name).clone())
        };
        let others = around.branches.iter().filter(is_other).map(|into| {
            let request = Request::Merge { from: from.clone(), into: into.clone() };
            item(AppIcon::Branch, into.as_str(), request)
        });
        let others: Vec<_> = others.collect();
        let label = "Mesclar em outra branch";
        (!others.is_empty()).then(|| item_that(AppIcon::Merge, label, Does::Open(None, others)))
    };
    let merges = |from: Place| merge(from.clone()).into_iter().chain(merge_in_other(from));
    // What is here comes first, to show what the other one has more.
    let compare = |new: Origin| {
        let current = around.current.as_ref()?;
        let request = Request::Compare { old: Origin::of_branch(current), new: Some(new) };
        Some(item(AppIcon::Compare, format!("Comparar com {current}"), request))
    };
    let send = |name: &String| {
        let to = |label: &str, remote: &String| {
            let request = Request::SendTag { remote: remote.clone(), name: name.clone() };
            item(AppIcon::ArrowUp, label, request)
        };
        match around.remotes.as_slice() {
            [] => None,
            [remote] => Some(to("Enviar tag", remote)),
            remotes => {
                let items = remotes.iter().map(|remote| to(remote, remote)).collect();
                Some(item_that(AppIcon::ArrowUp, "Enviar tag", Does::Open(None, items)))
            }
        }
    };
    let copy_name = |name: &str| copy("Copiar nome", name, "Nome copiado");
    let mut groups = match target {
        Target::Branch { name, is_current, can_pull } => {
            let go = switch("Mudar para esta branch", Place::Branch(name.clone()));
            let delete = item(AppIcon::Delete, "Excluir branch", Request::Delete(name.clone()));
            let rename = item(AppIcon::Rename, "Renomear", Request::Rename(name.clone()));
            let full = format!("refs/heads/{name}");
            let rebases = rebase(full.clone(), name.clone());
            let rebases = rebases.into_iter().chain(arrange_onto(full, name.clone())).collect();
            let pull = item(AppIcon::ArrowDown, "Puxar", Request::Pull(name.clone()));
            let push = item(AppIcon::ArrowUp, "Enviar", Request::Push(name.clone()));
            let server = can_pull.then_some(pull).into_iter().chain([push]).collect();
            let finish = around.flow.of(name).map(|(kind, _)| {
                let label = format!("Concluir {}", kind.name());
                item(AppIcon::Flow, label, Request::Finish(name.clone()))
            });
            let others = |items: Vec<Item>| if *is_current { Vec::new() } else { items };
            vec![
                others(vec![go.on(Shortcut::Switch)]).into_iter().chain(finish).collect(),
                server,
                merges(Place::Branch(name.clone()))
                    .chain(compare(Origin::of_branch(name)))
                    // Not with itself.
                    .filter(|item| !*is_current || matches!(item.does, Does::Open(..)))
                    .chain(others(rebases))
                    .collect(),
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
            let origin = Origin::of_place(&place);
            first.extend(merges(place).chain(compare(origin)));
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
            [
                switch("Mudar para este commit", Place::Commit(hash.clone())).on(Shortcut::Switch),
                create("Criar branch daqui", format!("refs/tags/{name}"), name.clone()),
            ]
            .into_iter()
            .chain(compare(Origin { revision: format!("refs/tags/{name}"), name: name.clone() }))
            .collect(),
            rebase(format!("refs/tags/{name}"), name.clone()).into_iter().collect(),
            vec![send(name)].into_iter().flatten().chain([copy_name(name)]).collect(),
            vec![
                item(AppIcon::Delete, "Excluir tag", Request::DeleteTag(name.clone()))
                    .on(Shortcut::Delete)
                    .danger(),
            ],
        ],
        Target::Commit(hash) => {
            let is_head = around.head.as_ref() == Some(hash);
            let named = format!("commit {}", Origin::of_commit(hash).name);
            let one = || vec![hash.clone()];
            // What is already the last one has nowhere to go.
            let apply = around.current.as_ref().filter(|_| !is_head).map(|branch| {
                let label = format!("Aplicar em {branch}");
                item(AppIcon::Paste, label, Request::Apply(one()))
            });
            let back = around.current.as_ref().filter(|_| !is_head).map(|_| {
                let how = |icon, label, how| item(icon, label, Request::Reset(hash.clone(), how));
                let ways = vec![
                    how(AppIcon::Subtract, "Voltam a ficar preparados", Reset::Soft),
                    how(AppIcon::Edit, "Voltam como alterações", Reset::Mixed),
                    how(AppIcon::Delete, "Saem da branch e dos arquivos", Reset::Hard).danger(),
                ];
                let does = Does::Open(Some("Os commits depois deste"), ways);
                item_that(AppIcon::History, "Voltar a branch até aqui", does)
            });
            let again = around.current.as_ref().map(|_| {
                let reword = Request::Reword(hash.clone());
                let reword = item(AppIcon::Edit, "Editar mensagem", reword).on(Shortcut::Rename);
                let split = Request::Split(hash.clone());
                vec![reword, item(AppIcon::SplitHorizontal, "Dividir commit", split)]
            });
            let again = again.unwrap_or_default();
            let revert = around
                .current
                .as_ref()
                .map(|_| item(AppIcon::Undo, "Reverter commit", Request::Revert(one())));
            vec![
                vec![
                    switch("Mudar para este commit", Place::Commit(hash.clone())),
                    create("Criar branch aqui", hash.clone(), named.clone()),
                    item(AppIcon::Tag, "Criar tag aqui", Request::CreateTag(Some(hash.clone())))
                        .on(Shortcut::CreateTag),
                ],
                apply.into_iter().chain(revert).chain(back).collect(),
                again,
                rebase(hash.clone(), named)
                    .into_iter()
                    .chain(arrange(
                        "Rebase interativo a partir daqui",
                        Request::ArrangeFrom(hash.clone()),
                    ))
                    .collect(),
                vec![
                    item(
                        AppIcon::Compare,
                        "Comparar com outro commit",
                        Request::CompareWith(Origin::of_commit(hash)),
                    ),
                    item(
                        AppIcon::Compare,
                        "Comparar com os meus arquivos",
                        Request::Compare { old: Origin::of_commit(hash), new: None },
                    ),
                    copy("Copiar hash", hash, "Hash copiado"),
                ],
            ]
        }
        Target::Commits(hashes) => {
            let number = hashes.len();
            let on_branch = around.current.as_ref().map(|branch| {
                let apply = format!("Aplicar {number} em {branch}");
                let revert = format!("Reverter {number} commits");
                let join = format!("Juntar {number} commits");
                let joins = Request::JoinCommits(hashes.clone());
                let join = item(AppIcon::SubtractMultiple, join, joins).on(Shortcut::Join);
                let others = vec![
                    item(AppIcon::Paste, apply, Request::Apply(hashes.clone())),
                    item(AppIcon::Undo, revert, Request::Revert(hashes.clone())),
                ];
                [vec![join], others]
            });
            let copy = copy("Copiar hashes", &hashes.join("\n"), "Hashes copiados");
            // From the oldest to the newest.
            let compare = match hashes.as_slice() {
                [new, old] => {
                    let [old, new] = [old, new].map(|hash| Origin::of_commit(hash));
                    let request = Request::Compare { old, new: Some(new) };
                    Some(item(AppIcon::Compare, "Comparar os 2 commits", request))
                }
                _ => None,
            };
            let copies = compare.into_iter().chain([copy]).collect();
            on_branch.into_iter().flatten().chain([copies]).collect()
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
        Target::Server(name) => {
            let fetch = Request::FetchFrom(name.clone());
            vec![
                vec![item(AppIcon::CloudArrowDown, format!("Buscar em {name}"), fetch)],
                vec![
                    item(AppIcon::Link, "Copiar endereço", Request::CopyAddress(name.clone())),
                    item(AppIcon::Settings, "Configurar remotos", Request::Remotes),
                ],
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
            items.retain(|item| {
                matches!(
                    item.does,
                    Does::Copy(..) | Does::Ask(Request::Compare { .. } | Request::CompareWith(_))
                )
            });
        });
    }
    groups.retain(|items| !items.is_empty());
    groups
}

/// What can be done with a branch that was let go over another. Only `current`, that is checked out,
/// can be made again.
pub fn dropped(
    from: &Place,
    into: &str,
    current: Option<&str>,
    preview: &MergePreview,
) -> Vec<Vec<Item>> {
    let name = from.full_name();
    let merge = Request::Merge { from: from.clone(), into: into.to_owned() };
    let way = MergeWay::OnlyForward;
    let forward = Request::Join(Joining { from: from.clone(), into: into.to_owned(), way });
    let forward = item(AppIcon::ArrowRight, format!("Avançar {into} até {name}"), forward);
    let (old, new) = (Origin::of_branch(into), Some(Origin::of_place(from)));
    let compare = Request::Compare { old, new };
    let rebase = Request::Rebase(Origin::of_branch(into));
    let rebase = item(AppIcon::ArrowSwap, format!("Rebasear {name} sobre {into}"), rebase);
    let is_current = matches!(from, Place::Branch(name) if Some(name.as_str()) == current);
    vec![
        vec![
            item(AppIcon::Merge, format!("Mesclar {name} em {into}"), merge),
            Item { is_disabled: !preview.can_forward(), ..forward },
            Item { is_disabled: !is_current, ..rebase },
            item(AppIcon::Compare, "Comparar as duas", compare),
        ],
        vec![item_that(AppIcon::Dismiss, "Não fazer nada", Does::Nothing)],
    ]
}

/// What can be joined with the branch that is checked out, from the toolbar.
pub fn to_merge(references: &References, into: &str) -> Vec<Vec<Item>> {
    let request = |from| Request::Merge { from, into: into.to_owned() };
    let local = references.local.iter().filter(|it| it.name != into);
    let local = local
        .map(|it| item(AppIcon::Branch, it.name.as_str(), request(Place::Branch(it.name.clone()))));
    let remote = references.remote.iter().map(|it| {
        let (remote, name) = (it.remote.clone(), it.name.clone());
        item(AppIcon::Globe, it.full_name(), request(Place::Remote { remote, name }))
    });
    let mut groups = vec![local.collect::<Vec<_>>(), remote.collect()];
    groups.retain(|items| !items.is_empty());
    groups
}

/// Fills the menu. `keys` is for when the shortcuts of the list are about the same thing.
pub fn build(
    menu: PopupMenu,
    groups: &[Vec<Item>],
    keys: bool,
    ask: impl Fn(Request, &mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    groups.iter().enumerate().fold(menu, |menu, (at, items)| {
        let menu = if at > 0 { menu.separator() } else { menu };
        items.iter().fold(menu, |menu, item| {
            if let Does::Open(title, others) = &item.does {
                let (icon, others, ask) = (Icon::new(item.icon), others.clone(), ask.clone());
                let title = *title;
                return menu.submenu_with_icon(Some(icon), &item.label, window, cx, {
                    move |menu, window, cx| {
                        let groups = std::slice::from_ref(&others);
                        let menu = title.into_iter().fold(menu, PopupMenu::label);
                        build(menu.scrollable(true), groups, false, ask.clone(), window, cx)
                    }
                });
            }
            let mut row =
                PopupMenuItem::new(item.label.clone()).icon(item.icon).disabled(item.is_disabled);
            if item.is_danger {
                row = row.danger();
            }
            if let Some(shortcut) = item.shortcut.filter(|_| keys) {
                row = row.action(shortcut.action());
            }
            let (item, ask) = (item.clone(), ask.clone());
            menu.item(row.on_click(move |_, _, cx| {
                if let Some(request) = item.act(cx) {
                    ask(request, cx);
                }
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
    item.act(cx)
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
    listen!(element, Switch, CreateBranch, CreateTag, Rename, Delete, Copy, Arrange, Join)
}

#[cfg(test)]
mod tests;
