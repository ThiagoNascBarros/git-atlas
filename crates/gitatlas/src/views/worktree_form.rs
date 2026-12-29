//! Another folder for the same repository, and the question before one is deleted.

use std::path::{Path, PathBuf};

use gitatlas_core::vcs::{
    engine::NewWorktree,
    git::{Change, Leaving, LocalBranch, Worktree},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, IndexPath, StyledExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        select::{SearchableVec, Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    text::{count, long_path, short_path},
    theme::{colors, ui},
    views::{
        forms::{Way, footer, labeled, problem, ways},
        repository::files::{kind_color, kind_name},
    },
};

/// More than this would push the buttons out of the window.
const SHOWN: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeFormEvent {
    Create { new: NewWorktree, open: bool },
    Close,
}

type Names = SearchableVec<SharedString>;

/// What the form starts with.
pub struct Origin {
    /// The branches that no folder has.
    pub free: Vec<String>,
    /// The one that the user asked for, among them.
    pub chosen: Option<String>,
    /// What is checked out, as in `main`.
    pub here: String,
    /// The first folder of the repository: the others go next to it.
    pub main: PathBuf,
    pub home: PathBuf,
}

impl Origin {
    pub fn new(
        branches: &[LocalBranch],
        worktrees: &[Worktree],
        chosen: Option<String>,
        root: &Path,
        home: PathBuf,
    ) -> Self {
        let is_open = |name: &str| worktrees.iter().any(|it| it.branch.as_deref() == Some(name));
        let is_free = |it: &&LocalBranch| !it.is_current && !is_open(&it.name);
        let current = branches.iter().find(|it| it.is_current).map(|it| it.name.clone());
        let main = worktrees.iter().find(|it| it.is_main).map(|it| it.path.clone());
        Self {
            free: branches.iter().filter(is_free).map(|it| it.name.clone()).collect(),
            chosen,
            here: current.unwrap_or_else(|| "o commit atual".into()),
            main: main.unwrap_or_else(|| root.to_owned()),
            home,
        }
    }

    /// Next to the first folder, with the end of the name of the branch.
    fn folder_for(&self, branch: &str) -> PathBuf {
        let main = self.main.file_name().unwrap_or(self.main.as_os_str()).to_string_lossy();
        let end = branch.trim_matches('/').rsplit('/').next().unwrap_or_default();
        let name = if end.is_empty() { main.into_owned() } else { format!("{main}-{end}") };
        self.main.with_file_name(name)
    }
}

pub struct WorktreeForm {
    origin: Origin,
    is_new: bool,
    existing: Entity<SelectState<Names>>,
    name: Entity<InputState>,
    folder: Entity<InputState>,
    /// The user wrote or picked it, so it does not follow the branch any more.
    is_my_folder: bool,
    open: bool,
    is_busy: bool,
    problem: Option<SharedString>,
    window: AnyWindowHandle,
}

impl EventEmitter<WorktreeFormEvent> for WorktreeForm {}

impl WorktreeForm {
    pub fn new(origin: Origin, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let at = origin.chosen.as_ref().and_then(|it| origin.free.iter().position(|a| a == it));
        let at = (!origin.free.is_empty()).then(|| IndexPath::default().row(at.unwrap_or(0)));
        let names: Vec<_> = origin.free.iter().cloned().map(SharedString::from).collect();
        let existing = cx
            .new(|cx| SelectState::new(SearchableVec::new(names), at, window, cx).searchable(true));
        cx.subscribe_in(&existing, window, |this, _, _: &SelectEvent<Names>, window, cx| {
            this.follow_branch(window, cx);
        })
        .detach();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("feature/minha-branch"));
        cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => this.follow_branch(window, cx),
            _ => {}
        })
        .detach();
        let folder = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&folder, |this, folder, event, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                // It also comes when the form is who writes.
                let text = folder.read(cx).value();
                this.is_my_folder |= text != this.suggested(cx);
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let mut this = Self {
            is_new: origin.free.is_empty(),
            origin,
            existing,
            name,
            folder,
            is_my_folder: false,
            open: true,
            is_busy: false,
            problem: None,
            window: window.window_handle(),
        };
        this.follow_branch(window, cx);
        this
    }

    /// Where the keyboard goes when it opens.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.is_new { self.name.focus_handle(cx) } else { self.folder.focus_handle(cx) }
    }

    /// It was not made: what is written stays, to try again.
    pub fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        cx.notify();
    }

    fn branch(&self, cx: &App) -> String {
        match self.is_new {
            true => self.name.read(cx).value().trim().to_owned(),
            false => {
                let chosen = self.existing.read(cx).selected_value();
                chosen.map(|it| it.to_string()).unwrap_or_default()
            }
        }
    }

    fn suggested(&self, cx: &App) -> String {
        short_path(&self.origin.folder_for(&self.branch(cx)), &self.origin.home)
    }

    fn follow_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        if !self.is_my_folder {
            let folder = self.suggested(cx);
            self.folder.update(cx, |it, cx| it.set_value(folder, window, cx));
        }
        cx.notify();
    }

    fn change_way(&mut self, is_new: bool, cx: &mut Context<Self>) {
        self.is_new = is_new;
        let (this, window) = (cx.weak_entity(), self.window);
        // Not now: the window is busy with the click that led here.
        cx.defer(move |cx| {
            let follow = |_, window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    this.follow_branch(window, cx);
                    this.focus_handle(cx).focus(window, cx);
                })
                .ok();
            };
            window.update(cx, follow).ok();
        });
    }

    fn choose_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Criar aqui".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(place) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| {
                // The user picks where it goes, and it gets a folder of its own there.
                let name = this.origin.folder_for(&this.branch(cx));
                let folder = place.join(name.file_name().unwrap_or_default());
                let folder = short_path(&folder, &this.origin.home);
                this.is_my_folder = true;
                this.folder.update(cx, |it, cx| it.set_value(folder, window, cx));
            })
            .ok();
        })
        .detach();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let (branch, folder) = (self.branch(cx), self.folder.read(cx).value());
        if branch.is_empty() || folder.trim().is_empty() || self.is_busy {
            return;
        }
        let place = self.origin.main.parent().unwrap_or(&self.origin.main);
        let folder = place.join(long_path(folder.trim(), &self.origin.home));
        self.is_busy = true;
        let new = NewWorktree { folder, branch, is_new: self.is_new };
        cx.emit(WorktreeFormEvent::Create { new, open: self.open });
        cx.notify();
    }
}

impl Render for WorktreeForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = colors(cx).editor;
        let is_empty = self.branch(cx).is_empty() || self.folder.read(cx).value().trim().is_empty();
        let existing = Way::new(
            false,
            "Uma branch que já existe",
            match self.origin.free.is_empty() {
                true => "Todas já estão abertas em alguma pasta.",
                false => "Só as que não estão abertas em outra pasta.",
            },
        );
        let existing = Way { is_disabled: self.origin.free.is_empty(), ..existing };
        let from = format!("Parte de {}.", self.origin.here);
        let choices = vec![existing, Way::new(true, "Uma branch nova", from)];
        let branch = match self.is_new {
            true => Input::new(&self.name)
                .id("worktree-branch")
                .aria_label("Branch")
                .bg(editor)
                .into_any_element(),
            false => Select::new(&self.existing)
                .id("worktree-existing")
                .accessibility_label("Branch")
                .search_placeholder("Procurar")
                .into_any_element(),
        };
        let folder = h_flex()
            .gap(ui(8.))
            .child(
                Input::new(&self.folder)
                    .id("worktree-folder")
                    .aria_label("Pasta")
                    .bg(editor)
                    .flex_1(),
            )
            .child(
                Button::new("worktree-place")
                    .icon(AppIcon::FolderOpen)
                    .label("Escolher")
                    .accessibility_label("Escolher onde criar")
                    .on_click(cx.listener(|this, _, window, cx| this.choose_place(window, cx))),
            );
        let submit = if self.is_busy { "Criando..." } else { "Criar worktree" };
        v_flex()
            .gap(ui(12.))
            .child(ways("O que abrir nela", choices, self.is_new, cx, |this, is_new, cx| {
                this.change_way(is_new, cx);
            }))
            .child(labeled("Branch", branch))
            .child(labeled("Pasta", folder))
            .child(
                Checkbox::new("worktree-open")
                    .label("Abrir em nova aba")
                    .checked(self.open)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.open = *checked;
                        cx.notify();
                    })),
            )
            .children(problem(self.problem.as_ref(), cx))
            .child(footer(
                cx.listener(|_, _, _, cx| cx.emit(WorktreeFormEvent::Close)),
                Button::new("worktree-submit")
                    .primary()
                    .label(submit)
                    .accessibility_label(submit)
                    .disabled(is_empty || self.is_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaveFormEvent {
    /// The user saw this and agreed to lose it.
    Remove(Leaving),
    Open,
    Close,
}

/// The question before a folder is deleted.
pub struct LeaveForm {
    about: SharedString,
    is_missing: bool,
    leaving: Leaving,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<LeaveFormEvent> for LeaveForm {}

impl LeaveForm {
    pub fn new(worktree: &Worktree, leaving: Leaving, home: &Path) -> Self {
        let path = short_path(&worktree.path, home);
        let folder = match worktree.is_missing {
            true => format!("A pasta {path} não está mais lá, e o repositório vai esquecer dela."),
            false => {
                format!("A pasta {path} vai ser apagada, junto com o que o Git ignora nela.")
            }
        };
        let about = match &worktree.branch {
            Some(branch) => format!("{folder} A branch {branch} continua no repositório."),
            None => folder,
        };
        let is_missing = worktree.is_missing;
        Self { about: about.into(), is_missing, leaving, is_busy: false, problem: None }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.is_busy, true) {
            cx.emit(LeaveFormEvent::Remove(self.leaving.clone()));
            cx.notify();
        }
    }

    /// It is still there, and this is what would be lost now.
    pub fn failed(&mut self, problem: String, now: Option<Leaving>, cx: &mut Context<Self>) {
        self.is_busy = false;
        self.problem = Some(problem.into());
        if let Some(now) = now {
            self.leaving = now;
        }
        cx.notify();
    }
}

/// Something that goes away for good, with why it matters.
fn warning(text: String, cx: &App) -> impl IntoElement + use<> {
    let color = colors(cx).warning;
    h_flex()
        .id("losses")
        .role(Role::Alert)
        .aria_label(text.clone())
        .gap(ui(8.))
        .child(Icon::new(AppIcon::Warning).size(ui(16.)).text_color(color))
        .child(div().font_semibold().child(text))
        .test_support()
}

/// The files, each with what happened to it and its folder, and how many did not fit.
fn changes(files: &[Change], cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let rows = files.iter().take(SHOWN).map(|file| {
        let name = file.path.file_name().unwrap_or(file.path.as_os_str());
        let name = name.to_string_lossy().into_owned();
        let folder = file.path.parent().map(|it| it.display().to_string()).unwrap_or_default();
        h_flex()
            .id(SharedString::from(file.path.display().to_string()))
            .role(Role::ListItem)
            .aria_label(format!("{} {name}", kind_name(file.kind)))
            .px(ui(12.))
            .h(ui(26.))
            .gap(ui(8.))
            .child(
                div()
                    .flex_none()
                    .w(ui(12.))
                    .text_size(ui(11.))
                    .font_semibold()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(kind_color(file.kind, cx))
                    .child(file.kind.letter()),
            )
            .child(div().flex_none().max_w_full().truncate().child(name))
            .child(div().min_w_0().truncate().text_color(colors.secondary).child(folder))
            .test_support()
    });
    let hidden = files.len().saturating_sub(SHOWN);
    v_flex()
        .py(ui(4.))
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor)
        .children(rows)
        .when(hidden > 0, |list| {
            let more = format!("e mais {}", count(hidden, "arquivo", "arquivos"));
            list.child(div().px(ui(12.)).h(ui(26.)).text_color(colors.secondary).child(more))
        })
}

impl Render for LeaveForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Leaving { files, lonely } = &self.leaving;
        let files_lost = match files.len() {
            0 => None,
            1 => Some("1 arquivo alterado vai se perder".to_owned()),
            number => Some(format!("{number} arquivos alterados vão se perder")),
        };
        let commits_lost = match lonely {
            0 => None,
            1 => Some("1 commit que nenhuma branch tem vai se perder".to_owned()),
            number => Some(format!("{number} commits que nenhuma branch tem vão se perder")),
        };
        let loses = files_lost.is_some() || commits_lost.is_some();
        let submit = match (self.is_busy, files_lost.is_some(), loses) {
            (true, ..) => "Removendo...",
            (_, true, _) => "Remover e perder as alterações",
            (_, _, true) => "Remover e perder os commits",
            _ => "Remover worktree",
        };
        let open = Button::new("leave-open")
            .label("Abrir worktree")
            .accessibility_label("Abrir worktree")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(LeaveFormEvent::Open)));
        let buttons = footer(
            cx.listener(|_, _, _, cx| cx.emit(LeaveFormEvent::Close)),
            Button::new("leave-submit")
                .danger()
                .label(submit)
                .accessibility_label(submit)
                .disabled(self.is_busy)
                .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
        );
        v_flex()
            .gap(ui(12.))
            .child(div().child(self.about.clone()))
            .children(files_lost.map(|text| {
                v_flex().gap(ui(8.)).child(warning(text, cx)).child(changes(files, cx))
            }))
            .children(commits_lost.map(|text| warning(text, cx)))
            .when(loses, |form| {
                let text = "Isto não dá para desfazer.";
                form.child(
                    div()
                        .id("no-way-back")
                        .role(Role::Label)
                        .aria_label(text)
                        .child(text)
                        .test_support(),
                )
            })
            .children(problem(self.problem.as_ref(), cx))
            .child(
                h_flex()
                    .when(loses && !self.is_missing, |row| row.child(open))
                    .child(div().flex_1().child(buttons)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(main: &str) -> Origin {
        let branch = |name: &str, is_current| LocalBranch {
            name: name.into(),
            is_current,
            ..LocalBranch::default()
        };
        let branches = [branch("main", true), branch("a", false), branch("fix/b", false)];
        let worktree = |path: &str, branch: &str, is_main| Worktree {
            path: path.into(),
            branch: Some(branch.into()),
            is_main,
            ..Worktree::default()
        };
        let worktrees = [worktree(main, "main", true), worktree("/x/loja-a", "a", false)];
        Origin::new(&branches, &worktrees, None, Path::new("/x/loja-a"), "/casa".into())
    }

    #[test]
    fn only_offers_branches_that_no_folder_has() {
        let origin = origin("/x/loja");
        assert_eq!((origin.free, origin.here.as_str()), (vec!["fix/b".to_owned()], "main"));
    }

    #[test]
    fn a_new_folder_goes_next_to_the_first_one() {
        let origin = origin("/x/loja");
        assert_eq!(origin.folder_for("fix/abas"), Path::new("/x/loja-abas"));
        assert_eq!(origin.folder_for("abas"), Path::new("/x/loja-abas"));
        assert_eq!(origin.folder_for("fix/"), Path::new("/x/loja-fix"));
        assert_eq!(origin.folder_for(""), Path::new("/x/loja"));
    }
}
