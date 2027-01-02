//! What a right click offers on a branch, a tag, a commit or the local changes. The shortcuts of the
//! lists come from here too, so that both always do the same.

mod items;

use std::path::PathBuf;

use gitatlas_core::{
    config::GraphChange,
    vcs::{
        engine::{Joining, Place, Reset},
        git::{Flow, LocalBranch, Mark, References},
    },
};
use gpui_kit::{
    Action, App, ClipboardItem, Context, InteractiveElement, Pixels, Point, Window,
    component::{
        Icon,
        menu::{PopupMenu, PopupMenuItem},
    },
};

pub use self::items::{dropped, items, to_merge};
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
    /// From the newest to the oldest.
    Commits(Vec<String>),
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

    /// The whole name, that no other thing has.
    pub fn reference(&self) -> Option<String> {
        match self {
            Self::Branch { name, .. } => Some(format!("refs/heads/{name}")),
            Self::Remote { remote, name } => Some(format!("refs/remotes/{remote}/{name}")),
            Self::Tag { name, .. } => Some(format!("refs/tags/{name}")),
            Self::Group(name) => Some(name.clone()),
            Self::Server(name) => Some(format!("refs/remotes/{name}/")),
            Self::Commit(_)
            | Self::Commits(_)
            | Self::Stash(_)
            | Self::Worktree { .. }
            | Self::Submodule { .. }
            | Self::Submodules
            | Self::Changes => None,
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
    pub seen: Seen,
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
    Isolate,
    Together,
    Hide,
    Pin,
    Good,
    Bad,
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
            Self::Isolate => Box::new(actions::Isolate),
            Self::Together => Box::new(actions::Together),
            Self::Hide => Box::new(actions::Hide),
            Self::Pin => Box::new(actions::Pin),
            Self::Good => Box::new(actions::Good),
            Self::Bad => Box::new(actions::Bad),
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

    /// It changes nothing in the repository.
    fn only_reads(&self) -> bool {
        matches!(
            self.does,
            Does::Copy(..)
                | Does::Ask(
                    Request::OpenTab(_)
                        | Request::OpenFolder(_)
                        | Request::OpenSubmodule(_)
                        | Request::Compare { .. }
                        | Request::CompareWith(_)
                )
        )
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
    listen!(
        element,
        Switch,
        CreateBranch,
        CreateTag,
        Rename,
        Delete,
        Copy,
        Isolate,
        Together,
        Hide,
        Pin,
        Good,
        Bad,
        Arrange,
        Join
    )
}

#[cfg(test)]
mod tests;
