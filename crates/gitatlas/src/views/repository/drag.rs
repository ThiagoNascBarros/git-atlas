//! Taking a branch over another with the mouse.

use gitatlas_core::vcs::engine::Place;
use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Point, Render, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    component::{Icon, StyledExt as _, h_flex},
    div, px,
};

use super::menu::{Request, Target};
use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

/// What goes along with the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraggedBranch(pub Place);

/// Its picture, beside the pointer so that it does not hide what is under it.
struct Chip {
    branch: Place,
    /// Where the pointer took the row.
    held: Point<Pixels>,
}

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = colors(cx);
        let icon = match self.branch {
            Place::Remote { .. } => AppIcon::Globe,
            _ => AppIcon::Branch,
        };
        let chip = h_flex()
            .h(ui(26.))
            .px(ui(8.))
            .gap(ui(6.))
            .rounded(px(6.))
            .bg(colors.raised)
            .border_1()
            .border_color(colors.accent)
            .text_size(ui(12.))
            .text_color(colors.text)
            .font_semibold()
            .shadow_md()
            .child(Icon::new(icon).size(ui(14.)))
            .child(self.branch.full_name());
        div().pl(self.held.x + px(12.)).pt(self.held.y + px(12.)).child(chip)
    }
}

/// Lets it be taken, if it is a branch, and lets others be dropped over it, if it is one from here.
pub fn with_drag(
    element: Stateful<gpui_kit::Div>,
    target: &Target,
    ask: impl Fn(Request, &mut App) + 'static,
) -> Stateful<gpui_kit::Div> {
    let place = match target {
        Target::Branch { name, .. } => Place::Branch(name.clone()),
        Target::Remote { remote, name } => {
            Place::Remote { remote: remote.clone(), name: name.clone() }
        }
        _ => return element,
    };
    let element = element.on_drag(DraggedBranch(place.clone()), |it, held, _, cx| {
        let branch = it.0.clone();
        cx.new(|_| Chip { branch, held })
    });
    let Place::Branch(into) = place.clone() else { return element };
    element
        .can_drop(move |dragged, _, _| {
            dragged.downcast_ref::<DraggedBranch>().is_some_and(|it| it.0 != place)
        })
        .drag_over::<DraggedBranch>(|style, _, _, cx| {
            let colors = colors(cx);
            style.bg(colors.selected).text_color(colors.text).border_color(colors.accent)
        })
        .on_drop(move |dragged: &DraggedBranch, window, cx| {
            let (from, at) = (dragged.0.clone(), window.mouse_position());
            ask(Request::Drop { from, into: into.clone(), at }, cx);
        })
}
