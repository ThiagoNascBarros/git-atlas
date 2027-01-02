//! What can be done with the repository. A button only shows once it does something.

use gpui_kit::{
    Anchor, AnyElement, App, Context, IntoElement, ParentElement as _, Styled as _, Window,
    component::{Disableable as _, h_flex, menu::DropdownMenu as _, popover::Popover},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{
    HALF_GAP, RepositoryEvent, RepositoryView,
    menu::{Request, build, to_merge},
};
use crate::{
    assets::AppIcon,
    theme::{colors, ui, ui_px},
    views::widgets::{changing_tool, icon_button, tool},
};

/// How wide the window has to be for these buttons to have names. The best known drawings lose them
/// first, and in a narrow window nothing has one.
const HISTORY_NAMES: f32 = 1560.;
const BRANCH_NAMES: f32 = 1420.;

impl RepositoryView {
    pub(super) fn render_toolbar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let narrow = Self::is_narrow(window, cx);
        let is_under = |width| window.viewport_size().width < ui_px(width, cx);
        let (short_history, short) = (is_under(HISTORY_NAMES), is_under(BRANCH_NAMES));
        let about = |verb: &str, next: &Option<String>| match next {
            Some(label) => format!("{verb}: {label}"),
            None => format!("Nada para {}", verb.to_lowercase()),
        };
        let undo = about("Desfazer", &self.next_undo);
        let redo = about("Refazer", &self.next_redo);
        let border = colors(cx).border;
        let separator = || div().flex_none().mx(ui(4.)).w(px(1.)).h(ui(18.)).bg(border);
        h_flex()
            .flex_none()
            .h(ui(40.))
            .px(ui(18.))
            .gap(ui(4.))
            .bg(colors(cx).panel)
            .child(
                changing_tool("undo", AppIcon::Undo, "Desfazer", undo, "Ctrl+Z", !short_history)
                    .disabled(self.next_undo.is_none())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Undo))),
            )
            .child(
                changing_tool(
                    "redo",
                    AppIcon::Redo,
                    "Refazer",
                    redo,
                    "Ctrl+Shift+Z",
                    !short_history,
                )
                .disabled(self.next_redo.is_none())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Redo))),
            )
            .child(separator())
            .child(self.render_server_tools(narrow, cx))
            .child(separator())
            .child(self.render_branch(narrow, cx))
            .child(self.render_merge(short, cx))
            .child(self.render_flow(short, cx))
            .child(
                tool("tag", AppIcon::Tag, "Tag", !short)
                    .disabled(self.read_only.is_some() || !self.has_commits(cx))
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(RepositoryEvent::Ask(Request::CreateTag(None)));
                    })),
            )
            .child(
                tool("stash", AppIcon::Archive, "Guardar", !short)
                    .disabled(!self.can_put_away())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Stash))),
            )
            .child(
                icon_button("journal", AppIcon::History, "Diário de operações")
                    .moving()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Journal))),
            )
            .child(separator())
            .child(self.render_tools(short, cx))
            .child(div().flex_1())
            .child(
                h_flex()
                    // The same place and width as the panel under it, while there is room.
                    .min_w(ui(290.))
                    .w(ui(self.layout.changes.clamp(300., 420.)))
                    .pl(ui(HALF_GAP))
                    .child(self.search.clone()),
            )
            .child(
                icon_button("settings", AppIcon::Settings, "Configurações")
                    .moving()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::Settings))),
            )
    }

    fn has_commits(&self, cx: &App) -> bool {
        self.references.read(cx).references().head.is_some()
    }

    /// The button that shows what can be joined with the branch that is checked out.
    fn render_merge(&self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let references = self.references.read(cx).references();
        let into = references.current().map(|branch| branch.name.clone()).unwrap_or_default();
        let groups = to_merge(references, &into);
        let button = tool("merge", AppIcon::Merge, "Mesclar", !narrow)
            .style(|button| button.accessibility_label("Escolher o que mesclar"));
        if self.read_only.is_some() || into.is_empty() || groups.is_empty() {
            return button.disabled(true).into_any_element();
        }
        let this = cx.weak_entity();
        let menu = button.dropdown_menu(move |menu, window, cx| {
            let this = this.clone();
            let ask = move |request, cx: &mut App| {
                this.update(cx, |_, cx| cx.emit(RepositoryEvent::Ask(request))).ok();
            };
            let menu = menu.label(format!("Mesclar em {into}")).scrollable(true);
            build(menu, &groups, false, ask, window, cx)
        });
        menu.into_any_element()
    }

    /// The button and, while it is open, the form of a new branch.
    fn render_branch(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        Popover::new("new-branch")
            .anchor(Anchor::TopLeft)
            .open(self.branch_form.is_some())
            // A click in the list of origins, that opens over it, is not a click outside.
            .overlay_closable(false)
            .on_open_change(move |open, window, cx| {
                this.update(cx, |this, cx| match open {
                    true => {
                        this.ask_branch(None, window, cx);
                        // It opened before there was a form. The other ways in leave the
                        // focus to it, so that it knows where to give it back.
                        if let Some(form) = &this.branch_form {
                            form.read(cx).focus_handle(cx).focus(window, cx);
                        }
                    }
                    false => {
                        this.branch_form = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .trigger(
                tool("branch", AppIcon::Branch, "Branch", !narrow)
                    .disabled(self.read_only.is_some()),
            )
            .when_some(self.branch_form.clone(), |popover, form| {
                popover
                    .track_focus(&form.read(cx).focus_handle(cx))
                    .child(div().w(ui(320.)).p(ui(4.)).child(form))
            })
    }

    /// The button and, while it is open, what Git Flow can start and finish.
    fn render_flow(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        Popover::new("git-flow")
            .anchor(Anchor::TopLeft)
            .open(self.flow_form.is_some())
            .on_open_change(move |open, window, cx| {
                this.update(cx, |this, cx| match open {
                    true => {
                        this.ask_flow(window, cx);
                        if let Some(form) = &this.flow_form {
                            form.read(cx).focus_handle(cx).focus(window, cx);
                        }
                    }
                    false => {
                        this.flow_form = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .trigger(
                tool("flow", AppIcon::Flow, "Git Flow", !narrow)
                    .disabled(self.read_only.is_some() || !self.has_commits(cx)),
            )
            .when_some(self.flow_form.clone(), |popover, form| {
                popover
                    .track_focus(&form.read(cx).focus_handle(cx))
                    .child(div().w(ui(320.)).p(ui(4.)).child(form))
            })
    }
}
