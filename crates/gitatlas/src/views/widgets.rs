//! Small pieces that more than one screen uses.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Axis, Div, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _,
    base::{ResizeHandleRenderer, ResizeHandleState},
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        notification::{Notification, NotificationType},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

/// A panel of the window: rounded, on its own color, with a border.
pub fn card(
    id: &'static str,
    label: &'static str,
    cx: &App,
) -> impl IntoElement + ParentElement + Styled + use<> {
    let colors = colors(cx);
    v_flex()
        .id(id)
        .role(Role::Region)
        .aria_label(label)
        .test_support()
        .size_full()
        .overflow_hidden()
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.panel)
}

/// A button of the toolbar: the icon and, when there is room, what it does.
pub fn tool(
    id: impl Into<ElementId>,
    icon: AppIcon,
    label: impl Into<SharedString>,
    shows_label: bool,
) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .h(ui(28.))
        .px(ui(8.))
        .rounded(px(6.))
        .accessibility_label(label.clone())
        .child(
            h_flex()
                .gap(ui(6.))
                .child(Icon::new(icon).size(ui(16.)))
                .when(shows_label, |row| row.child(label)),
        )
}

/// A button that is only an icon.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: AppIcon,
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .small()
        .size(ui(24.))
        .p_0()
        .rounded(px(4.))
        .accessibility_label(label.clone())
        .tooltip(label)
        .child(Icon::new(icon).size(ui(16.)))
}

/// Text for when a panel has nothing to show.
pub fn empty(text: impl Into<SharedString>, cx: &App) -> Div {
    div().p(ui(12.)).text_color(colors(cx).secondary).child(text.into())
}

/// The gap between two panels is the handle. It only draws something under the pointer.
pub fn gap_handle() -> ResizeHandleRenderer {
    Rc::new(|handle, _, cx| {
        let length = match handle.state() {
            ResizeHandleState::Idle => 0.,
            ResizeHandleState::Hovered => 24.,
            ResizeHandleState::Pressed | ResizeHandleState::Dragging => 44.,
        };
        let line = div().flex_none().flex().items_center().justify_center();
        let pill = div().flex_none().rounded_full().bg(colors(cx).accent);
        let element: AnyElement = match handle.axis() {
            Axis::Horizontal => line
                .w(px(1.))
                .h_full()
                .child(pill.w(px(3.)).ml(px(-1.)).h(px(length)))
                .into_any_element(),
            Axis::Vertical => line
                .h(px(1.))
                .w_full()
                .child(pill.h(px(3.)).mt(px(-1.)).w(px(length)))
                .into_any_element(),
        };
        Some(element)
    })
}

/// The keys of a shortcut, each one in its little box.
pub fn keys(names: &'static [&'static str], color: Hsla) -> Div {
    h_flex().flex_none().gap(ui(3.)).children(names.iter().map(|name| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .min_w(ui(18.))
            .h(ui(18.))
            .px(ui(5.))
            .rounded(px(4.))
            .border_1()
            .border_b_2()
            .border_color(color.opacity(0.4))
            .text_size(ui(10.))
            .line_height(ui(10.))
            .child(*name)
    }))
}

/// A message over the window. Assistive technology reads it as it comes.
pub fn toast(kind: NotificationType, text: impl Into<SharedString>) -> Notification {
    let text = text.into();
    Notification::new().with_type(kind).content(move |_, _, _| {
        div()
            .id("toast-text")
            .role(Role::Status)
            .aria_label(text.clone())
            .child(text.clone())
            .test_support()
            .into_any_element()
    })
}
