//! Pieces of the questions that open over the window.

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        Disableable as _, Icon, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

/// The way out and the button that goes on, at the end.
pub fn footer(
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    submit: impl Into<Option<Button>>,
) -> impl IntoElement {
    footer_with("Cancelar", close, submit)
}

/// The same, when the way out has a name of its own.
pub fn footer_with(
    cancel: impl Into<SharedString>,
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    submit: impl Into<Option<Button>>,
) -> impl IntoElement {
    footer_starting(None, cancel, close, submit)
}

/// The same, with another way to go on at the start.
pub fn footer_starting(
    other: Option<Button>,
    cancel: impl Into<SharedString>,
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    submit: impl Into<Option<Button>>,
) -> impl IntoElement {
    let cancel = cancel.into();
    h_flex()
        .gap(ui(8.))
        .children(other)
        .child(div().flex_1())
        .child(
            Button::new("cancel")
                .ghost()
                .label(cancel.clone())
                .accessibility_label(cancel)
                .on_click(close),
        )
        .children(submit.into())
}

/// A field with its name over it.
pub fn labeled(name: &'static str, field: impl IntoElement) -> Div {
    v_flex().gap(ui(4.)).child(div().font_semibold().child(name)).child(field)
}

/// Something to know before going on.
pub fn note(icon: AppIcon, color: Hsla, text: impl Into<SharedString>) -> impl IntoElement {
    let text = text.into();
    h_flex()
        .id(text.clone())
        .aria_label(text.clone())
        .items_start()
        .gap(ui(8.))
        .child(Icon::new(icon).flex_none().mt(ui(2.)).size(ui(16.)).text_color(color))
        .child(div().flex_1().min_w_0().child(text))
        .test_support()
}

/// A field for a folder, with a button that asks the system for one.
pub fn folder_field(
    name: &'static str,
    field: impl IntoElement,
    is_disabled: bool,
    browse: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let button = Button::new("browse")
        .icon(Icon::new(AppIcon::FolderOpen).size(ui(16.)))
        .label("Escolher")
        .accessibility_label("Escolher uma pasta")
        .disabled(is_disabled)
        .on_click(browse);
    let field = h_flex().gap(ui(8.)).child(div().flex_1().min_w_0().child(field)).child(button);
    labeled(name, field)
}

/// Why it was not done, in the form where it can be fixed.
pub fn problem(text: Option<&SharedString>, cx: &App) -> Option<AnyElement> {
    let text = text?.clone();
    let colors = colors(cx);
    let problem = h_flex()
        .id("form-problem")
        .role(Role::Alert)
        .aria_label(text.clone())
        .items_start()
        .gap(ui(6.))
        .text_size(ui(12.))
        .child(Icon::new(AppIcon::Error).size(ui(16.)).text_color(colors.danger))
        .child(div().flex_1().min_w_0().child(text))
        .test_support();
    Some(problem.into_any_element())
}

/// One of the ways to do something, with what each one means.
pub struct Way<T> {
    pub value: T,
    pub name: &'static str,
    pub about: SharedString,
    pub is_disabled: bool,
}

impl<T> Way<T> {
    pub fn new(value: T, name: &'static str, about: impl Into<SharedString>) -> Self {
        Self { value, name, about: about.into(), is_disabled: false }
    }
}

/// The ways, one below the other, with one of them chosen.
pub fn ways<V: 'static, T: Copy + PartialEq + 'static>(
    label: &'static str,
    ways: Vec<Way<T>>,
    chosen: T,
    cx: &mut Context<V>,
    pick: impl Fn(&mut V, T, &mut Context<V>) + Copy + 'static,
) -> AnyElement {
    let colors = colors(cx);
    let rows: Vec<_> = ways
        .into_iter()
        .map(|way| {
            let (value, is_chosen) = (way.value, way.value == chosen);
            let dot = div()
                .flex_none()
                .mt(ui(2.))
                .size(ui(16.))
                .rounded_full()
                .border_1()
                .border_color(if is_chosen { colors.accent } else { colors.control })
                .flex()
                .items_center()
                .justify_center()
                .when(is_chosen, |dot| {
                    dot.child(div().size(ui(8.)).rounded_full().bg(colors.accent))
                });
            h_flex()
                .id(way.name)
                .role(Role::RadioButton)
                .aria_label(way.name)
                .aria_selected(is_chosen)
                .items_start()
                .gap(ui(10.))
                .px(ui(12.))
                .py(ui(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(if is_chosen { colors.accent } else { colors.border })
                .when(is_chosen, |row| row.bg(colors.selected))
                .map(|row| match way.is_disabled {
                    true => row.text_color(colors.faint),
                    false => row
                        .tab_index(0)
                        .cursor_pointer()
                        .focus_visible(|row| row.border_color(colors.focus))
                        .when(!is_chosen, |row| row.hover(|row| row.bg(colors.hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            pick(this, value, cx);
                            cx.notify();
                        })),
                })
                .child(dot)
                .child(
                    v_flex().flex_1().min_w_0().child(div().font_semibold().child(way.name)).child(
                        div()
                            .when(!way.is_disabled, |it| it.text_color(colors.secondary))
                            .child(way.about),
                    ),
                )
                .test_support()
        })
        .collect();
    v_flex()
        .id(label)
        .role(Role::RadioGroup)
        .aria_label(label)
        .gap(ui(8.))
        .children(rows)
        .into_any_element()
}
