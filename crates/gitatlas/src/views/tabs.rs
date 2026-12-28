//! The strip with one tab for each open repository. The active one joins the bar below it.

use gpui_kit::{
    AnyElement, Context, EventEmitter, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, PathBuilder, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, canvas,
    component::{Icon, StyledExt as _, h_flex, tooltip::Tooltip},
    div, point,
    prelude::FluentBuilder as _,
    px,
};

use super::widgets::icon_button;
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabsEvent {
    Activate(usize),
    Close(usize),
    /// "+": the start screen, to open another one.
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabItem {
    pub name: SharedString,
    pub path: SharedString,
}

#[derive(Default)]
pub struct TabsView {
    items: Vec<TabItem>,
    active: Option<usize>,
}

impl EventEmitter<TabsEvent> for TabsView {}

impl TabsView {
    pub fn set(&mut self, items: Vec<TabItem>, active: Option<usize>, cx: &mut Context<Self>) {
        self.items = items;
        self.active = active;
        cx.notify();
    }

    pub fn items(&self) -> &[TabItem] {
        &self.items
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    fn render_tab(&self, index: usize, item: &TabItem, cx: &mut Context<Self>) -> AnyElement {
        let colors = colors(cx);
        let is_active = self.active == Some(index);
        // The line between two tabs hides beside the active one.
        let separates = !is_active && self.active != Some(index + 1);
        let group = SharedString::from(format!("tab-{index}"));
        let path = item.path.clone();
        let close =
            icon_button(("close-tab", index), AppIcon::Dismiss, format!("Fechar {}", item.name))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(TabsEvent::Close(index));
                }));
        h_flex()
            .id(("tab", index))
            .group(group.clone())
            .role(Role::Tab)
            .aria_label(item.name.clone())
            .aria_selected(is_active)
            .relative()
            .flex_1()
            .min_w(ui(64.))
            .max_w(ui(200.))
            .h(ui(34.))
            .pl(ui(12.))
            .pr(ui(6.))
            .gap(ui(8.))
            .rounded_t(px(8.))
            .map(|tab| match is_active {
                true => tab
                    .bg(colors.panel)
                    .font_semibold()
                    .child(flare(true, colors.panel))
                    .child(flare(false, colors.panel)),
                false => tab.text_color(colors.secondary).hover(|it| it.text_color(colors.text)),
            })
            .when(separates, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(ui(9.))
                        .w(px(1.))
                        .h(ui(16.))
                        .bg(colors.border)
                        .group_hover(group.clone(), |it| it.opacity(0.)),
                )
            })
            .tooltip(move |window, cx| Tooltip::new(path.clone()).build(window, cx))
            // The strip is also what moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |_, _, _, cx| cx.emit(TabsEvent::Close(index))),
            )
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(TabsEvent::Activate(index))))
            .child(
                Icon::new(AppIcon::Folder)
                    .size(ui(16.))
                    .when(is_active, |icon| icon.text_color(colors.accent)),
            )
            .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
            .child(
                div()
                    .flex_none()
                    .when(!is_active, |it| it.opacity(0.).group_hover(group, |it| it.opacity(1.)))
                    .child(close),
            )
            .test_support()
            .into_any_element()
    }
}

/// The little curve at each foot of the active tab.
fn flare(is_left: bool, color: Hsla) -> impl IntoElement {
    let curve = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (near, far) = match is_left {
                true => (bounds.right(), bounds.left()),
                false => (bounds.left(), bounds.right()),
            };
            let mut path = PathBuilder::fill();
            path.move_to(point(far, bounds.bottom()));
            path.curve_to(point(near, bounds.top()), point(near, bounds.bottom()));
            path.line_to(point(near, bounds.bottom()));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    );
    let curve = curve.absolute().bottom_0().size(px(8.));
    if is_left { curve.left(px(-8.)) } else { curve.right(px(-8.)) }
}

impl Render for TabsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| self.render_tab(index, item, cx))
            .collect();
        h_flex()
            .id("tabs")
            .role(Role::TabList)
            .flex_1()
            .min_w_0()
            .h_full()
            .items_end()
            .children(tabs)
            .child(
                div()
                    .flex_none()
                    .pl(ui(8.))
                    .pb(ui(5.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        icon_button("new-tab", AppIcon::Add, "Abrir outro repositório")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(TabsEvent::New))),
                    ),
            )
    }
}
