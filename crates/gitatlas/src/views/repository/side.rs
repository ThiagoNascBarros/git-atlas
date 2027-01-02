//! The panel on the right: what no commit has yet, or what the selected commit did.

use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{RepositoryEvent, RepositoryView, history::Selection, menu::Request};
use crate::{
    actions,
    assets::AppIcon,
    theme::{colors, ui, ui_px},
    views::widgets::{card, empty, icon_button},
};

/// What the panel shows. It follows what is selected in the history.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Changes,
    Commit,
    /// Only while there is one to tell about.
    Submodule,
    Comparison,
}

/// Opens a menu with what is needed now and then, so that it does not take the place of the rest.
pub(super) fn tools_button(id: &'static str, about: &'static str, cx: &App) -> Button {
    let row = h_flex()
        .gap(ui(6.))
        .child(Icon::new(AppIcon::Wrench).size(ui(16.)))
        .child("Ferramentas")
        .child(Icon::new(AppIcon::ChevronDown).size(ui(12.)).text_color(colors(cx).secondary));
    Button::new(id)
        .ghost()
        .flex_none()
        .h(ui(28.))
        .px(ui(8.))
        .rounded(px(6.))
        .accessibility_label(about)
        .child(row)
}

impl RepositoryView {
    pub fn side(&self) -> Side {
        self.side
    }

    pub fn show_side(&mut self, side: Side, cx: &mut Context<Self>) {
        self.side = side;
        cx.notify();
    }

    fn set_as_tree(&mut self, as_tree: bool, cx: &mut Context<Self>) {
        self.change_layout(|layout| layout.files_as_tree = as_tree, cx);
    }

    /// From a commit to what no commit has yet.
    fn show_changes(&mut self, cx: &mut Context<Self>) {
        // The row of the history has them too, when there are any.
        if self.history.read(cx).has_local_changes() {
            self.history.update(cx, |it, cx| it.select(Selection::Local, cx));
        }
        self.show_side(Side::Changes, cx);
    }

    fn render_changes_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let can_put_away = self.can_put_away();
        let can_discard = !self.status.changes.is_empty();
        tools_button("changes-tools", "Ferramentas das alterações", cx).dropdown_menu(
            move |menu, _, cx| {
                let item = |icon: AppIcon, label: &'static str, event: RepositoryEvent| {
                    let this = this.clone();
                    PopupMenuItem::new(label).icon(icon).on_click(move |_, _, cx| {
                        this.update(cx, |_, cx| cx.emit(event.clone())).ok();
                    })
                };
                let ask = RepositoryEvent::Ask;
                let put_away = item(AppIcon::Archive, "Guardar alterações", ask(Request::PutAway));
                let ignore = item(
                    AppIcon::DocumentSettings,
                    "Editar o .gitignore",
                    RepositoryEvent::EditIgnore,
                );
                let label = "Descartar tudo que não foi preparado";
                let discard = item(AppIcon::Undo, label, ask(Request::DiscardAll)).danger();
                menu.min_w(ui_px(300., cx))
                    .item(put_away.action(Box::new(actions::PutAway)).disabled(!can_put_away))
                    .item(ignore)
                    .separator()
                    .item(discard.disabled(!can_discard))
            },
        )
    }

    fn render_side_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = colors(cx);
        let as_tree = self.layout.files_as_tree;
        let (icon, label) = match as_tree {
            true => (AppIcon::List, "Ver os arquivos em lista"),
            false => (AppIcon::Folder, "Ver os arquivos por pasta"),
        };
        let details = self.details.read(cx).details();
        let details = details.filter(|_| self.side == Side::Commit);
        let title = match (self.side, details) {
            (Side::Changes, _) => "Alterações",
            (Side::Commit, Some(details)) if details.is_stash => "Stash",
            (Side::Commit, _) => "Commit",
            (Side::Submodule, _) => "Submódulo",
            (Side::Comparison, _) => "Comparação",
        };
        let goes_back = self.side == Side::Commit && self.comparison.read(cx).ready().is_some();
        let back = goes_back.then(|| {
            icon_button("back-to-comparison", AppIcon::ArrowLeft, "Voltar à comparação")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::BackToComparison)))
        });
        let hash = details.map(|details| {
            let copy = icon_button("copy-hash", AppIcon::Copy, "Copiar hash");
            h_flex()
                .gap(ui(2.))
                .child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(colors.secondary)
                        .child(details.commit.short_hash().to_owned()),
                )
                .child(copy.on_click(cx.listener(|this, _, window, cx| {
                    this.details.update(cx, |it, cx| it.copy_hash(window, cx));
                })))
        });
        h_flex()
            .flex_none()
            .h(ui(40.))
            .pl(ui(12.))
            .pr(ui(6.))
            .gap(ui(8.))
            .border_b_1()
            .border_color(colors.border)
            .children(back)
            .child(
                div()
                    .id("side-title")
                    .role(Role::Heading)
                    .aria_label(format!("Painel: {title}"))
                    .font_semibold()
                    .child(title)
                    .test_support(),
            )
            .children(hash)
            .when(self.side == Side::Changes, |it| {
                let count = self.status.changed_files().to_string();
                it.child(div().text_color(colors.secondary).child(count))
            })
            .child(div().flex_1())
            .when(self.side == Side::Changes && self.read_only.is_none(), |it| {
                it.child(self.render_changes_tools(cx))
            })
            .when(self.side != Side::Submodule, |it| {
                let button = icon_button("files-as-tree", icon, label);
                it.child(
                    button.on_click(
                        cx.listener(move |this, _, _, cx| this.set_as_tree(!as_tree, cx)),
                    ),
                )
            })
            .when(self.side == Side::Comparison, |it| {
                let close = icon_button("close-comparison", AppIcon::Dismiss, "Fechar comparação");
                it.child(
                    close.on_click(
                        cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::CloseComparison)),
                    ),
                )
            })
    }

    /// Under a commit or a submodule, so that what was not committed is never out of sight.
    fn render_pending(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = match self.status.changed_files() {
            0 => "Nada fora de um commit".to_owned(),
            1 => "1 arquivo ainda não commitado".to_owned(),
            count => format!("{count} arquivos ainda não commitados"),
        };
        h_flex()
            .flex_none()
            .py(ui(6.))
            .pl(ui(12.))
            .pr(ui(6.))
            .gap(ui(8.))
            .border_t_1()
            .border_color(colors(cx).border)
            .child(
                div()
                    .id("pending")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(text)
                    .test_support(),
            )
            .child(
                Button::new("show-changes")
                    .ghost()
                    .h(ui(28.))
                    .label("Ver alterações")
                    .accessibility_label("Ver alterações")
                    .on_click(cx.listener(|this, _, _, cx| this.show_changes(cx))),
            )
    }

    fn with_pending(&self, content: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let is_shown = self.read_only.is_none() || self.status.changed_files() > 0;
        v_flex()
            .size_full()
            .child(div().flex_1().min_h_0().child(content))
            .when(is_shown, |it| it.child(self.render_pending(cx)))
    }

    pub(super) fn render_side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let can_write = self.read_only.is_none();
        let content = match self.side {
            Side::Commit => self.with_pending(self.details.clone(), cx),
            Side::Submodule => self.with_pending(self.submodule.clone(), cx),
            Side::Comparison => v_flex().size_full().child(self.comparison.clone()),
            Side::Changes => {
                let files = match self.status.changed_files() {
                    0 => empty("Nenhuma alteração.", cx).into_any_element(),
                    _ => self.files.clone().into_any_element(),
                };
                v_flex()
                    .size_full()
                    .child(div().flex_1().min_h_0().pt(ui(6.)).child(files))
                    .when(can_write, |it| it.child(self.commit_box.clone()))
            }
        };
        card("changes", "Painel do commit", cx)
            .child(self.render_side_header(cx))
            .child(v_flex().flex_1().min_h_0().child(content))
    }
}
