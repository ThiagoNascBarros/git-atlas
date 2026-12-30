//! The lines and the dots beside the commits.

use gitatlas_core::vcs::git::{Edge, GraphRow};
use gpui_kit::{
    App, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled as _, Window, canvas, point, px,
    size,
};

use crate::theme::{colors, lane_color, ui_px};

pub const LANE: f32 = 16.;
const NODE: f32 = 10.;
const STROKE: f32 = 2.;

/// One row of the graph. Lines go straight down, and turn at the row of the commit they leave or
/// reach. A loose one is not in any branch: a stash, or what no commit has yet.
pub fn drawing(row: GraphRow, is_loose: bool, cx: &App) -> impl IntoElement + use<> {
    let measure = |value: f32| f32::from(ui_px(value, cx));
    let (lane, stroke) = (measure(LANE), measure(STROKE));
    let radius = measure(NODE) / 2.;
    let background = colors(cx).editor;
    let color_of = |edge: &Edge| match *edge {
        Edge::Past { color, .. } | Edge::In { color, .. } | Edge::Out { color, .. } => {
            lane_color(color, cx)
        }
    };
    let edges: Vec<_> = row.edges.iter().map(|edge| (*edge, color_of(edge))).collect();
    let (column, color) = (row.column, lane_color(row.color, cx));
    let paint = move |bounds: Bounds<Pixels>, window: &mut Window| {
        let height = f32::from(bounds.size.height);
        let at = |column: usize, y: f32| {
            bounds.origin + point(px((column as f32 + 0.5) * lane + stroke * 2.), px(y))
        };
        let middle = height / 2.;
        let mut line = |from: (usize, f32), to: (usize, f32), color: Hsla, dashed: bool| {
            let mut path = PathBuilder::stroke(px(stroke));
            if dashed {
                path = path.dash_array(&[px(stroke), px(stroke)]);
            }
            path.move_to(at(from.0, from.1));
            if from.0 == to.0 {
                path.line_to(at(to.0, to.1));
            } else {
                let half = (from.1 + to.1) / 2.;
                path.cubic_bezier_to(at(to.0, to.1), at(from.0, half), at(to.0, half));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        for (edge, color) in &edges {
            match *edge {
                Edge::Past { column, .. } => line((column, 0.), (column, height), *color, false),
                Edge::In { column: from, .. } => {
                    line((from, 0.), (column, middle), *color, false);
                }
                Edge::Out { column: to, .. } => {
                    line((column, middle), (to, height), *color, is_loose);
                }
            }
        }
        let corner = at(column, middle) - point(px(radius), px(radius));
        let node = Bounds::new(corner, size(px(radius * 2.), px(radius * 2.)));
        let node = match is_loose {
            // Only its outline, in pieces.
            true => gpui_kit::quad(
                node,
                px(radius),
                background,
                px(stroke),
                color,
                gpui_kit::BorderStyle::Dashed,
            ),
            false => gpui_kit::fill(node, color).corner_radii(px(radius)),
        };
        window.paint_quad(node);
    };
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(bounds, window)).size_full()
}
