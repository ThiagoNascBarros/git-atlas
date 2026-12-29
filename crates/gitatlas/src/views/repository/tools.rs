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

use super::{RepositoryEvent, RepositoryView};
use crate::{assets::AppIcon, theme::ui};

impl RepositoryView {
    pub(super) fn render_tools(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const NAME: &str = "Ferramentas";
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
                menu.item(item(AppIcon::History, "Reflog", RepositoryEvent::Reflog))
            })
    }
}
