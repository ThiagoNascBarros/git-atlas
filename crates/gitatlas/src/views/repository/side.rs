//! The panel on the right: what no commit has yet, or what the selected commit did.

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::{RepositoryEvent, RepositoryView};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
    views::widgets::{card, empty, icon_button},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SideTab {
    #[default]
    Changes,
    Commit,
    /// Only while there is one to tell about.
    Submodule,
}

impl SideTab {
    fn name(self) -> &'static str {
        match self {
            Self::Changes => "Alterações",
            Self::Commit => "Commit",
            Self::Submodule => "Submódulo",
        }
    }
}

impl RepositoryView {
    pub fn side(&self) -> SideTab {
        self.side
    }

    pub fn show_side(&mut self, side: SideTab, cx: &mut Context<Self>) {
        self.side = side;
        cx.notify();
    }

    fn set_as_tree(&mut self, as_tree: bool, cx: &mut Context<Self>) {
        self.change_layout(|layout| layout.files_as_tree = as_tree, cx);
    }

    fn render_side_tab(&self, tab: SideTab, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_active = self.side == tab;
        let colors = colors(cx);
        div()
            .id(tab.name())
            .role(Role::Tab)
            .aria_label(tab.name())
            .aria_selected(is_active)
            .tab_index(0)
            .relative()
            .h_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .map(|it| match is_active {
                true => it.font_semibold().child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(3.))
                        .rounded_t(px(3.))
                        .bg(colors.accent),
                ),
                false => it.text_color(colors.secondary).hover(|it| it.text_color(colors.text)),
            })
            .focus_visible(|it| it.text_color(colors.focus))
            .on_click(cx.listener(move |this, _, _, cx| this.show_side(tab, cx)))
            .child(tab.name())
            .test_support()
    }

    pub(super) fn render_side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let border = colors(cx).border;
        let as_tree = self.layout.files_as_tree;
        let (icon, label) = match as_tree {
            true => (AppIcon::List, "Ver os arquivos em lista"),
            false => (AppIcon::Folder, "Ver os arquivos por pasta"),
        };
        let tabs = h_flex()
            .flex_none()
            .h(ui(36.))
            .px(ui(12.))
            .gap(ui(24.))
            .border_b_1()
            .border_color(border)
            .child(self.render_side_tab(SideTab::Changes, cx))
            .child(self.render_side_tab(SideTab::Commit, cx))
            .when(self.side == SideTab::Submodule, |it| {
                it.child(self.render_side_tab(SideTab::Submodule, cx))
            })
            .child(div().flex_1())
            .when(self.side == SideTab::Changes && self.read_only.is_none(), |it| {
                let icon = AppIcon::DocumentSettings;
                it.child(
                    icon_button("edit-ignore", icon, "Editar o .gitignore")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(RepositoryEvent::EditIgnore))),
                )
            })
            .when(self.side != SideTab::Submodule, |it| {
                it.child(
                    icon_button("files-as-tree", icon, label).on_click(
                        cx.listener(move |this, _, _, cx| this.set_as_tree(!as_tree, cx)),
                    ),
                )
            });
        let content = match self.side {
            SideTab::Commit => self.details.clone().into_any_element(),
            SideTab::Submodule => self.submodule.clone().into_any_element(),
            SideTab::Changes => {
                let files = match self.status.changed_files() {
                    0 => empty("Nenhuma alteração.", cx).into_any_element(),
                    _ => self.files.clone().into_any_element(),
                };
                v_flex()
                    .size_full()
                    .child(div().flex_1().min_h_0().pt(ui(6.)).child(files))
                    .when(self.read_only.is_none(), |it| it.child(self.commit_box.clone()))
                    .into_any_element()
            }
        };
        card("changes", "Painel do commit", cx)
            .child(tabs)
            .child(v_flex().flex_1().min_h_0().child(content))
    }
}
