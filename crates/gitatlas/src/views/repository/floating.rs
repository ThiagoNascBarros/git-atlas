//! A menu at a place of the window, for what is not a right click.

use gpui_kit::{
    Context, DismissEvent, Entity, Focusable as _, IntoElement, ParentElement as _, Pixels, Point,
    Subscription, Window, anchored, component::menu::PopupMenu, deferred, px,
};

use super::{
    RepositoryEvent, RepositoryView,
    menu::{self, Menu},
};

pub struct FloatingMenu {
    menu: Entity<PopupMenu>,
    at: Point<Pixels>,
    _closes: Subscription,
}

impl FloatingMenu {
    pub fn render(&self) -> impl IntoElement + use<> {
        let menu = anchored().position(self.at).snap_to_window_with_margin(px(8.));
        // Over the panels, and under the questions.
        deferred(menu.child(self.menu.clone())).with_priority(1)
    }
}

impl RepositoryView {
    pub fn open_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        let Menu { title, groups, at, keys } = menu;
        let this = cx.weak_entity();
        let ask = move |request, cx: &mut gpui_kit::App| {
            this.update(cx, |_, cx| cx.emit(RepositoryEvent::Ask(request))).ok();
        };
        let before = window.focused(cx);
        let menu = PopupMenu::build(window, cx, |menu, window, cx| {
            let menu = match title {
                Some(title) => menu.label(title),
                None => menu,
            };
            // Where the keyboard goes back to.
            let menu = match before {
                Some(before) => menu.action_context(before),
                None => menu,
            };
            menu::build(menu.scrollable(true), &groups, keys, ask, window, cx)
        });
        menu.focus_handle(cx).focus(window, cx);
        let closes = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.floating = None;
            cx.notify();
        });
        self.floating = Some(FloatingMenu { menu, at, _closes: closes });
        cx.notify();
    }
}
