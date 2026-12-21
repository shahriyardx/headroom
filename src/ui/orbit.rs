//! The full-window scan dial. The outer light shows liveness while the inner
//! arc advances only when the worker finishes a scan area.
use super::view::{TEXT, col, label, line};
use gpui::{
    Animation, AnimationExt, AnimationPhase, Div, FontWeight, PathBuilder, SpringAnimation,
    SpringConfig, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb,
};
use std::{f32::consts::TAU, time::Duration};

fn face(progress: f32, phase: Option<f32>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let center = bounds.center();
            let scale = f32::from(bounds.size.width) / 400.;
            let at = |turn: f32, radius: f32| {
                let (s, c) = (turn * TAU).sin_cos();
                center + point(px(s * radius * scale), px(-c * radius * scale))
            };
            let arc = |radius: f32, width: f32, start: f32, length: f32| {
                let mut p = PathBuilder::stroke(px(width * scale));
                let steps = (length * 300.).ceil().max(1.) as usize;
                p.move_to(at(start, radius));
                for i in 1..=steps {
                    p.line_to(at(start + length * i as f32 / steps as f32, radius));
                }
                p.build()
            };
            for (r, width, color) in [
                (185., 1., 0x303035),
                (129., 1., 0x36363b),
                (145., 13., 0x2b2b31),
            ] {
                if let Ok(path) = arc(r, width, 0., 1.) {
                    w.paint_path(path, rgb(color));
                }
            }
            for major in [false, true] {
                let mut path = PathBuilder::stroke(px(if major { 1.8 } else { 1. }));
                for i in 0..120 {
                    if (i % 10 == 0) != major {
                        continue;
                    }
                    let t = i as f32 / 120.;
                    path.move_to(at(t, 169.));
                    path.line_to(at(t, if major { 158. } else { 164. }));
                }
                if let Ok(path) = path.build() {
                    w.paint_path(path, rgb(if major { 0xbcbcc3 } else { 0x52525b }));
                }
            }
            if progress > 0. {
                for (width, opacity) in [(36., 0.025), (26., 0.045), (19., 0.08), (13., 1.)] {
                    if let Ok(path) = arc(145., width, 0., progress) {
                        w.paint_path(
                            path,
                            linear_gradient(
                                140.,
                                linear_color_stop(rgb(0xffffff).alpha(opacity), 0.),
                                linear_color_stop(rgb(0xaaaab4).alpha(opacity), 1.),
                            ),
                        );
                    }
                }
            }
            if let Some(phase) = phase {
                for i in 0..14 {
                    if let Ok(path) = arc(185., 2., phase - i as f32 * 0.009, 0.009) {
                        w.paint_path(path, rgb(TEXT).alpha(1. - i as f32 / 14.));
                    }
                }
                let mut spot = PathBuilder::stroke(px(3.));
                spot.move_to(at(progress, 155.));
                spot.line_to(at(progress, 169.));
                if let Ok(path) = spot.build() {
                    w.paint_path(path, rgb(0xffffff));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

pub(super) fn dial(
    size: f32,
    target: f32,
    result: Option<String>,
    caption: String,
) -> impl IntoElement {
    let busy = result.is_none();
    div()
        .size(px(size))
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .size(px(size * 0.74))
                .rounded_full()
                .bg(rgb(0x121214)),
        )
        .with_spring(
            "orbit-progress",
            SpringAnimation::new(SpringConfig::new(105., 21., 1.))
                .to(AnimationPhase(target))
                .from(AnimationPhase(0.))
                .with_epsilon(0.001),
            move |d, p| {
                let progress = p.0.clamp(0., 1.);
                let d = if busy {
                    d.child(
                        div().absolute().inset_0().with_animation(
                            "orbit-sweep",
                            Animation::new(Duration::from_millis(2400))
                                .repeat()
                                .with_max_fps(30.),
                            move |d, t| d.child(face(progress, Some(t))),
                        ),
                    )
                } else {
                    d.child(face(progress, None))
                };
                let value = result
                    .clone()
                    .unwrap_or_else(|| format!("{:.0}%", (progress * 100.).min(99.)));
                let font = (size * 0.17).min(size * 0.91 / value.len() as f32);
                let (number, unit) = value.split_once(' ').unwrap_or((&value, ""));
                let readout = line()
                    .child(
                        div()
                            .text_color(rgb(TEXT))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(font))
                            .line_height(px(font * 1.13))
                            .child(number.to_owned()),
                    )
                    .when(!unit.is_empty(), |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(TEXT))
                                .mt(px(font * 0.38))
                                .text_size(px(font * 0.44))
                                .line_height(px(font * 0.55))
                                .child(unit.to_owned()),
                        )
                    });
                d.child(
                    col()
                        .items_center()
                        .gap_2()
                        .child(
                            label(if busy { "SCANNING" } else { "SCAN COMPLETE" })
                                .text_color(rgb(TEXT))
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(readout)
                        .child(label(caption.clone()).text_size(px(14.))),
                )
            },
        )
}

pub(super) fn backdrop() -> Div {
    div().absolute().inset_0().overflow_hidden().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let center = bounds.center();
                let mut dots = PathBuilder::stroke(px(1.3));
                for x in -23..=23 {
                    for y in -20..=20 {
                        if x * x + y * y > 530 {
                            continue;
                        }
                        let pt = center + point(px(x as f32 * 16.), px(y as f32 * 16.));
                        dots.move_to(pt);
                        dots.line_to(pt + point(px(0.), px(1.3)));
                    }
                }
                if let Ok(path) = dots.build() {
                    w.paint_path(path, rgb(0x2b2b30));
                }
            },
        )
        .size_full(),
    )
}

// Disk usage has no known denominator. Only animate the sweep.
pub(super) fn measuring() -> impl IntoElement {
    div()
        .size(px(184.))
        .flex_none()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(super::icons::icon("map", TEXT).size(px(38.)))
        .with_animation(
            "map-sweep",
            Animation::new(Duration::from_millis(1900))
                .repeat()
                .with_max_fps(16.),
            |d, t| d.child(face(0., Some(t))),
        )
}
