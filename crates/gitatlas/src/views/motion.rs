//! Buttons whose icon moves the way of what they do, as in the design's "Movimento dos botões":
//! once under the pointer or the keyboard's focus, and again and again while Git works.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, ElementId, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    StatefulInteractiveElement as _, Styled as _, Transformation, Window,
    base::animation::cubic_bezier,
    component::{Disableable, Icon, Selectable, button::Button, h_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, radians, size,
};

use crate::{assets::AppIcon, theme::ui};

/// Where an icon is in the middle of its gesture. Distances are for an icon of 16 px.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pose {
    x: f32,
    y: f32,
    degrees: f32,
    width: f32,
    height: f32,
}

const REST: Pose = Pose { x: 0., y: 0., degrees: 0., width: 1., height: 1. };

const fn at(x: f32, y: f32) -> Pose {
    Pose { x, y, ..REST }
}

const fn turned(degrees: f32) -> Pose {
    Pose { degrees, ..REST }
}

impl Pose {
    fn towards(self, other: Self, part: f32) -> Self {
        let mix = |from: f32, to: f32| from + (to - from) * part;
        Self {
            x: mix(self.x, other.x),
            y: mix(self.y, other.y),
            degrees: mix(self.degrees, other.degrees),
            width: mix(self.width, other.width),
            height: mix(self.height, other.height),
        }
    }
}

/// Material's curves, by their control points.
type Curve = (f32, f32, f32, f32);
const STANDARD: Curve = (0.2, 0., 0., 1.);
const LEAVE: Curve = (0.3, 0., 0.8, 0.15);
const ARRIVE: Curve = (0.05, 0.7, 0.1, 1.);

/// A moment of the gesture, from 0 to 1, and the curve from it to the next.
type Frame = (f32, Pose, Curve);

/// Both of the arrows go out one side of the icon and come back from the other.
const RISE: &[Frame] = &[
    (0., REST, LEAVE),
    (0.33, at(0., -16.), STANDARD),
    (0.3301, at(0., 16.), ARRIVE),
    (1., REST, STANDARD),
];
const LAND: &[Frame] =
    &[(0., at(0., -5.), STANDARD), (0.6, at(0., 1.), STANDARD), (1., REST, STANDARD)];
const PULL: &[Frame] = &[
    (0., REST, STANDARD),
    (0.2, at(0., -2.5), LEAVE),
    (0.45, at(0., 16.), STANDARD),
    (0.4501, at(0., -16.), ARRIVE),
    (1., REST, STANDARD),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Moves(&'static [Frame]),
    /// Shows itself from the bottom up.
    Grows,
    /// Shows itself from left to right.
    Reveals,
    /// The arrow comes down from the cloud, that stays.
    Lands,
}

fn gesture(icon: AppIcon) -> Gesture {
    const S: Curve = STANDARD;
    Gesture::Moves(match icon {
        AppIcon::Branch => return Gesture::Grows,
        AppIcon::Merge | AppIcon::Checkmark => return Gesture::Reveals,
        AppIcon::CloudArrowDown => return Gesture::Lands,
        AppIcon::ArrowUp => RISE,
        AppIcon::ArrowDown => PULL,
        AppIcon::Archive => {
            const {
                &[
                    (0., at(0., -4.), S),
                    (0.55, Pose { height: 0.92, ..at(0., 1.5) }, S),
                    (1., REST, S),
                ]
            }
        }
        AppIcon::Undo => const { &[(0., REST, S), (0.4, turned(-40.), S), (1., REST, S)] },
        AppIcon::Redo => const { &[(0., REST, S), (0.4, turned(40.), S), (1., REST, S)] },
        AppIcon::Add | AppIcon::Dismiss | AppIcon::Settings => {
            const { &[(0., REST, S), (1., turned(90.), S)] }
        }
        AppIcon::Delete => {
            const {
                &[
                    (0., REST, S),
                    (0.2, turned(-8.), S),
                    (0.4, turned(8.), S),
                    (0.6, turned(-8.), S),
                    (0.8, turned(8.), S),
                    (1., REST, S),
                ]
            }
        }
        AppIcon::Copy => const { &[(0., REST, S), (0.4, at(2., -2.), S), (1., REST, S)] },
        AppIcon::Search => {
            const { &[(0., REST, S), (0.3, at(2., -1.), S), (0.65, at(-1., 2.), S), (1., REST, S)] }
        }
        AppIcon::Folder | AppIcon::FolderOpen => {
            const { &[(0., REST, S), (0.4, at(0., -2.5), S), (1., REST, S)] }
        }
        AppIcon::Tag | AppIcon::Moon | AppIcon::Sun => {
            const { &[(0., REST, S), (0.3, turned(-16.), S), (0.65, turned(10.), S), (1., REST, S)] }
        }
        AppIcon::SplitHorizontal | AppIcon::Whitespace => {
            const { &[(0., REST, S), (0.4, at(0., 2.), S), (1., REST, S)] }
        }
        AppIcon::SplitVertical => const { &[(0., Pose { width: 0.4, ..REST }, S), (1., REST, S)] },
        AppIcon::ArrowLeft => const { &[(0., REST, S), (0.4, at(-3., 0.), S), (1., REST, S)] },
        _ => const { &[(0., Pose { width: 0.8, height: 0.8, ..REST }, S), (1., REST, S)] },
    })
}

fn duration(icon: AppIcon) -> Duration {
    Duration::from_millis(match icon {
        AppIcon::ArrowUp => 600,
        AppIcon::ArrowDown => 700,
        AppIcon::CloudArrowDown => 500,
        _ => 400,
    })
}

fn pose(frames: &[Frame], time: f32) -> Pose {
    let next = frames.partition_point(|(moment, ..)| *moment <= time);
    let Some((end, to, _)) = frames.get(next) else {
        return frames.last().map_or(REST, |(_, pose, _)| *pose);
    };
    let Some((start, from, (x1, y1, x2, y2))) = next.checked_sub(1).and_then(|it| frames.get(it))
    else {
        return *to;
    };
    from.towards(*to, cubic_bezier(*x1, *y1, *x2, *y2)((time - start) / (end - start)))
}

fn draw(icon: AppIcon, side: f32, time: f32) -> AnyElement {
    let part = |icon| Icon::new(icon).size(ui(side)).flex_none();
    let drawing = part(icon);
    let moved = |drawing: Icon, pose: Pose| {
        let scale = side / 16.;
        let moved = Transformation::translate(point(px(pose.x * scale), px(pose.y * scale)));
        let turned = moved.with_rotation(radians(pose.degrees.to_radians()));
        drawing.transform(turned.with_scaling(size(pose.width, pose.height)))
    };
    let shown = |part: f32| cubic_bezier(0.2, 0., 0., 1.)(part);
    match gesture(icon) {
        Gesture::Moves(frames) => moved(drawing, pose(frames, time)).into_any_element(),
        Gesture::Lands => div()
            .size_full()
            .child(part(AppIcon::CloudArrowDownBack).absolute().inset_0())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity((time / 0.6).min(1.))
                    .child(moved(part(AppIcon::CloudArrowDownFront), pose(LAND, time))),
            )
            .into_any_element(),
        Gesture::Grows => div()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(ui(side * shown(time)))
            .overflow_hidden()
            .child(drawing.absolute().bottom_0().left_0())
            .into_any_element(),
        Gesture::Reveals => div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(ui(side * shown(time)))
            .overflow_hidden()
            .child(drawing.absolute().top_0().left_0())
            .into_any_element(),
    }
}

/// Something without a button is going on.
pub fn working(id: impl Into<ElementId>, side: f32, cx: &App) -> AnyElement {
    let icon = Icon::new(AppIcon::ArrowSync).size(ui(side)).flex_none();
    if cx.reduce_motion() {
        return icon.into_any_element();
    }
    let turn = |icon: Icon, time: f32| {
        icon.transform(Transformation::rotate(radians(time * std::f32::consts::TAU)))
    };
    icon.with_animation(id, Animation::new(Duration::from_millis(1100)).repeat(), turn)
        .into_any_element()
}

/// When the gesture of a button starts.
#[derive(Debug, Default)]
struct Attention {
    hovered: bool,
    focused: bool,
    /// Grows with each start, so that the animation begins again.
    turn: u32,
}

impl Attention {
    fn has(&self) -> bool {
        self.hovered || self.focused
    }

    fn set(&mut self, hovered: bool, focused: bool) {
        let had = self.has();
        (self.hovered, self.focused) = (hovered, focused);
        if self.has() && !had {
            self.turn += 1;
        }
    }
}

/// A [`Button`] with an icon that moves.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: AppIcon,
    side: f32,
    button: Button,
    content: Option<AnyElement>,
    gap: f32,
    disabled: bool,
    busy: bool,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: AppIcon) -> Self {
        let id = id.into();
        Self {
            button: Button::new(id.clone()),
            id,
            icon,
            side: 16.,
            content: None,
            gap: 6.,
            disabled: false,
            busy: false,
        }
    }

    /// Changes the button around the icon.
    pub fn style(mut self, change: impl FnOnce(Button) -> Button) -> Self {
        self.button = change(self.button);
        self
    }

    pub fn icon_size(mut self, side: f32) -> Self {
        self.side = side;
        self
    }

    /// What comes after the icon, and how far from it.
    pub fn content(mut self, gap: f32, content: impl IntoElement) -> Self {
        self.gap = gap;
        self.content = Some(content.into_any_element());
        self
    }

    pub fn on_click(self, act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.style(|button| button.on_click(act))
    }

    /// Git is working on it: the gesture repeats, and clicks do nothing.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
}

impl Disableable for IconButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Selectable for IconButton {
    fn selected(self, selected: bool) -> Self {
        self.style(|button| button.selected(selected))
    }

    fn is_selected(&self) -> bool {
        self.button.is_selected()
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, icon, side, button, content, gap, disabled, busy } = self;
        let key = |name: &'static str| ElementId::from((id.clone(), name));
        let focus: FocusHandle =
            window.use_keyed_state(key("focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let attention = window.use_keyed_state(key("attention"), cx, |_, _| Attention::default());
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        if attention.read(cx).focused != focused {
            attention.update(cx, |it, _| it.set(it.hovered, focused));
        }
        let (plays, turn) = {
            let attention = attention.read(cx);
            (attention.has() && !disabled, attention.turn)
        };
        let holder = div()
            .relative()
            .flex_none()
            .size(ui(side))
            // These two leave the icon's box and come back.
            .when(matches!(icon, AppIcon::ArrowUp | AppIcon::ArrowDown), |it| it.overflow_hidden());
        let still = Icon::new(icon).size(ui(side));
        let holder = match (busy, plays) {
            _ if cx.reduce_motion() => holder.child(still).into_any_element(),
            (true, _) => {
                // Slower than once, and it does not stop.
                let animation = Animation::new(duration(icon) + Duration::from_millis(200));
                let animate =
                    move |holder: gpui_kit::Div, time| holder.child(draw(icon, side, time));
                holder.with_animation("busy", animation.repeat(), animate).into_any_element()
            }
            (_, true) => {
                let animate =
                    move |holder: gpui_kit::Div, time| holder.child(draw(icon, side, time));
                let animation = Animation::new(duration(icon));
                holder.with_animation(("turn", turn), animation, animate).into_any_element()
            }
            _ => holder.child(still).into_any_element(),
        };
        // The button's own hover is taken by its tooltip.
        let sensor = div().id("sensor").absolute().inset_0().on_hover(move |hovered, _, cx| {
            let hovered = *hovered;
            attention.update(cx, |it, cx| {
                it.set(hovered, it.focused);
                cx.notify();
            });
        });
        button.track_focus(&focus).disabled(disabled || busy).relative().child(sensor).child(
            match content {
                Some(content) => h_flex()
                    .when(gap > 6., |row| row.w_full())
                    .gap(ui(gap))
                    .child(holder)
                    .child(content)
                    .into_any_element(),
                None => holder,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Attention, Gesture, Pose, REST, at, gesture, pose, turned};
    use crate::assets::AppIcon;

    fn moment(icon: AppIcon, time: f32) -> Pose {
        match gesture(icon) {
            Gesture::Moves(frames) => pose(frames, time),
            _ => panic!("{icon:?} does not move"),
        }
    }

    #[test]
    fn each_icon_moves_the_way_of_what_it_does() {
        // Sending goes up and out, and pulling gains momentum before coming down.
        assert!(moment(AppIcon::ArrowUp, 0.25).y < -2.);
        assert!(moment(AppIcon::ArrowUp, 0.34).y > 2.);
        assert!(moment(AppIcon::ArrowDown, 0.19).y < 0.);
        assert!(moment(AppIcon::ArrowDown, 0.44).y > 2.);
        assert_eq!(moment(AppIcon::Undo, 0.4), turned(-40.));
        assert_eq!(moment(AppIcon::Redo, 0.4), turned(40.));
        assert_eq!(moment(AppIcon::ArrowLeft, 0.4), at(-3., 0.));
    }

    #[test]
    fn a_gesture_ends_with_the_icon_as_it_was() {
        let icons = [AppIcon::ArrowUp, AppIcon::ArrowDown, AppIcon::Archive, AppIcon::Delete];
        for icon in icons.into_iter().chain([AppIcon::Pin, AppIcon::SplitVertical]) {
            assert_eq!(moment(icon, 1.), REST, "{icon:?}");
        }
        // A quarter turn leaves these three looking the same.
        assert_eq!(moment(AppIcon::Settings, 1.), turned(90.));
    }

    #[test]
    fn plays_once_for_the_pointer_and_the_focus_together() {
        let mut attention = Attention::default();
        attention.set(true, false);
        attention.set(true, true);
        attention.set(false, true);
        assert!(attention.has() && attention.turn == 1);
        attention.set(false, false);
        assert!(!attention.has());
        attention.set(true, false);
        assert_eq!(attention.turn, 2);
    }
}
