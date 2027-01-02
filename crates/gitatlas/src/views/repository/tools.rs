//! What is not for every day, in a menu of the toolbar.

use gpui_kit::{
    Context, IntoElement, Styled as _,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::FluentBuilder as _,
    px,
};

use super::{
    RepositoryEvent, RepositoryView,
    menu::{BisectStep, Request},
};
use crate::{assets::AppIcon, theme::ui};

impl RepositoryView {
    pub(super) fn render_tools(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const NAME: &str = "Ferramentas";
        let can_search =
            self.status.has_commits && self.status.bisect.is_none() && self.read_only.is_none();
        let can_write = self.read_only.is_none();
        let can_add = self.status.has_commits && can_write;
        let this = cx.weak_entity();
        Button::new("tools")
            .ghost()
            .small()
            .h(ui(28.))
            .px(ui(8.))
            .rounded(px(6.))
            .icon(Icon::new(AppIcon::Wrench).size(ui(16.)))
            .accessibility_label(NAME)
            .map(|button| match narrow {
                true => button.tooltip(NAME),
                false => button.label(NAME).dropdown_caret(true),
            })
            .dropdown_menu(move |menu, _, _| {
                let item = |icon, label: &'static str, event: RepositoryEvent| {
                    let this = this.clone();
                    PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, _, cx| {
                        this.update(cx, |_, cx| cx.emit(event.clone())).ok();
                    })
                };
                let menu = menu.item(item(AppIcon::History, "Reflog", RepositoryEvent::Reflog));
                let start = RepositoryEvent::Ask(Request::Bisect(BisectStep::Start));
                let search = item(AppIcon::Beaker, "Procurar o commit com erro", start);
                let worktree = RepositoryEvent::Ask(Request::CreateWorktree(None));
                let worktree = item(AppIcon::FolderOpen, "Criar worktree", worktree);
                let submodule = RepositoryEvent::Ask(Request::AddSubmodule);
                let submodule = item(AppIcon::Box, "Adicionar submódulo", submodule);
                let large = RepositoryEvent::Ask(Request::LargeFiles);
                let large = item(AppIcon::Cube, "Arquivos grandes (Git LFS)", large);
                menu.when(can_search, |menu| menu.item(search))
                    .when(can_write, |menu| menu.separator())
                    .when(can_add, |menu| menu.item(worktree))
                    .when(can_write, |menu| menu.item(submodule).item(large))
            })
    }
}
