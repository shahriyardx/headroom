#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod ui;
mod update;

use gpui::{
    App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px,
    size,
};
use gpui_component::{Root, Theme, ThemeMode};

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            cx.text_system()
                .add_fonts(vec![
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../assets/fonts/Geist-400.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../assets/fonts/Geist-500.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../assets/fonts/Geist-600.ttf").as_slice(),
                    ),
                ])
                .expect("embedded Geist fonts");
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            let bounds = Bounds::centered(None, size(px(1120.), px(740.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(600.))),
                app_id: Some("headroom".into()),
                titlebar: Some(TitlebarOptions {
                    title: Some("Headroom".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: cfg!(target_os = "macos")
                        .then(|| point(px(18.), px(19.))),
                }),
                ..Default::default()
            };
            let opening = cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| ui::Headroom::new(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(e) = opening.await {
                    eprintln!("Unable to open Headroom: {e:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}
