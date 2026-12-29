//! Small pieces that more than one screen uses.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Axis, Context, Div, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _,
    base::{ResizeHandleRenderer, ResizeHandleState},
    component::{
        Sizable as _,
        button::ButtonVariants as _,
        h_flex,
        notification::{Notification, NotificationType},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::motion::IconButton;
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
) -> IconButton {
    let label = label.into();
    let button = IconButton::new(id, icon).moving().style(|button| {
        let button = button.ghost().h(ui(28.)).px(ui(8.)).rounded(px(6.));
        let button = button.accessibility_label(label.clone());
        if shows_label { button } else { button.tooltip(label.clone()) }
    });
    if shows_label { button.content(6., label) } else { button }
}

/// The same, for a button that does not always do the same: `about` says what it does now.
pub fn changing_tool(
    id: impl Into<ElementId>,
    icon: AppIcon,
    label: &'static str,
    about: String,
    keys: &str,
    shows_label: bool,
) -> IconButton {
    let button = IconButton::new(id, icon).moving().style(|button| {
        let button = button.ghost().h(ui(28.)).px(ui(8.)).rounded(px(6.));
        button.tooltip(format!("{about} ({keys})")).accessibility_label(about)
    });
    if shows_label { button.content(6., label) } else { button }
}

/// A button that is only an icon.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: AppIcon,
    label: impl Into<SharedString>,
) -> IconButton {
    let label = label.into();
    IconButton::new(id, icon).style(|button| {
        let button = button.ghost().small().size(ui(24.)).p_0().rounded(px(4.));
        button.accessibility_label(label.clone()).tooltip(label)
    })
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
    let toast = Notification::new().with_type(kind);
    toast.content(move |_, _, _| toast_text(text.clone()).into_any_element())
}

/// What a message says, for the ones that have more than text.
pub fn toast_text(text: SharedString) -> impl IntoElement {
    div().id("toast-text").role(Role::Status).aria_label(text.clone()).child(text).test_support()
}

/// One of a few options, all of them in sight. Changing takes effect at once.
pub fn choice<V: 'static, T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &[(T, &'static str)],
    chosen: T,
    cx: &mut Context<V>,
    pick: impl Fn(T, &mut Context<V>) + Copy + 'static,
) -> AnyElement {
    let colors = colors(cx);
    let options: Vec<_> = options
        .iter()
        .map(|&(value, name)| {
            let is_chosen = value == chosen;
            div()
                .id(name)
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_selected(is_chosen)
                .tab_index(0)
                .px(ui(9.))
                .py(ui(1.))
                .rounded(px(3.))
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .cursor_pointer()
                .focus_visible(|it| it.border_color(colors.focus))
                .map(|it| match is_chosen {
                    true => it.bg(colors.selected),
                    false => it.text_color(colors.secondary).hover(|it| it.text_color(colors.text)),
                })
                .on_click(cx.listener(move |_, _, _, cx| pick(value, cx)))
                .child(name)
                .test_support()
        })
        .collect();
    h_flex()
        .id(label)
        .role(Role::RadioGroup)
        .aria_label(label)
        .p(px(1.))
        .rounded(px(5.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor)
        .children(options)
        .into_any_element()
}
