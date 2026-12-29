//! The question before a folder with a repository is deleted.

use std::path::Path;

use gitatlas_core::vcs::git::{Change, Leaving, Worktree};
use gpui_kit::{
    App, Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    text::{count, short_path},
    theme::{colors, ui},
    views::{
        forms::{footer, problem},
        repository::files::{kind_color, kind_name},
    },
};

/// More than this would push the buttons out of the window.
const SHOWN: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaveFormEvent {
    /// The user saw this and agreed to lose it.
    Remove(Leaving),
    Open,
    Close,
}

pub struct LeaveForm {
    about: SharedString,
    /// What it is, as in `worktree`.
    name: &'static str,
    is_missing: bool,
    leaving: Leaving,
    is_busy: bool,
    problem: Option<SharedString>,
}

impl EventEmitter<LeaveFormEvent> for LeaveForm {}

impl LeaveForm {
    pub fn worktree(worktree: &Worktree, leaving: Leaving, home: &Path) -> Self {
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
        Self { is_missing: worktree.is_missing, ..Self::new(about, "worktree", leaving) }
    }

    pub fn submodule(path: &Path, leaving: Leaving) -> Self {
        let about = format!(
            "A pasta {} vai ser apagada. O submódulo pode voltar, mas sem o que só existe nela.",
            path.display()
        );
        Self::new(about, "submódulo", leaving)
    }

    fn new(about: String, name: &'static str, leaving: Leaving) -> Self {
        let about = about.into();
        Self { about, name, is_missing: false, leaving, is_busy: false, problem: None }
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
            (true, ..) => "Removendo...".to_owned(),
            (_, true, _) => "Remover e perder as alterações".to_owned(),
            (_, _, true) => "Remover e perder os commits".to_owned(),
            _ => format!("Remover {}", self.name),
        };
        let open = format!("Abrir {}", self.name);
        let open = Button::new("leave-open")
            .label(open.clone())
            .accessibility_label(open)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(LeaveFormEvent::Open)));
        let buttons = footer(
            cx.listener(|_, _, _, cx| cx.emit(LeaveFormEvent::Close)),
            Button::new("leave-submit")
                .danger()
                .label(submit.clone())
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
