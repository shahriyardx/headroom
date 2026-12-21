//! Native GPUI artwork for the overview. Springs follow incoming measurements
//! and can reverse direction while the user is changing the selection.
use gpui::{
    Animation, AnimationExt, AnimationPhase, Div, FontWeight, PathBuilder, SpringAnimation,
    SpringConfig, Transformation, canvas, div, point, prelude::*, px, radians, rgb,
};
use std::{f32::consts::TAU, time::Duration};

use super::icons::icon;
use super::view::{DIM, TEXT, bytes, line};

pub(super) fn reveal(id: impl Into<gpui::ElementId>, content: Div) -> impl IntoElement {
    content.relative().with_animation(
        id,
        Animation::new(Duration::from_millis(220)).with_easing(gpui::ease_out_quint()),
        |d, t| d.top(px(9. * (1. - t))).opacity(t),
    )
}

pub(super) fn spinner() -> impl IntoElement {
    icon("refresh", TEXT).with_animation(
        "spin",
        Animation::new(Duration::from_millis(1150))
            .repeat_synced()
            .with_max_fps(30.),
        |svg, t| svg.with_transformation(Transformation::rotate(radians(TAU * t))),
    )
}

pub(super) fn fraction(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.
    } else {
        (part as f64 / total as f64).min(1.) as f32
    }
}

// Small arcs echo the scan dial without introducing a second progress gauge.
pub(super) fn contours() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            for i in 0..42 {
                let radius = 0.07 * w + 13. * i as f32;
                let mut path = PathBuilder::stroke(px(0.9));
                for j in 0..=56 {
                    let t = j as f32 / 56. * TAU * 0.25;
                    let pt = bounds.origin
                        + point(
                            px(w * 1.025 - radius * t.cos()),
                            px(h * 1.32 - radius * 0.53 * t.sin()),
                        );
                    if j == 0 {
                        path.move_to(pt)
                    } else {
                        path.line_to(pt)
                    }
                }
                if let Ok(path) = path.build() {
                    let opacity = 0.16 * (1. - radius / (w * 0.77)).max(0.);
                    window.paint_path(path, rgb(TEXT).alpha(opacity));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

pub(super) fn amount(safe: u64) -> impl IntoElement {
    // Interpolate the byte value before formatting to avoid jumps between units.
    line().h(px(52.)).gap_2().with_spring(
        "safe-bytes",
        SpringAnimation::new(SpringConfig::new(190., 28., 1.))
            .to(AnimationPhase(safe as f32))
            .from(AnimationPhase(0.))
            .with_epsilon((safe as f32 * 0.0001).max(1.)),
        move |d, t| {
            let text = bytes(if t.0 == safe as f32 {
                safe
            } else {
                t.0.max(0.) as u64
            });
            let (value, unit) = text.split_once(' ').unwrap();
            d.child(
                div()
                    .text_size(px(44.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(52.))
                    .child(value.to_string()),
            )
            .child(
                div()
                    .text_color(rgb(DIM))
                    .text_size(px(21.))
                    .mt(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(unit.to_string()),
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_empty_and_partial_scans() {
        assert_eq!(fraction(0, 0), 0.);
        assert_eq!(fraction(1, 4), 0.25);
        assert_eq!(fraction(12, 10), 1.);
    }
}
