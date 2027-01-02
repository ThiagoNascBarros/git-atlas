//! What the screen tells about the servers: the buttons that talk to them and what is running.

use gitatlas_core::vcs::git::{Progress, PullMode, References};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        Disableable as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::{DropdownMenu as _, PopupMenuItem},
        tooltip::Tooltip,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use jiff::Timestamp;

use super::{RepositoryEvent, RepositoryView, menu::Request};
use crate::{
    assets::AppIcon,
    text::{count, fetched},
    theme::{colors, ui},
    views::motion::{IconButton, working},
};

/// Which button is busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkKind {
    Fetch,
    Pull,
    Push,
    Submodules,
    /// The content of Git LFS.
    Large,
}

/// What is running now, that talks to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub kind: WorkKind,
    /// As in `Enviando para origin`.
    pub what: SharedString,
    pub percent: Option<u8>,
    /// How much went, for what tells it.
    pub detail: String,
}

impl Work {
    pub fn new(kind: WorkKind, what: impl Into<SharedString>) -> Self {
        Self { kind, what: what.into(), percent: None, detail: String::new() }
    }

    /// Only the longest step has a number: the others would make it go back to zero.
    pub fn advance(&mut self, progress: &Progress) {
        let is_large =
            matches!(progress.stage, "Baixando arquivos grandes" | "Enviando arquivos grandes");
        if is_large || matches!(progress.stage, "Recebendo objetos" | "Enviando objetos") {
            self.percent = progress.percent;
            self.detail.clone_from(&progress.detail);
        }
    }

    fn text(&self) -> String {
        match self.percent {
            Some(percent) => format!("{}, {percent}%", self.what),
            None => self.what.to_string(),
        }
    }
}

/// What the screen knows about the servers of a repository.
#[derive(Default)]
pub(super) struct Server {
    work: Option<Work>,
    last_fetch: Option<Timestamp>,
    /// Why nothing comes without asking.
    auto_fetch_problem: Option<SharedString>,
    /// What the user chose here, and what Git's configuration says.
    chosen: Option<PullMode>,
    configured: Option<PullMode>,
}

/// The server that gets a branch, for who reads.
pub fn server_of(references: &References, branch: &str) -> Option<String> {
    let branch = references.local.iter().find(|it| it.name == branch)?;
    branch.sends_to.clone()
}

fn name(mode: PullMode) -> &'static str {
    match mode {
        PullMode::Merge => "Juntar com um merge",
        PullMode::Rebase => "Pôr os meus commits por cima",
        PullMode::OnlyForward => "Só avançar",
    }
}

impl RepositoryView {
    pub fn set_work(&mut self, work: Option<Work>, cx: &mut Context<Self>) {
        if self.server.work != work {
            self.server.work = work;
            cx.notify();
        }
    }

    pub fn advance(&mut self, progress: &Progress, cx: &mut Context<Self>) {
        if let Some(work) = &mut self.server.work {
            work.advance(progress);
            cx.notify();
        }
    }

    /// What is talking to a server.
    pub fn work(&self) -> Option<&Work> {
        self.server.work.as_ref()
    }

    pub fn set_auto_fetch_problem(&mut self, problem: Option<String>, cx: &mut Context<Self>) {
        self.server.auto_fetch_problem = problem.map(Into::into);
        cx.notify();
    }

    pub fn is_working(&self) -> bool {
        self.server.work.is_some()
    }

    /// What was read from Git.
    pub fn set_server(
        &mut self,
        last_fetch: Option<Timestamp>,
        configured: PullMode,
        cx: &mut Context<Self>,
    ) {
        (self.server.last_fetch, self.server.configured) = (last_fetch, Some(configured));
        cx.notify();
    }

    /// `None` is what Git's configuration says.
    pub fn set_pull(&mut self, chosen: Option<PullMode>, cx: &mut Context<Self>) {
        self.server.chosen = chosen;
        cx.notify();
    }

    pub fn pull(&self) -> Option<PullMode> {
        self.server.chosen
    }

    /// Fetch, pull and push.
    pub(super) fn render_server_tools(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let status = &self.status;
        let running = self.server.work.as_ref().map(|work| work.kind);
        let is_blocked = self.read_only.is_some() || running.is_some();
        let has_branch = status.branch.is_some() && status.has_commits;
        let tool = |id, icon, label: &'static str, number: usize, kind: WorkKind| {
            // The menus of the other branches have buttons with the same names.
            let branch = status.branch.as_ref().filter(|_| kind != WorkKind::Fetch);
            let mut about = label.to_owned();
            about.extend(branch.map(|branch| format!(" {branch}")));
            if number > 0 {
                about += &format!(", {}", count(number, "commit", "commits"));
            }
            let secondary = colors(cx).secondary;
            let number =
                (number > 0).then(|| div().text_color(secondary).child(number.to_string()));
            let button = IconButton::new(id, icon).busy(running == Some(kind)).style(|button| {
                let button = button.ghost().h(ui(28.)).px(ui(8.)).rounded(px(6.));
                let button = button.accessibility_label(about.clone());
                if narrow { button.tooltip(about) } else { button }
            });
            match (narrow, number) {
                (true, None) => button,
                (narrow, number) => {
                    let label = (!narrow).then_some(label);
                    button.content(6., h_flex().gap(ui(6.)).children(label).children(number))
                }
            }
        };
        let fetch = tool("fetch", AppIcon::CloudArrowDown, "Buscar", 0, WorkKind::Fetch)
            .disabled(is_blocked)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Fetch)));
        let pull = tool("pull", AppIcon::ArrowDown, "Puxar", status.behind, WorkKind::Pull)
            .disabled(is_blocked || status.branch.is_none() || status.upstream.is_none())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Pull)));
        let push = tool("push", AppIcon::ArrowUp, "Enviar", status.ahead, WorkKind::Push)
            .disabled(is_blocked || !has_branch)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Push)));
        let pull = h_flex().child(pull).child(self.render_how_to_pull(is_blocked, cx));
        h_flex().flex_none().gap(ui(4.)).child(fetch).child(pull).child(push)
    }

    fn render_how_to_pull(&self, is_blocked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let mode = self.server.chosen.or(self.server.configured);
        Button::new("how-to-pull")
            .ghost()
            .small()
            .h(ui(28.))
            .w(ui(20.))
            .p_0()
            .rounded(px(6.))
            .icon(Icon::new(AppIcon::ChevronDown).size(ui(12.)))
            .accessibility_label("Como puxar")
            .tooltip("Como puxar")
            .disabled(is_blocked)
            .dropdown_menu(move |menu, _, _| {
                let item = |label, event: RepositoryEvent| {
                    let this = this.clone();
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        this.update(cx, |_, cx| cx.emit(event.clone())).ok();
                    })
                };
                let modes = [PullMode::Merge, PullMode::Rebase, PullMode::OnlyForward];
                modes
                    .into_iter()
                    .fold(menu.label("Quando os dois lados andaram"), |menu, it| {
                        let event = RepositoryEvent::PullMode(it);
                        menu.item(item(name(it), event).checked(mode == Some(it)))
                    })
                    .separator()
                    .item(
                        item("Puxar todas as branches", RepositoryEvent::PullAll)
                            .icon(Icon::new(AppIcon::ArrowDown)),
                    )
                    .separator()
                    .item(
                        item("Configurar remotos", RepositoryEvent::Ask(Request::Remotes))
                            .icon(Icon::new(AppIcon::Settings)),
                    )
            })
    }

    /// What is running, with a way to stop it, or when something was last fetched.
    pub(super) fn render_server_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = |text: String| {
            div()
                .id("server")
                .role(Role::Status)
                .aria_label(text.clone())
                .child(text)
                .test_support()
        };
        let Some(work) = &self.server.work else {
            let last = self.server.last_fetch.map(|last| fetched(last, Timestamp::now()));
            let problem = self.server.auto_fetch_problem.clone().map(|problem| {
                let text = if last.is_some() { "" } else { "Sem busca automática" };
                h_flex()
                    .id("auto-fetch-problem")
                    .role(Role::Status)
                    .aria_label(problem.clone())
                    .gap(ui(6.))
                    .child(Icon::new(AppIcon::Warning).size(ui(14.)).text_color(colors(cx).warning))
                    .child(text)
                    .tooltip(move |window, cx| Tooltip::new(problem.clone()).build(window, cx))
                    .test_support()
            });
            if last.is_none() && problem.is_none() {
                return None;
            }
            let row = h_flex()
                .flex_none()
                .gap(ui(6.))
                .text_color(colors(cx).secondary)
                .children(problem)
                .children(last.map(line));
            return Some(row.into_any_element());
        };
        let cancel = Button::new("cancel-work")
            .ghost()
            .xsmall()
            .h(ui(20.))
            .px(ui(6.))
            .label("Cancelar")
            .accessibility_label("Cancelar a operação")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Cancel)));
        let row = h_flex()
            .flex_none()
            .gap(ui(8.))
            .child(div().text_color(colors(cx).accent).child(working("working", 14., cx)))
            .child(line(work.text()).when(work.percent.is_some(), |it| it.min_w(ui(150.))))
            .child(cancel);
        Some(row.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Progress, Work, WorkKind};

    #[test]
    fn the_number_does_not_go_back_to_zero_at_each_step() {
        let mut work = Work::new(WorkKind::Push, "Enviando para origin");
        let mut tell = |stage, percent| {
            work.advance(&Progress { stage, percent: Some(percent), detail: String::new() });
            work.text()
        };
        assert_eq!(tell("Contando objetos", 100), "Enviando para origin");
        assert_eq!(tell("Enviando objetos", 62), "Enviando para origin, 62%");
        assert_eq!(tell("Resolvendo diferenças", 1), "Enviando para origin, 62%");
    }
}
