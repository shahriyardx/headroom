use gpui::{Svg, prelude::*, px, rgb, svg};
pub fn icon(name: &str, color: u32) -> Svg {
    let path = match name {
        "checklist" => r#"<path d="m3 6 2 2 4-4M12 6h9M3 13l2 2 4-4m3 2h9M4 20h17"/>"#,
        "up" => r#"<path d="M12 20V4m-7 7 7-7 7 7"/>"#,
        "home" => r#"<path d="M3 10l9-8 9 8v11h-6v-7H9v7H3z"/>"#,
        "terminal" => {
            r#"<rect x="2" y="4" width="20" height="16" rx="3"/><path d="m6 9 3 3-3 3m6 0h5"/>"#
        }

        "shield" => r#"<path d="M12 2 3 6v5q0 7 9 11 9-4 9-11V6zM8 12l3 3 5-6"/>"#,
        "spark" => {
            r#"<path d="M10 4Q11 13 19 13Q11 14 10 22Q9 14 1 13Q9 12 10 4Z"/><path d="M19 2v6m-3-3h6"/>"#
        }
        "drive" => {
            r#"<rect x="2" y="12" width="20" height="8" rx="2.5"/><path d="M2 14l3-9q.4-1 2-1h10q1.6 0 2 1l3 9M6 16h.1M10 16h.1"/>"#
        }
        "arrow" => r#"<path d="M4 12h16m-6-6 6 6-6 6"/>"#,
        "chev-down" => r#"<path d="m6 9 6 6 6-6"/>"#,
        "layers" => r#"<path d="m2 7 10-5 10 5-10 5ZM2 12l10 5 10-5M2 17l10 5 10-5"/>"#,
        "gauge" => r#"<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>"#,
        "globe" => {
            r#"<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>"#
        }
        "pkg" => {
            r#"<path d="m7.5 4.27 9 5.15"/><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/>"#
        }
        "log" => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M16 13H8"/><path d="M16 17H8"/><path d="M10 9H8"/>"#
        }
        "download" => {
            r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/><path d="M12 15V3"/>"#
        }
        "trash" => {
            r#"<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>"#
        }
        "folder" => {
            r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
        }
        "box" => {
            r#"<path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/>"#
        }
        "wrench" => {
            r#"<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>"#
        }
        "file" => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>"#
        }
        "refresh" => {
            r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#
        }
        "chev" => r#"<path d="m9 18 6-6-6-6"/>"#,
        "phone" => r#"<rect width="14" height="20" x="5" y="2" rx="2"/><path d="M12 18h.01"/>"#,
        "ghost" => {
            r#"<path d="M9 10h.01"/><path d="M15 10h.01"/><path d="M12 2a8 8 0 0 0-8 8v12l3-3 2.5 2.5L12 19l2.5 2.5L17 19l3 3V10a8 8 0 0 0-8-8z"/>"#
        }
        "copy" => {
            r#"<rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#
        }
        "power" => r#"<path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.77.04"/>"#,
        "map" => {
            r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 12h9"/><path d="M12 3v18"/><path d="M12 16h9"/>"#
        }
        "ext" => {
            r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
        }
        "search" => r#"<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>"#,
        "check" => r#"<path d="M20 6 9 17l-5-5"/>"#,
        "alert" => r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#,
        "lock" => {
            r#"<rect width="18" height="11" x="3" y="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>"#
        }
        "grid" => {
            r#"<rect width="7" height="7" x="3" y="3" rx="1.5"/><rect width="7" height="7" x="14" y="3" rx="1.5"/><rect width="7" height="7" x="3" y="14" rx="1.5"/><rect width="7" height="7" x="14" y="14" rx="1.5"/>"#
        }
        _ => unreachable!("unknown icon {name}"),
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" stroke="black" fill="none" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"#
    );
    svg()
        .data(data.as_bytes())
        .size(px(16.))
        .flex_none()
        .text_color(rgb(color))
}

/// An open tray and a file, with a category-specific glyph stamped on it.
pub fn empty_art(glyph: &str) -> gpui::Div {
    let art = r##"<svg width="244" height="146" viewBox="0 0 244 146" xmlns="http://www.w3.org/2000/svg">
    <defs><linearGradient id="paper" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#37373e"/><stop offset="1" stop-color="#17171a"/></linearGradient>
    <linearGradient id="tray" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#29292e"/><stop offset="1" stop-color="#141416"/></linearGradient></defs>
    <g fill="none" stroke="#28282d"><ellipse cx="122" cy="111" rx="105" ry="21"/><ellipse cx="122" cy="111" rx="83" ry="15"/>
    <path stroke="#58585e" d="M39 58h10m-5-5v10m152-24h10m-5-5v10M59 31h6m-3-3v6m123 32h6m-3-3v6"/></g>
    <path fill="#161618" stroke="#47474e" d="M65 89l13-28q2-5 8-5h72q6 0 8 5l13 28z"/>
    <rect x="86" y="23" width="68" height="86" rx="9" fill="#1e1e23" stroke="#54545a" transform="rotate(-12 120 66)"/>
    <rect x="88" y="20" width="68" height="86" rx="9" fill="url(#paper)" stroke="#77777e"/>
    <path d="M104 70h36m-36 6h24" stroke="#626269" stroke-width="2" stroke-linecap="round"/>
    <path d="M65 87h35q4 0 6 5l2 4q1 3 6 3h16q5 0 6-3l2-4q2-5 6-5h35v22q0 10-10 10H75q-10 0-10-10z" fill="url(#tray)" stroke="#65656d"/>
    </svg>"##;
    gpui::div()
        .w(px(244.))
        .h(px(146.))
        .relative()
        .child(
            gpui::img(std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Svg,
                art.as_bytes().to_vec(),
            )))
            .size_full(),
        )
        .child(
            icon(glyph, 0xededef)
                .absolute()
                .left(px(109.))
                .top(px(33.))
                .size(px(26.)),
        )
}
