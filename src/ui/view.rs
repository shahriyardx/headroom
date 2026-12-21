use super::*;
use super::{
    icons::icon,
    selection::{pickable, quick_pick},
};
use gpui::{
    Animation, AnimationExt, Div, ElementId, FontWeight, KeyDownEvent, Stateful, div,
    linear_color_stop, linear_gradient, px, relative, rgb, rgba,
};
use gpui_component::{input::Input, scroll::ScrollableElement};
use headroom_lib::model::{Action, Risk};
use instruments::{fraction, reveal as enter};
use std::collections::BTreeMap;

pub(super) const BG: u32 = 0x0c0c0e;
const SIDE: u32 = 0x0f0f11;
const PANEL: u32 = 0x151518;
const LINE: u32 = 0x242428;
const EDGE: u32 = 0x2c2c32;
const HOVER: u32 = 0x1d1d21;
pub(super) const TEXT: u32 = 0xededef;
const SUB: u32 = 0xb4b4bc;
pub(super) const DIM: u32 = 0x909099;
const SAFE: u32 = 0x4cc38a;
const AMBER: u32 = 0xe9ad49;
const RED: u32 = 0xf47c7c;
const TRASH: &str = if cfg!(windows) {
    "Recycle Bin"
} else {
    "Trash"
};

type Page = (&'static str, &'static str, &'static str, &'static str);
const PAGES: &[Page] = &[
    ("overview", "Overview", "gauge", ""),
    ("projects", "Projects", "folder", "Developer"),
    ("docker", "Docker", "box", "Developer"),
    ("toolchains", "Toolchains", "wrench", "Developer"),
    ("app_caches", "App caches", "globe", "System"),
    (
        "logs",
        if cfg!(windows) {
            "Crash reports"
        } else {
            "Logs"
        },
        "log",
        "System",
    ),
    ("trash", TRASH, "trash", "System"),
    (
        "packages",
        if cfg!(windows) {
            "System files"
        } else {
            "Packages"
        },
        "pkg",
        "System",
    ),
    #[cfg(target_os = "macos")]
    ("iphone", "iPhone backups", "phone", "System"),
    ("apps", "Uninstaller", "grid", "Apps"),
    ("leftovers", "Leftovers", "ghost", "Apps"),
    ("startup", "Startup", "power", "Apps"),
    ("large_files", "Large files", "file", "Files"),
    ("duplicates", "Duplicates", "copy", "Files"),
    ("downloads", "Old downloads", "download", "Files"),
    ("diskmap", "Disk map", "map", "Files"),
];
fn page(key: &str) -> Page {
    PAGES
        .iter()
        .find(|p| p.0 == key)
        .copied()
        .unwrap_or(PAGES[0])
}
fn group_name(g: &str) -> String {
    match g {
        "idle_projects" => "Idle project folders",
        "active_projects" => "Active project folders",
        "turbo" => "Turbo build caches",
        "toolchains" => "Developer caches",
        "docker_images" => "Unused Docker images",
        "docker_build" => "Docker build cache",
        "docker_volumes" => "Docker volumes",
        "iphone_backups" => "iPhone backups",
        "snap_old" => "Old Snap versions",
        "flatpak_unused" => "Unused Flatpak runtimes",
        "temp" => "Temporary files",
        "win_update" => "Windows Update downloads",
        "error_reports" => "Error reports",
        other => {
            return PAGES
                .iter()
                .find(|p| p.0 == other)
                .map(|p| p.1.into())
                .unwrap_or_else(|| other.replace('_', " "));
        }
    }
    .into()
}
pub(super) fn bytes(n: u64) -> String {
    let f = n as f64;
    match n {
        1_000_000_000_000.. => format!("{:.1} TB", f / 1e12),
        1_000_000_000.. => format!("{:.1} GB", f / 1e9),
        1_000_000.. => format!("{:.0} MB", f / 1e6),
        1000.. => format!("{:.0} KB", f / 1e3),
        _ => format!("{n} B"),
    }
}
fn quantity(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn app_icon(i: &Item) -> Div {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use gpui::{Image, ImageFormat, img};
    let tile = line()
        .size(px(32.))
        .rounded_md()
        .bg(rgb(LINE))
        .justify_center();
    if let Some((mime, data)) = i.icon.as_deref().and_then(|s| s.split_once(','))
        && let Ok(data) = STANDARD.decode(data)
    {
        let format = if mime.contains("svg") {
            ImageFormat::Svg
        } else {
            ImageFormat::Png
        };
        return tile.child(img(std::sync::Arc::new(Image::from_bytes(format, data))).size(px(26.)));
    }
    tile.child(i.name.chars().take(1).collect::<String>())
}

pub(super) fn line() -> Div {
    div().flex().items_center().gap_2().flex_none()
}
pub(super) fn col() -> Div {
    div().flex().flex_col().min_w_0()
}
fn fill() -> Div {
    div().flex_1().min_w_0()
}
pub(super) fn label(s: impl Into<String>) -> Div {
    div()
        .text_color(rgb(DIM))
        .text_size(px(12.5))
        .child(s.into())
}
fn title(s: impl Into<String>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(s.into())
}
fn pill(r: Risk) -> Div {
    let (name, fg, bg) = match r {
        Risk::Safe => ("Safe", SAFE, 0x12231c),
        Risk::Review => ("Review", AMBER, 0x2b2216),
        Risk::Careful => ("Careful", RED, 0x301a1c),
    };
    line()
        .rounded_full()
        .gap_1p5()
        .px_2()
        .py_0p5()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .child(dot(fg))
        .child(name)
}
fn dot(color: u32) -> Div {
    div().size(px(5.)).rounded_full().bg(rgb(color)).flex_none()
}

fn tile(key: &str, glyph: &str) -> Div {
    let symbol = if key == "turbo" { "layers" } else { glyph };
    line()
        .size(px(32.))
        .rounded(px(8.))
        .justify_center()
        .bg(rgb(0x1d1d20))
        .border_1()
        .border_color(rgb(EDGE))
        .child(icon(symbol, SUB).size(px(17.)))
}

fn grouped_count(n: u64) -> String {
    let value = n.to_string();
    let mut result = String::new();
    for (i, digit) in value.chars().enumerate() {
        if i > 0 && (value.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    result
}

fn interactive(
    id: impl Into<ElementId>,
    cx: &Cx,
    run: impl Fn(&mut Headroom, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    line()
        .id(id)
        .cursor_pointer()
        .rounded_md()
        .active(|d| d.opacity(0.85))
        .on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            run(s, w, cx);
            cx.notify();
        }))
}
fn click(
    id: impl Into<ElementId>,
    cx: &Cx,
    run: impl Fn(&mut Headroom, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    interactive(id, cx, run).hover(|d| d.bg(rgb(HOVER)).text_color(rgb(TEXT)))
}
// Let the parent paint a single highlight, including the independent checkbox target.
fn result_row() -> Div {
    line().group("result").gap_0()
}

fn row_arrow(open: bool) -> gpui::Svg {
    icon(if open { "chev-down" } else { "chev" }, DIM)
        .size(px(15.))
        .group_hover("result", |d| d.text_color(rgb(TEXT)))
}

fn button(
    id: impl Into<ElementId>,
    text: impl Into<String>,
    cx: &Cx,
    run: impl Fn(&mut Headroom, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    click(id, cx, run)
        .border_1()
        .rounded(px(9.))
        .bg(rgb(PANEL))
        .border_color(rgb(EDGE))
        .px_3()
        .h(px(34.))
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(13.))
        .child(text.into())
}
fn primary(
    id: &'static str,
    text: impl Into<String>,
    cx: &Cx,
    run: impl Fn(&mut Headroom, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    let destructive = id == "confirm";
    let tint = if destructive { RED } else { TEXT };
    interactive(id, cx, run)
        .h(px(38.))
        .px_4()
        .rounded(px(9.))
        .bg(rgb(tint))
        .text_color(rgb(BG))
        .hover(move |d| d.bg(rgb(tint).blend(rgb(BG).alpha(0.11))))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.5))
        .child(text.into())
}
fn check(count: usize, total: usize) -> Div {
    line()
        .size(px(17.))
        .rounded(px(5.))
        .justify_center()
        .border_1()
        .border_color(rgb(if count > 0 { TEXT } else { 0x56565e }))
        .when(count > 0, |d| {
            d.bg(rgb(TEXT)).when_else(
                count == total,
                |d| {
                    d.child(icon("check", BG).size(px(14.)).with_animation(
                        "tick",
                        Animation::new(Duration::from_millis(160)),
                        |svg, t| svg.size(px(14. * (1. - (1. - t).powi(3)))),
                    ))
                },
                |d| d.child(div().w(px(8.)).h(px(2.)).bg(rgb(BG))),
            )
        })
}
fn meter(used: u64, selected: u64, total: u64) -> Div {
    let ratio = |n: u64| relative((n as f32 / total.max(1) as f32).min(1.));
    div()
        .flex()
        .w_full()
        .h(px(9.))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(LINE))
        .child(
            div()
                .bg(rgb(0x505057))
                .w(ratio(used.saturating_sub(selected)))
                .h_full(),
        )
        .child(div().bg(rgb(TEXT)).w(ratio(selected.min(used))).h_full())
}
fn footer() -> Div {
    line()
        .px_6()
        .gap_3()
        .bg(rgb(SIDE))
        .h(px(70.))
        .border_t_1()
        .border_color(rgb(LINE))
}
fn reveal(path: &str, cx: &Cx) -> Stateful<Div> {
    let path = PathBuf::from(path);
    button("reveal", "Show in folder", cx, move |_, _, cx| {
        cx.reveal_path(&path)
    })
    .child(icon("ext", SUB).size(px(14.)))
}

// Every list on every page sits in the same bordered panel with row dividers.
fn panel() -> Div {
    col()
        .flex_none()
        .overflow_hidden()
        .bg(rgb(0x111113))
        .rounded(px(13.))
        .border_1()
        .border_color(rgb(LINE))
}
// A panel row. The panel does not clip to its rounded corners, so the first
// and last rows round their own hover background.
fn panel_row(row: Div, idx: usize, count: usize) -> Div {
    row.when(idx == 0, |d| d.rounded_t(px(12.)))
        .when(idx + 1 == count, |d| d.rounded_b(px(12.)))
        .when(idx > 0, |d| d.border_t_1().border_color(rgb(LINE)))
}
fn item_frame(open: bool, idx: usize, count: usize) -> Div {
    panel_row(col().flex_none(), idx, count).when_else(
        open,
        |d| d.bg(rgb(PANEL)),
        |d| d.hover(|d| d.bg(rgb(HOVER))),
    )
}
// The large summary card at the top of a page.
fn hero(height: f32) -> Div {
    line()
        .relative()
        .rounded(px(14.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(EDGE))
        .bg(linear_gradient(
            100.,
            linear_color_stop(rgb(PANEL), 0.),
            linear_color_stop(rgb(0x1b1b1f), 1.),
        ))
        .h(px(height))
        .px_6()
        .child(instruments::contours())
}
// One segmented control for every page filter.
fn tabs(
    current: &str,
    options: impl IntoIterator<Item = (&'static str, Option<usize>)>,
    cx: &Cx,
) -> Div {
    line()
        .gap_0p5()
        .p(px(3.))
        .rounded(px(9.))
        .border_1()
        .border_color(rgb(EDGE))
        .children(options.into_iter().map(|(name, count)| {
            let active = current == name;
            interactive(name, cx, move |s, _, _| {
                s.filter = name;
                s.limit = 80;
                s.expanded = None;
            })
            .px_2p5()
            .h(px(26.))
            .rounded(px(6.))
            .gap_1p5()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .when_else(
                active,
                |d| d.bg(rgb(LINE)).text_color(rgb(TEXT)),
                |d| d.text_color(rgb(DIM)).hover(|d| d.text_color(rgb(TEXT))),
            )
            .child(name)
            .when_some(count, |d, n| {
                d.child(label(n.to_string()).text_size(px(12.)))
            })
        }))
}
// A warning strip, used for scan errors and operation notices.
fn banner(color: u32, bg: u32) -> Div {
    line()
        .mx_6()
        .mb_3()
        .px_3()
        .py_2()
        .gap_2p5()
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(color).alpha(0.25))
        .bg(rgb(bg))
}
fn empty(glyph: &str, headline: impl Into<String>, reason: impl Into<String>) -> Div {
    col()
        .w_full()
        .items_center()
        .justify_center()
        .flex_1()
        .min_h(px(330.))
        .pb_8()
        .child(icons::empty_art(glyph))
        .child(title(headline).text_size(px(21.)).line_height(px(30.)))
        .child(
            label(reason)
                .text_size(px(14.))
                .line_height(px(21.))
                .text_center()
                .max_w(px(400.))
                .mt_2()
                .mb_5(),
        )
}

fn percent(fraction: f32) -> String {
    if fraction > 0. && fraction < 0.01 {
        "<1%".into()
    } else {
        format!("{:.0}%", fraction * 100.)
    }
}

fn breadcrumbs(path: &Path, home: &Path, wide: bool, cx: &Cx) -> Div {
    let mut trail = line().gap_1().h(px(38.));
    if path != home
        && let Some(parent) = path.parent().filter(|p| p.starts_with(home))
    {
        let parent = parent.to_owned();
        trail = trail.child(
            click("parent-folder", cx, move |s, _, cx| {
                s.open_folder(parent.clone(), None, cx)
            })
            .size(px(32.))
            .justify_center()
            .border_1()
            .border_color(rgb(EDGE))
            .mr_1()
            .child(icon("up", TEXT)),
        );
    }
    let mut chain = path
        .ancestors()
        .take_while(|p| p.starts_with(home))
        .collect::<Vec<_>>();
    chain.reverse();
    let skip = chain.len().saturating_sub(if wide { 5 } else { 3 });
    for (i, part) in chain.into_iter().enumerate() {
        if i > 0 && i <= skip {
            if i == 1 {
                trail = trail.child(icon("chev", DIM)).child(label("…"));
            }
            continue;
        }
        if i > 0 {
            trail = trail.child(icon("chev", DIM).size(px(14.)));
        }
        let name = if i == 0 {
            "Home".to_owned()
        } else {
            part.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let here = part == path;
        let target = part.to_owned();
        let crumb = line().when(i == 0, |d| d.child(icon("home", SUB))).child(
            div()
                .max_w(px(if wide { 122. } else { 136. }))
                .truncate()
                .child(name),
        );
        trail = if here {
            trail.child(crumb.px_2().font_weight(FontWeight::SEMIBOLD))
        } else {
            trail.child(
                click(("crumb", i), cx, move |s, _, cx| {
                    s.open_folder(target.clone(), None, cx)
                })
                .px_2()
                .py_1p5()
                .text_color(rgb(SUB))
                .child(crumb),
            )
        };
    }
    let reveal = path.to_owned();
    trail.child(fill()).child(
        click("open-folder", cx, move |_, _, cx| cx.reveal_path(&reveal))
            .size(px(32.))
            .justify_center()
            .child(icon("ext", SUB)),
    )
}

impl Headroom {
    fn show_results(&mut self, window: &mut Window, cx: &mut Cx) {
        if self.results_ready {
            self.results_ready = false;
            self.navigate("overview", window, cx);
            cx.notify();
        }
    }

    fn scan_view(&self, height: f32, cx: &Cx) -> Div {
        let areas = PAGES
            .iter()
            .filter(|p| !matches!(p.0, "overview" | "startup" | "diskmap"));
        let done = areas
            .clone()
            .filter(|p| self.finished.contains(p.0))
            .count();
        let count = areas.count();
        let ready = self.results_ready;
        let progress = if ready {
            1.
        } else {
            fraction(done as u64, count as u64).min(0.99)
        };
        let size = (height * 0.59).clamp(330., 480.);
        let safe = ready.then(|| {
            bytes(
                self.selected
                    .chosen(&self.items, "overview")
                    .iter()
                    .map(|(_, item)| item.size)
                    .sum(),
            )
        });
        let status = if ready {
            "Safe to clean".into()
        } else {
            format!("{done} of {count} areas")
        };
        let detail = if ready {
            if self.errors.is_empty() {
                "Review your selection before cleaning.".to_owned()
            } else {
                format!(
                    "{} during scanning. See results for details.",
                    quantity(self.errors.len(), "issue")
                )
            }
        } else if self.path.is_empty() {
            "Checking folders and caches…".to_string()
        } else {
            self.path.clone()
        };
        col()
            .size_full()
            .relative()
            .bg(rgb(BG))
            .child(orbit::backdrop())
            .child(
                line()
                    .h(px(68.))
                    .px_6()
                    .when(cfg!(target_os = "macos"), |d| d.pl(px(85.)))
                    .child(icon("layers", TEXT).size(px(25.)))
                    .child(title("Headroom").text_size(px(18.)))
                    .child(fill())
                    .child(dot(if ready { TEXT } else { SUB }))
                    .child(label(format!(
                        "{} files checked",
                        grouped_count(self.files)
                    ))),
            )
            .child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .pb_8()
                    .gap_3()
                    .child(orbit::dial(size, progress, safe, status))
                    .child(
                        label(detail)
                            .max_w(px(640.))
                            .text_size(px(14.))
                            .text_color(rgb(SUB))
                            .truncate(),
                    )
                    .child(line().h(px(62.)).when(ready, |d| {
                        d.child(enter(
                            "show-results",
                            line().child(
                                primary("view-results", "View results", cx, Self::show_results)
                                    .h(px(46.))
                                    .gap_5()
                                    .px_6()
                                    .text_size(px(15.))
                                    .child(icon("arrow", BG)),
                            ),
                        ))
                    })),
            )
    }

    fn keys(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let k = &event.keystroke;
        if self.results_ready || self.activity == Some("Scanning") {
            if k.key == "enter" && !event.is_held && k.modifiers == Default::default() {
                self.show_results(w, cx);
            }
            return;
        }
        if k.key == "escape" {
            if self.confirm.take().is_none() {
                self.expanded = None;
                self.focus.focus(w, cx);
            }
            cx.notify();
            return;
        }
        if self.confirm.is_some()
            || k.modifiers.control
            || k.modifiers.platform
            || k.modifiers.alt
            || !self.focus.is_focused(w)
        {
            return;
        }
        if self.page == "diskmap"
            && k.key == "backspace"
            && let Some(folder) = &self.folder
            && folder.path != util::home()
            && let Some(parent) = folder.path.parent()
        {
            self.open_folder(parent.to_owned(), None, cx);
            return;
        }
        let idx = PAGES.iter().position(|p| p.0 == self.page).unwrap_or(0);
        let next = match k.key.as_str() {
            "up" => idx.saturating_sub(1),
            "down" => idx + 1,
            digit => match digit.parse::<usize>() {
                Ok(v @ 1..=9) => v - 1,
                _ => return,
            },
        };
        if let Some(p) = PAGES.get(next) {
            self.navigate(p.0, w, cx);
            cx.notify();
        }
    }

    fn sidebar(&self, height: f32, cx: &Cx) -> Div {
        let available = height - if self.release.is_some() { 50. } else { 0. };
        let section_gap = if available > 810. {
            19.
        } else if available < 745. {
            6.
        } else {
            10.
        };
        // Reserve space for branding, disk usage and the four section headings.
        let row_height =
            ((available - 260. - 4. * section_gap) / PAGES.len() as f32).clamp(27., 39.);
        let mut menu = col()
            .flex_1()
            .min_h_0()
            .px_3()
            .overflow_y_scrollbar()
            .id("navigation");
        let mut last = "";
        for &(key, name, glyph, section) in PAGES {
            if section != last {
                menu = menu.child(
                    label(section.to_uppercase())
                        .pl_2()
                        .mt(px(section_gap))
                        .mb_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(DIM))
                        .text_size(px(10.5)),
                );
                last = section;
            }
            let active = self.page == key;
            let available = self.activity.is_none()
                || self.activity == Some("Cleaning") && !matches!(key, "startup" | "diskmap");
            let items = self.items.iter().filter(|i| i.area == key);
            let text = match key {
                "overview" | "diskmap" | "startup" => String::new(),
                "apps" => {
                    let n = items.count();
                    if n == 0 { String::new() } else { n.to_string() }
                }
                _ => {
                    let n = items.map(|i| i.size).sum();
                    if n == 0 { String::new() } else { bytes(n) }
                }
            };
            let color = if active { TEXT } else { SUB };
            let entry = interactive(key, cx, move |s, w, cx| s.navigate(key, w, cx))
                .when(!active && available, |d| {
                    d.hover(|d| d.bg(rgb(HOVER)).text_color(rgb(TEXT)))
                })
                .px_2()
                .gap_2p5()
                .rounded(px(8.))
                .h(px(row_height))
                .text_size(px(13.5))
                .text_color(rgb(color))
                .font_weight(FontWeight::MEDIUM)
                .when(active, |d| d.bg(rgb(LINE)))
                .when(!available, |d| d.opacity(0.52))
                .child(icon(glyph, if active { TEXT } else { DIM }).size(px(17.)))
                .child(name)
                .child(fill())
                .child(label(text).text_size(px(11.5)).text_color(rgb(if active {
                    TEXT
                } else {
                    DIM
                })));
            menu = menu.child(entry);
        }
        let disk = &self.disk;
        col()
            .w(px(234.))
            .flex_none()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(
                line()
                    .h(px(68.))
                    .px_5()
                    .gap_2p5()
                    .when(cfg!(target_os = "macos"), |d| d.pl(px(85.)))
                    .child(icon("layers", TEXT).size(px(24.)))
                    .child(title("Headroom").text_size(px(17.))),
            )
            .child(menu)
            .when_some(self.release.as_ref(), |d, r| {
                d.child(
                    button(
                        "update",
                        format!("Update to {}", r.version),
                        cx,
                        |s, _, cx| {
                            if let Some(r) = s.release.clone() {
                                if r.manual {
                                    cx.open_url(update::RELEASES);
                                } else {
                                    s.work("Installing update", cx, move |_| {
                                        r.install()
                                            .map(|_| Message::Updated)
                                            .map_err(|e| e.to_string())
                                    });
                                }
                            }
                        },
                    )
                    .m_2(),
                )
            })
            .when(disk.total > 0, |d| {
                d.child(
                    col()
                        .flex_none()
                        .mx_4()
                        .my_3()
                        .gap_1p5()
                        .child(
                            line()
                                .child(icon("drive", SUB))
                                .child(title("Storage").text_size(px(13.)))
                                .child(fill())
                                .child(label(format!(
                                    "{:.0}% used",
                                    fraction(disk.used, disk.total) * 100.
                                ))),
                        )
                        .child(
                            div()
                                .h(px(6.))
                                .rounded_full()
                                .bg(rgb(EDGE))
                                .overflow_hidden()
                                .child(
                                    div().h_full().rounded_full().bg(rgb(TEXT)).with_animation(
                                        "disk-fill",
                                        Animation::new(Duration::from_millis(720))
                                            .with_easing(gpui::ease_out_quint()),
                                        {
                                            let part = fraction(disk.used, disk.total);
                                            move |d, t| d.w(relative(part * t))
                                        },
                                    ),
                                ),
                        )
                        .child(
                            label(format!(
                                "{} free of {}",
                                bytes(disk.free),
                                bytes(disk.total)
                            ))
                            .text_size(px(12.)),
                        ),
                )
            })
    }

    fn header(&self, cx: &Cx) -> Div {
        let (_, name, _, section) = page(self.page);
        line()
            .h(px(68.))
            .px_6()
            .gap_3()
            .when(!section.is_empty(), |d| {
                d.child(label(section).text_size(px(15.)))
                    .child(icon("chev", DIM).size(px(14.)))
            })
            .child(title(name).text_size(px(21.)).line_height(px(30.)))
            .child(fill())
            .when_some(
                self.activity
                    .filter(|_| self.cleanup.is_none() && self.measuring_path.is_none()),
                |d, job| {
                    d.child(instruments::spinner())
                        .child(label(format!("{job}…")))
                },
            )
            .when(self.activity.is_none(), |d| {
                let d = d.when(self.page == "overview" && self.files > 0, |d| {
                    d.child(
                        line()
                            .child(icon("check", SUB).size(px(15.)))
                            .child(label(format!(
                                "{} files scanned",
                                grouped_count(self.files)
                            )))
                            .mr_1(),
                    )
                });
                d.when(self.page == "docker", |d| {
                    d.child(button("docker-retry", "Rescan Docker", cx, |s, _, cx| {
                        s.work("Checking Docker", cx, |_| {
                            Ok(Message::Docker(scan::rescan_docker()))
                        })
                    }))
                })
                .when(self.page == "diskmap", |d| {
                    d.child(button("measure", "Measure again", cx, |s, _, cx| {
                        s.folder = None;
                        s.open_folder(util::home(), None, cx);
                    }))
                })
                .when(self.page == "startup", |d| {
                    d.child(button("reload", "Refresh", cx, |s, _, cx| {
                        s.load_startup(None, cx)
                    }))
                })
                .child(
                    button("rescan", "Rescan", cx, |s, w, cx| {
                        s.navigate("overview", w, cx);
                        s.scan(cx);
                    })
                    .child(icon("refresh", SUB).size(px(14.))),
                )
            })
    }

    fn overview(&self, roomy: bool, cx: &Cx) -> Div {
        let mut groups: BTreeMap<&'static str, Vec<&Item>> = BTreeMap::new();
        let (mut safe, mut review) = (0, 0);
        for l in self
            .items
            .iter()
            .filter(|i| in_scope(i.area, "overview"))
            .flat_map(leaves)
        {
            groups.entry(l.group).or_default().push(l);
            if l.selected {
                safe += l.size;
            } else {
                review += l.size;
            }
        }
        let hero = hero(if roomy { 154. } else { 136. }).child(
            col()
                .gap_1()
                .child(
                    line()
                        .text_color(rgb(TEXT))
                        .font_weight(FontWeight::MEDIUM)
                        .child(icon("shield", TEXT).size(px(17.)))
                        .child("Safe to clean"),
                )
                .child(instruments::amount(safe))
                .child(
                    label(format!(
                        "{} to review   ·   {} found",
                        bytes(review),
                        bytes(safe + review)
                    ))
                    .text_color(rgb(SUB))
                    .text_size(px(13.)),
                ),
        );
        let mut content = col().px_6().pb_5().flex_none().child(hero);
        let mut groups = groups
            .into_iter()
            .map(|(g, items)| {
                let risk = items
                    .iter()
                    .map(|l| l.risk)
                    .max_by_key(|r| *r as u8)
                    .unwrap();
                let total = items.iter().map(|l| l.size).sum::<u64>();
                (g, items, risk, total)
            })
            .collect::<Vec<_>>();
        groups.sort_by_key(|g| std::cmp::Reverse(g.3));
        for (recommended, heading) in [(true, "Recommended"), (false, "Review before cleaning")] {
            let rows = groups
                .iter()
                .filter(|(_, parts, _, _)| parts.iter().all(|l| l.selected) == recommended);
            let count = rows.clone().count();
            if count == 0 {
                continue;
            }
            let size = rows.clone().map(|g| g.3).sum();
            content = content.child(
                line()
                    .mt(px(if roomy { 28. } else { 19. }))
                    .mb_2p5()
                    .child(title(heading).text_size(px(15.)).line_height(px(22.)))
                    .child(fill())
                    .child(label(bytes(size)).font_weight(FontWeight::MEDIUM)),
            );
            let mut panel = panel();
            for (idx, &(group, ref parts, risk, total)) in rows.enumerate() {
                let picked = parts.iter().filter(|l| self.selected.has(l)).count();
                let (key, _, glyph, _) = page(parts[0].area);
                let note = match group {
                    "turbo" => "Turborepo rebuilds these on the next build".into(),
                    "idle_projects" => format!(
                        "{} unchanged for at least 14 days",
                        quantity(parts.len(), "folder")
                    ),
                    "active_projects" => "Recent changes or work in progress".into(),
                    "docker_images" => "Images that no container uses".into(),
                    "docker_build" => "Rebuilt on the next Docker build".into(),
                    "docker_volumes" => "Unused volumes may contain database files".into(),
                    "downloads" => "Downloads untouched for at least 90 days".into(),
                    "toolchains" | "app_caches" | "leftovers" => parts
                        .iter()
                        .take(5)
                        .map(|l| l.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    _ => parts[0]
                        .meta
                        .clone()
                        .unwrap_or_else(|| parts[0].name.clone()),
                };
                let row = panel_row(result_row(), idx, count)
                    .hover(|d| d.bg(rgb(HOVER)))
                    .h(px(if roomy { 64. } else { 58. }))
                    .child(
                        interactive((group, 0usize), cx, move |s, _, _| {
                            s.selected.toggle_group(&s.items, group)
                        })
                        .h_full()
                        .pl_4()
                        .pr_3()
                        .child(check(picked, parts.len())),
                    )
                    .child(
                        interactive(group, cx, move |s, w, cx| s.navigate(key, w, cx))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pl_1()
                            .pr_4()
                            .gap_3()
                            .child(tile(group, glyph))
                            .child(
                                col()
                                    .flex_1()
                                    .child(
                                        title(group_name(group))
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate(),
                                    )
                                    .child(label(note).truncate()),
                            )
                            .child(pill(risk))
                            .child(
                                div()
                                    .w(px(85.))
                                    .text_right()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(bytes(total)),
                            )
                            .child(row_arrow(false)),
                    );
                panel = panel.child(row);
            }
            content = content.child(panel);
        }
        if groups.is_empty() {
            content = content.child(empty(
                "check",
                "No cleanup suggestions",
                "You can still explore your files in the disk map.",
            ));
        }
        content
    }

    fn filters(&self, cx: &Cx) -> Div {
        let options: &[&'static str] = match self.page {
            "projects" => &["All", "Idle 14d+", "Active"],
            "apps" if cfg!(target_os = "linux") => {
                &["All", "Packages", "AppImages", "Web apps", "Games"]
            }
            _ => &[],
        };
        line()
            .px_6()
            .pb_3()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .max_w(px(310.))
                    .min_w_0()
                    .child(Input::new(&self.search).prefix(icon("search", DIM).size(px(15.)))),
            )
            .when(!options.is_empty(), |d| {
                d.child(tabs(self.filter, options.iter().map(|&o| (o, None)), cx))
            })
    }

    fn matches(&self, i: &Item, q: &str) -> bool {
        if i.area != self.page {
            return false;
        }
        if !q.is_empty()
            && ![Some(i.name.as_str()), i.meta.as_deref(), i.path.as_deref()]
                .into_iter()
                .flatten()
                .any(|s| s.to_lowercase().contains(q))
        {
            return false;
        }
        let idle = i.reasons.first().is_some_and(|r| r.ok);
        match self.filter {
            "Idle 14d+" => idle,
            "Active" => !idle,
            "AppImages" => i.kind == Some("appimage"),
            "Web apps" => i.kind == Some("web"),
            "Games" => i.kind == Some("steam"),
            "Packages" => matches!(
                i.kind,
                Some("package" | "aur" | "deb" | "rpm" | "flatpak" | "snap" | "hand")
            ),
            _ => true,
        }
    }

    fn details(&self, idx: usize, i: &Item, cx: &Cx) -> Div {
        let mut panel = col().pl(px(85.)).pr_4().pb_4().gap_3().flex_none();
        for (j, l) in i.children.iter().enumerate() {
            let on = self.selected.has(l);
            let locked = !pickable(i, l)
                || i.area == "duplicates"
                    && !on
                    && i.children.iter().filter(|l| !self.selected.has(l)).count() == 1;
            let info = if i.area == "duplicates" && j == 0 {
                "Oldest copy".into()
            } else {
                l.meta.clone().unwrap_or_default()
            };
            // Only the checkbox and folder link are interactive in a detail line.
            let mut row = line()
                .gap_3()
                .when_else(
                    locked,
                    |d| d.child(icon("lock", DIM).size(px(17.))),
                    |d| {
                        d.child(
                            interactive(("leaf", j), cx, move |s, _, _| {
                                s.selected.toggle(&s.items[idx], Some(j))
                            })
                            .group("leaf-check")
                            .p_1p5()
                            .mx(px(-6.))
                            .child(check(on as usize, 1).group_hover("leaf-check", |d| {
                                d.border_color(rgb(TEXT))
                                    .bg(rgb(if on { SUB } else { EDGE }))
                            })),
                        )
                    },
                )
                .child(
                    col()
                        .flex_1()
                        .child(div().font_weight(FontWeight::MEDIUM).child(l.name.clone()))
                        .when(!info.is_empty(), |d| d.child(label(info))),
                )
                .child(pill(l.risk))
                .child(div().w(px(78.)).text_right().child(bytes(l.size)));
            // The parent already has a Show in folder button for its own path.
            if let Some(path) = &l.path
                && i.path.as_ref() != Some(path)
            {
                let path = PathBuf::from(path);
                row = row.child(
                    click(("show", j), cx, move |_, _, cx| cx.reveal_path(&path))
                        .p_1p5()
                        .mx(px(-6.))
                        .child(icon("ext", DIM).size(px(15.))),
                );
            } else {
                row = row.child(div().w(px(15.)));
            }
            panel = panel.child(row);
        }
        let mut reasons = col().flex_1().gap_1();
        for reason in &i.reasons {
            reasons = reasons.child(
                line()
                    .child(
                        icon(
                            if reason.ok { "check" } else { "alert" },
                            if reason.ok { SUB } else { AMBER },
                        )
                        .size(px(14.)),
                    )
                    .child(label(reason.text.clone()).flex_1().text_color(rgb(SUB))),
            );
        }
        // Put a single secondary action next to its explanation. When a project
        // has more actions, keep those together below so the text has room.
        let more_actions = matches!(i.area, "projects" | "duplicates");
        if !i.reasons.is_empty() || i.path.is_some() && !more_actions {
            panel = panel.child(line().gap_4().child(reasons).when(!more_actions, |d| {
                d.when_some(i.path.as_deref(), |d, p| d.child(reveal(p, cx)))
            }));
        }
        if !more_actions {
            return panel;
        }
        panel.child(
            line()
                .when_some(i.path.as_deref(), |d, p| d.child(reveal(p, cx)))
                .when(i.area == "projects" && self.activity.is_none(), |d| {
                    d.child(button(
                        "ignore",
                        "Never suggest this project",
                        cx,
                        move |s, _, _| s.ignore(idx),
                    ))
                })
                .when(i.area == "duplicates", |d| {
                    d.child(button(
                        "oldest",
                        "Keep oldest, select the rest",
                        cx,
                        move |s, _, _| s.selected.keep_oldest(&s.items[idx]),
                    ))
                }),
        )
    }

    fn item_list(&self, cx: &Cx) -> Div {
        let q = self.search.read(cx).value().trim().to_lowercase();
        let rows = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| self.matches(i, &q))
            .collect::<Vec<_>>();
        let mut content = col().px_6().pb_5().flex_none();
        if rows.is_empty() {
            let filtered = !q.is_empty() || self.filter != "All";
            if let Some(e) = self.errors.iter().find(|e| e.area == self.page) {
                return empty(
                    "alert",
                    format!("Couldn’t check {}", page(self.page).1),
                    e.message.clone(),
                )
                .child(
                    button("retry-area", "Rescan", cx, |s, w, cx| {
                        if s.page == "docker" {
                            s.work("Checking Docker", cx, |_| {
                                Ok(Message::Docker(scan::rescan_docker()))
                            })
                        } else {
                            s.navigate("overview", w, cx);
                            s.scan(cx);
                        }
                    })
                    .child(icon("refresh", SUB).size(px(14.))),
                );
            }
            return self.empty_state(filtered, cx);
        }
        content = content.child(
            line()
                .h(px(34.))
                .child(label(quantity(rows.len(), "item")))
                .child(fill())
                .child(label("Size").mr_11()),
        );
        let mut list = panel();
        let shown = rows.len().min(self.limit);
        for (n, &(idx, i)) in rows.iter().take(self.limit).enumerate() {
            let parts = leaves(i);
            let count = parts.iter().filter(|l| self.selected.has(l)).count();
            let total = parts.len() - usize::from(i.area == "duplicates");
            let open = self.expanded == Some(idx);
            let sub = [i.meta.as_deref(), i.path.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("   ·   ");
            let row = result_row()
                .min_h(px(62.))
                .when(!open, |d| d.h(px(62.)))
                .when_else(
                    quick_pick(i),
                    |d| {
                        d.child(
                            interactive(("row-check", idx), cx, move |s, _, _| {
                                s.selected.toggle(&s.items[idx], None)
                            })
                            .h_full()
                            .pl_3()
                            .pr_2()
                            .child(check(count, total)),
                        )
                    },
                    |d| {
                        d.child(
                            div()
                                .w(px(37.))
                                .pl_3()
                                .child(icon(if i.locked { "lock" } else { "alert" }, DIM)),
                        )
                    },
                )
                .child(
                    interactive(("row", idx), cx, move |s, _, _| {
                        s.expanded = (!open).then_some(idx)
                    })
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .pl_1()
                    .pr_4()
                    .gap_3()
                    .when_else(
                        i.area == "apps",
                        |d| d.child(app_icon(i)),
                        |d| d.child(tile(i.area, page(i.area).2)),
                    )
                    .child(
                        col()
                            .flex_1()
                            .child(
                                title(i.name.clone())
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate(),
                            )
                            .when(!sub.is_empty(), |d| {
                                d.child(label(sub).when(!open, |d| d.truncate()))
                            }),
                    )
                    .when(i.area == "apps" && i.children.len() > 1, |d| {
                        d.child(label(format!(
                            "{} leftovers",
                            bytes(i.children.iter().skip(1).map(|l| l.size).sum())
                        )))
                    })
                    .when(i.area != "apps", |d| d.child(pill(i.risk)))
                    .child(div().w(px(82.)).text_right().child(bytes(i.size)))
                    .child(row_arrow(open)),
                );
            // One panel row holds the header and, when open, its details.
            let item = item_frame(open, n, shown).child(row).when(open, |d| {
                d.child(enter(("details", idx), self.details(idx, i, cx)))
            });
            list = list.child(item);
        }
        content.child(list).when(rows.len() > self.limit, |d| {
            d.child(button("more", "Show more", cx, |s, _, _| s.limit += 100).my_3())
        })
    }

    fn cleanup_bar(&self, job: &cleanup::Cleanup) -> Div {
        let (name, detail, size) = if job.active_count() > 1 {
            (
                format!("Cleaning {} system items", job.active_count()),
                "Running together with administrator access".to_owned(),
                None,
            )
        } else if let Some((parent, leaf)) = job.current(&self.items) {
            let name = cleanup::item_name(parent, leaf);
            let action = match &leaf.action {
                Action::TrashFile(_) | Action::TrashApp(_) | Action::TrashPaths(_) => {
                    format!("Moving to {TRASH}")
                }
                Action::Uninstall(..) => "Starting uninstaller".to_owned(),
                Action::Run(program, _) if program == "steam" => {
                    "Requesting Steam uninstall".to_owned()
                }
                _ => "Cleaning".to_owned(),
            };
            let info = leaf.meta.as_deref().unwrap_or_default();
            let detail = match leaf.path.as_deref() {
                Some(path) if parent.area == "projects" && !info.is_empty() => {
                    format!("{info}   ·   {path}")
                }
                Some(path) => path.to_owned(),
                None if !info.is_empty() => info.to_owned(),
                _ => page(parent.area).1.to_owned(),
            };
            (format!("{action}  ·  {name}"), detail, Some(leaf.size))
        } else if job.processed == job.total {
            (
                "Refreshing storage totals…".to_owned(),
                "Checking remaining disk space".to_owned(),
                None,
            )
        } else {
            (
                "Preparing cleanup…".to_owned(),
                "Checking selected items".to_owned(),
                None,
            )
        };
        let mut summary = String::new();
        if !self.queue.is_empty() {
            summary.push_str(&format!("{} queued   ·   ", self.queue.len()));
        }
        if job.failed > 0 {
            summary.push_str(&format!("{} failed   ·   ", job.failed));
        }
        let elapsed = job.started.elapsed().as_secs();
        footer().h(px(92.)).child(
            col()
                .flex_1()
                .gap_2p5()
                .child(
                    line()
                        .gap_5()
                        .child(
                            col()
                                .flex_1()
                                .gap_1()
                                .child(
                                    line()
                                        .child(
                                            title(name).min_w_0().truncate().text_ellipsis_middle(),
                                        )
                                        .when_some(size, |d, n| {
                                            d.child(
                                                label(bytes(n)).flex_none().text_color(rgb(SUB)),
                                            )
                                        }),
                                )
                                .child(label(detail).truncate().text_ellipsis_middle()),
                        )
                        .child(
                            col()
                                .items_end()
                                .gap_1()
                                .flex_none()
                                .child(
                                    line()
                                        .child(title(format!(
                                            "{} of {} processed",
                                            job.processed, job.total
                                        )))
                                        .child(label(format!(
                                            "{:02}:{:02}",
                                            elapsed / 60,
                                            elapsed % 60
                                        ))),
                                )
                                .child(
                                    label(format!("{summary}{} freed (est.)", bytes(job.freed)))
                                        .when(job.failed > 0, |d| d.text_color(rgb(AMBER))),
                                ),
                        ),
                )
                .child(
                    meter(job.processed as u64, job.processed as u64, job.total as u64).h(px(4.)),
                ),
        )
    }

    fn selection_bar(&self, cx: &Cx) -> Div {
        let mut chosen = self.selected.chosen(&self.items, self.page);
        if let Some(job) = &self.cleanup {
            // Offer to queue only what is not already running or waiting.
            chosen.retain(|(_, l)| !job.ids.contains(&l.id) && !self.queue.contains(&l.id));
            if chosen.is_empty() {
                return self.cleanup_bar(job);
            }
        }
        let extras = |d: Div| {
            d.child(button("extras", "Select extras", cx, |s, _, cx| {
                let q = s.search.read(cx).value().trim().to_lowercase();
                for i in &s.items {
                    if s.matches(i, &q) {
                        s.selected.keep_oldest(i);
                    }
                }
            }))
        };
        if chosen.is_empty() {
            let q = self.search.read(cx).value().trim().to_lowercase();
            let mut shown = self
                .items
                .iter()
                .filter(|i| {
                    if self.page == "overview" {
                        in_scope(i.area, self.page)
                    } else {
                        self.matches(i, &q)
                    }
                })
                .peekable();
            if shown.peek().is_none() {
                return div();
            }
            let recommended = shown.any(|p| leaves(p).iter().any(|l| selection::recommended(p, l)));
            let prompt = match self.page {
                "apps" => "Select an app to review what will be removed.",
                "duplicates" => "Keep one copy of each file.",
                _ if recommended => "Choose items to review before cleaning.",
                _ => "Select items to review before cleaning.",
            };
            return footer()
                .child(icon("checklist", DIM))
                .child(label(prompt).text_color(rgb(SUB)).flex_1())
                .when(self.page == "duplicates", extras)
                .when(recommended, |d| {
                    d.child(button("recommend", "Select recommended", cx, |s, _, cx| {
                        let q = s.search.read(cx).value().trim().to_lowercase();
                        for item in &s.items {
                            if s.page == "overview" || s.matches(item, &q) {
                                s.selected.defaults(std::slice::from_ref(item));
                            }
                        }
                    }))
                });
        }
        let total = bytes(chosen.iter().map(|(_, l)| l.size).sum());
        let verb = match self.page {
            _ if self.cleanup.is_some() => "Add to queue",
            "apps" if chosen.iter().any(|(_, l)| l.group == "app_part") => "Review uninstall",
            "duplicates" | "large_files" | "downloads" | "leftovers" => "Review files",
            _ => "Review cleanup",
        };
        let ids = chosen.iter().map(|(_, l)| l.id.clone()).collect::<Vec<_>>();
        let bar = footer()
            .child(title(total).text_size(px(16.)))
            .child(label(format!(
                "{} selected",
                quantity(chosen.len(), "item")
            )))
            .child(fill())
            .when(self.page == "duplicates", extras)
            .child(
                click("clear", cx, |s, _, _| {
                    for i in &s.items {
                        if in_scope(i.area, s.page) {
                            s.selected.clear(leaves(i));
                        }
                    }
                })
                .px_2()
                .py_2()
                .child(label("Clear").text_size(px(13.)).text_color(rgb(SUB))),
            )
            .when(self.activity.is_none() || self.cleanup.is_some(), |d| {
                d.child(
                    primary("review", verb, cx, move |s, w, cx| {
                        s.focus.focus(w, cx);
                        s.confirm = Some(Confirmation::Clean(ids.clone()));
                    })
                    .child(icon("arrow", BG).size(px(15.))),
                )
            });
        match &self.cleanup {
            Some(job) => col().child(bar).child(self.cleanup_bar(job)),
            None => bar,
        }
    }

    fn empty_state(&self, filtered: bool, cx: &Cx) -> Div {
        let (headline, reason) = match self.page {
            _ if filtered => (
                "No matching items",
                "Try a different name or path, or clear the filters.",
            ),
            "downloads" => (
                "No old downloads",
                "Files and folders of at least 1 MB appear here after 90 days without changes.",
            ),
            "duplicates" => (
                "No duplicate files",
                "Headroom checks files of at least 1 MB for identical contents.",
            ),
            "large_files" => (
                "No large files",
                "Files of 1 GB or more appear here for you to review.",
            ),
            "docker" => (
                "No unused Docker data",
                "Unused images, build caches and volumes will appear here.",
            ),
            "projects" => (
                "No project folders to clean",
                "Headroom looks for build output and installed dependencies in your projects.",
            ),
            "toolchains" => (
                "No developer caches",
                "Downloaded packages and build tools can leave caches here.",
            ),
            "app_caches" => (
                "No app caches to review",
                "Temporary data created by your apps will appear here.",
            ),
            "apps" => (
                "No installed apps found",
                "Refresh the scan after installing an app.",
            ),
            "startup" => (
                "No startup entries",
                "Apps and services that start when you sign in will appear here.",
            ),
            "leftovers" => (
                "No leftovers found",
                "Files from apps you’ve removed will appear here for review.",
            ),
            "trash" if cfg!(windows) => (
                "Recycle Bin is empty",
                "Deleted files will appear here until you empty the Recycle Bin.",
            ),
            "trash" => (
                "Trash is empty",
                "Deleted files will appear here until you empty the Trash.",
            ),
            "logs" => (
                "No logs to clean",
                "Old logs and crash reports will appear here.",
            ),
            "iphone" => (
                "No iPhone backups",
                "Local device backups will appear here.",
            ),
            "packages" if cfg!(windows) => (
                "No system files to clean",
                "Temporary files and Windows Update downloads will appear here.",
            ),
            "packages" => (
                "No package caches to clean",
                "Old package versions and unused runtimes will appear here.",
            ),
            _ => (
                "Nothing to clean here",
                "Explore the disk map to see how your storage is being used.",
            ),
        };
        empty(
            if filtered {
                "search"
            } else {
                page(self.page).2
            },
            headline,
            reason,
        )
        .when_else(
            filtered,
            |d| {
                d.child(button("reset", "Clear filters", cx, |s, w, cx| {
                    s.navigate(s.page, w, cx)
                }))
            },
            |d| {
                d.child(
                    button("explore", "Explore disk map", cx, |s, w, cx| {
                        s.navigate("diskmap", w, cx)
                    })
                    .child(icon("arrow", SUB).size(px(15.))),
                )
            },
        )
    }

    fn startup_list(&self, cx: &Cx) -> Div {
        let total = self.startup.len();
        if total == 0 {
            if self.activity.is_some() {
                return col()
                    .items_center()
                    .py_12()
                    .child(label("Reading startup apps…"));
            }
            return self.empty_state(false, cx);
        }
        let enabled = self.startup.iter().filter(|e| e.on).count();
        let content = col()
            .px_6()
            .pb_5()
            .flex_none()
            .child(
                hero(105.).child(
                    col()
                        .gap_2()
                        .child(
                            title(format!("{enabled} of {total} enabled"))
                                .text_size(px(24.))
                                .line_height(px(30.)),
                        )
                        .child(
                            label("Choose which apps and services start when you sign in.")
                                .text_size(px(13.))
                                .text_color(rgb(SUB)),
                        ),
                ),
            )
            .child(line().my_4().child(tabs(
                self.filter,
                [
                    ("All", Some(total)),
                    ("Enabled", Some(enabled)),
                    ("Disabled", Some(total - enabled)),
                ],
                cx,
            )));
        let shown = self
            .startup
            .iter()
            .enumerate()
            .filter(|(_, e)| match self.filter {
                "Enabled" => e.on,
                "Disabled" => !e.on,
                _ => true,
            })
            .collect::<Vec<_>>();
        if shown.is_empty() {
            return content.child(empty(
                "power",
                format!("No {} entries", self.filter.to_lowercase()),
                "Change the filter to see the other startup entries.",
            ));
        }
        let mut list = panel();
        for (n, &(idx, e)) in shown.iter().enumerate() {
            let open = self.expanded == Some(idx);
            let id = e.id.clone();
            let on = e.on;
            let switch = interactive(("startup", idx), cx, move |s, _, cx| {
                s.load_startup(Some((id.clone(), !on)), cx)
            })
            .gap_3()
            .py_2()
            .group("switch")
            .child(
                label(if on { "Enabled" } else { "Disabled" }).text_color(rgb(if on {
                    TEXT
                } else {
                    DIM
                })),
            )
            .child(
                line()
                    .w(px(38.))
                    .h(px(22.))
                    .rounded_full()
                    .p(px(3.))
                    .bg(rgb(if on { TEXT } else { 0x38383f }))
                    .group_hover("switch", |d| d.opacity(0.82))
                    .when(on, |d| d.justify_end())
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_full()
                            .bg(rgb(if on { BG } else { SUB })),
                    ),
            );
            let row = result_row()
                .h(px(68.))
                .pr_4()
                .gap_3()
                .child(
                    interactive(("startup-name", idx), cx, move |s, _, _| {
                        s.expanded = (!open).then_some(idx)
                    })
                    .h_full()
                    .pl_4()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(tile(
                        "startup",
                        if matches!(e.kind, "Service" | "Launch agent" | "Scheduled task") {
                            "terminal"
                        } else {
                            "grid"
                        },
                    ))
                    .child(
                        col()
                            .flex_1()
                            .gap_0p5()
                            .child(
                                title(e.name.clone())
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(label(e.kind)),
                    )
                    .when(e.admin, |d| d.child(icon("lock", DIM)))
                    .pr_2(),
                )
                .child(switch)
                .child(
                    interactive(("startup-open", idx), cx, move |s, _, _| {
                        s.expanded = (!open).then_some(idx)
                    })
                    .h_full()
                    .child(row_arrow(open)),
                );
            list = list.child(item_frame(open, n, shown.len()).child(row).when(open, |d| {
                d.child(enter(
                    ("startup-detail", idx),
                    col()
                        .pl(px(60.))
                        .pr_5()
                        .pb_4()
                        .gap_1()
                        .child(label("Launch command").text_size(px(12.)))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(SUB))
                                .child(e.detail.clone()),
                        ),
                ))
            }));
        }
        content.child(list)
    }

    fn disk_map(&self, cx: &Cx, wide: bool) -> Div {
        if let Some(path) = &self.measuring_path {
            let busy = self.activity == Some("Measuring disk");
            let files = util::FILES.load(Ordering::Relaxed);
            return col()
                .flex_1()
                .w_full()
                .min_h(px(330.))
                .items_center()
                .justify_center()
                .pb_8()
                .gap_2()
                .child(orbit::measuring())
                .child(
                    title(if busy {
                        "Building disk map"
                    } else {
                        "Updating disk map"
                    })
                    .text_size(px(21.))
                    .line_height(px(30.)),
                )
                .child(
                    label(path.display().to_string())
                        .max_w(px(500.))
                        .truncate()
                        .text_ellipsis_middle(),
                )
                .child(
                    label(if busy {
                        format!("{} files measured", grouped_count(files))
                    } else {
                        "Moving to trash and refreshing scan results…".into()
                    })
                    .text_color(rgb(SUB)),
                );
        }
        let Some(folder) = &self.folder else {
            return empty(
                "map",
                "Map unavailable",
                "Headroom could not measure your home folder.",
            )
            .child(button("retry-map", "Try again", cx, |s, _, cx| {
                s.open_folder(util::home(), None, cx)
            }));
        };
        let home = util::home();
        let total = folder.nodes.iter().map(|n| n.size).sum::<u64>();
        let mut content = col()
            .px_6()
            .pb_5()
            .flex_none()
            // Same summary card as Overview: location, big total, then details.
            .child(
                hero(146.).mb_4().child(
                    col()
                        .flex_1()
                        .child(breadcrumbs(&folder.path, &home, wide, cx))
                        .child(instruments::amount(total))
                        .child(
                            label(format!(
                                "{}   ·   {} files",
                                quantity(folder.nodes.len(), "item"),
                                grouped_count(folder.nodes.iter().map(|n| n.files).sum())
                            ))
                            .text_color(rgb(SUB))
                            .text_size(px(13.)),
                        ),
                ),
            );
        if folder.nodes.is_empty() {
            return content.child(empty(
                "folder",
                "This folder is empty",
                "Go back to see the rest of your storage.",
            ));
        }
        let count = folder
            .nodes
            .iter()
            .take(if wide { 5 } else { 3 })
            .take_while(|n| n.size > 0)
            .count();
        if count > 0 {
            // Cards are sized for readable names. The meters show actual shares of the folder.
            content = content.child(line().gap_2().mb_5().children(
                folder.nodes.iter().take(count).enumerate().map(|(idx, n)| {
                    let path = PathBuf::from(&n.path);
                    let dir = n.dir;
                    let pct = fraction(n.size, total);
                    interactive(("tile", idx), cx, move |s, _, cx| {
                        s.open_node(&path, dir, cx)
                    })
                    .flex_1()
                    .min_w_0()
                    .h(px(124.))
                    .items_start()
                    .flex_col()
                    .justify_between()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgb(EDGE))
                    .bg(rgb(PANEL))
                    .hover(|d| d.bg(rgb(HOVER)).border_color(rgb(0x494950)))
                    .p_3()
                    .gap_1()
                    .child(
                        line()
                            .w_full()
                            .child(icon(if dir { "folder" } else { "file" }, TEXT).size(px(19.)))
                            .child(fill())
                            .child(label(percent(pct))),
                    )
                    .child(
                        col()
                            .w_full()
                            .child(title(n.name.clone()).text_size(px(13.)).truncate())
                            .child(label(bytes(n.size)).text_color(rgb(SUB))),
                    )
                    .child(meter(n.size, n.size, total).h(px(4.)))
                }),
            ));
        }
        content = content.child(
            line()
                .h(px(33.))
                .px_3()
                .gap_3()
                .child(label("Name").flex_1())
                .when(wide, |d| d.child(label("Modified").w(px(112.))))
                .child(label("Files").w(px(84.)).text_right())
                .child(
                    label("Share")
                        .w(px(if wide { 154. } else { 88. }))
                        .text_right(),
                )
                .child(label("Size").w(px(80.)).text_right())
                .child(div().w(px(70.))),
        );
        let mut list = panel();
        let shown = folder.nodes.len().min(self.limit);
        for (idx, n) in folder.nodes.iter().take(self.limit).enumerate() {
            let path = PathBuf::from(&n.path);
            let dir = n.dir;
            let show = path.clone();
            let node = n.clone();
            list = list.child(
                panel_row(line(), idx, shown)
                    .h(px(48.))
                    .pr_3()
                    .gap_0()
                    .hover(|d| d.bg(rgb(HOVER)))
                    .child(
                        interactive(("entry", idx), cx, move |s, _, cx| {
                            s.open_node(&path, dir, cx)
                        })
                        .h_full()
                        .min_w_0()
                        .flex_1()
                        .pl_3()
                        .pr_3()
                        .gap_3()
                        .child(icon(if dir { "folder" } else { "file" }, SUB))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(n.name.clone()),
                        )
                        .when(wide, |d| d.child(label(util::ago(n.days)).w(px(112.))))
                        .child(label(grouped_count(n.files)).w(px(84.)).text_right())
                        .child(
                            line()
                                .w(px(if wide { 154. } else { 88. }))
                                .child(div().flex_1().child(meter(n.size, n.size, total).h(px(5.))))
                                .child(
                                    label(percent(fraction(n.size, total)))
                                        .w(px(44.))
                                        .text_right(),
                                ),
                        )
                        .child(div().w(px(80.)).text_right().child(bytes(n.size))),
                    )
                    .child(
                        click(("open", idx), cx, move |_, _, cx| cx.reveal_path(&show))
                            .w(px(35.))
                            .h(px(32.))
                            .justify_center()
                            .child(icon("ext", SUB)),
                    )
                    .child(
                        interactive(("trash", idx), cx, move |s, _, _| {
                            s.confirm = Some(Confirmation::Trash(node.clone()))
                        })
                        .w(px(35.))
                        .h(px(32.))
                        .justify_center()
                        .hover(|d| d.bg(rgb(0x301a1c)))
                        .child(icon("trash", SUB)),
                    ),
            );
        }
        content
            .child(list)
            .when(folder.nodes.len() > self.limit, |d| {
                d.child(button("more", "Show more", cx, |s, _, _| s.limit += 100).my_3())
            })
    }

    fn open_node(&mut self, path: &Path, dir: bool, cx: &mut Cx) {
        if dir {
            self.open_folder(path.to_owned(), None, cx);
        } else {
            cx.reveal_path(path);
        }
    }

    fn dialog(&self, confirm: &Confirmation, cx: &Cx) -> Div {
        let mut list = col()
            .max_h(px(260.))
            .my_3()
            .pr_3()
            .overflow_y_scrollbar()
            .id("confirm-list");
        let mut hint = String::new();
        let heading = match confirm {
            Confirmation::Trash(n) => {
                list = list.child(label(n.path.clone())).child(bytes(n.size));
                hint = format!("Empty the {TRASH} to free this space.");
                format!("Move this item to the {TRASH}?")
            }
            Confirmation::Clean(ids) => {
                let mut total = 0;
                let mut trash = false;
                let mut admin = false;
                let mut steam = false;
                let ids = ids.iter().collect::<HashSet<_>>();
                for p in &self.items {
                    for l in leaves(p).iter().filter(|l| ids.contains(&l.id)) {
                        total += l.size;
                        trash |= matches!(
                            l.action,
                            Action::TrashFile(_) | Action::TrashPaths(_) | Action::TrashApp(_)
                        );
                        admin |= matches!(
                            l.action,
                            Action::Root(_) | Action::Packages(_) | Action::Uninstall(..)
                        );
                        steam |= p.kind == Some("steam");
                        let name = cleanup::item_name(p, l);
                        list = list.child(
                            col()
                                .py_2()
                                .gap_1()
                                .flex_none()
                                .border_b_1()
                                .border_color(rgb(LINE))
                                .child(
                                    line()
                                        .child(div().flex_1().child(name))
                                        .child(pill(l.risk))
                                        .child(bytes(l.size)),
                                )
                                .when_some(l.path.as_ref(), |d, path| d.child(label(path.clone()))),
                        );
                    }
                }
                if ids.len() > 4 {
                    hint.push_str("Scroll to review the full list. ");
                }
                if trash {
                    hint.push_str(&format!(
                        "Items moved to the {TRASH} take up space until it is emptied. "
                    ));
                }
                if admin {
                    hint.push_str("Your system may request administrator access. ");
                }
                if steam {
                    hint.push_str("Steam will ask you to confirm each game. ");
                }
                format!(
                    "Remove {} ({})?",
                    quantity(ids.len(), "selected item"),
                    bytes(total)
                )
            }
        };
        col()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .justify_center()
            .bg(rgba(0x000000bc))
            .child(enter(
                "confirm-enter",
                col()
                    .w(px(590.))
                    .shadow_2xl()
                    .p_5()
                    .rounded_xl()
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(PANEL))
                    .child(
                        line()
                            .gap_3()
                            .child(tile("trash", "trash"))
                            .child(title(heading).text_size(px(19.)).line_height(px(24.))),
                    )
                    .child(
                        label(match confirm {
                            Confirmation::Clean(_) => {
                                "Review each entry. Direct deletions cannot be undone."
                            }
                            Confirmation::Trash(_) => "Check the path before moving this item.",
                        })
                        .mt_3(),
                    )
                    .child(list)
                    .when(!hint.is_empty(), |d| {
                        d.child(label(hint).mt_3().text_color(rgb(AMBER)))
                    })
                    .child(
                        line()
                            .mt_4()
                            .justify_end()
                            .child(button("cancel", "Cancel", cx, |s, _, _| s.confirm = None))
                            .child(primary(
                                "confirm",
                                match confirm {
                                    Confirmation::Clean(_) if self.cleanup.is_some() => {
                                        "Add to queue".to_string()
                                    }
                                    Confirmation::Clean(_) => "Confirm removal".to_string(),
                                    Confirmation::Trash(_) => format!("Move to {TRASH}"),
                                },
                                cx,
                                |s, _, cx| s.accept(cx),
                            )),
                    ),
            ))
    }
}

impl Render for Headroom {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let base = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::keys))
            .flex()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .text_size(px(14.))
            .line_height(px(20.));
        if self.needs_access {
            return base.items_center().justify_center().child(col().gap_3().w(px(440.)).child(title("Allow Full Disk Access").text_size(px(20.)))
                .child(label("Enable Headroom in System Settings to scan protected folders without repeated permission prompts."))
                .child(line().child(button("skip","Scan anyway",cx,|s,_,cx|s.scan(cx)))
                    .child(primary("settings","Open System Settings",cx,|_,_,cx|cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")))));
        }
        if self.results_ready || self.activity == Some("Scanning") {
            return base.child(self.scan_view(window.viewport_size().height.into(), cx));
        }
        let special = matches!(self.page, "startup" | "diskmap");
        let mut body = col()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .id(self.page);
        // An area with nothing found shows its error in the empty state instead.
        let has_items = self.items.iter().any(|i| i.area == self.page);
        for e in &self.errors {
            if self.page == "overview" || self.page == e.area && has_items {
                body = body.child(
                    banner(AMBER, 0x2b2216).child(icon("alert", AMBER)).child(
                        label(format!("{}  ·  {}", page(&e.area).1, e.message))
                            .flex_1()
                            .text_color(rgb(AMBER)),
                    ),
                );
            }
        }
        let screen = match self.page {
            "overview" => self.overview(window.viewport_size().height >= px(860.), cx),
            "startup" => self.startup_list(cx),
            "diskmap" => self.disk_map(cx, window.viewport_size().width >= px(1100.)),
            _ => self.item_list(cx),
        };
        body = body.child(enter(
            (
                "page",
                PAGES
                    .iter()
                    .position(|p| p.0 == self.page)
                    .unwrap_or_default(),
            ),
            screen,
        ));
        base.relative()
            .child(
                self.sidebar(window.viewport_size().height.into(), cx)
                    .relative()
                    .with_animation(
                        "sidebar-in",
                        Animation::new(Duration::from_millis(270))
                            .with_easing(gpui::ease_out_quint()),
                        |d, t| d.left(px(-18. * (1. - t))).opacity(t),
                    ),
            )
            .child(
                col()
                    .flex_1()
                    .h_full()
                    .child(self.header(cx))
                    .when(
                        !self.notice.is_empty() && self.activity != Some("Cleaning"),
                        |d| {
                            d.child(enter(
                                "notice",
                                banner(EDGE, PANEL)
                                    .child(
                                        div()
                                            .id("messages")
                                            .max_h(px(110.))
                                            .overflow_y_scroll()
                                            .flex_1()
                                            .child(self.notice.clone()),
                                    )
                                    .child(button("dismiss", "Dismiss", cx, |s, _, _| {
                                        s.notice.clear()
                                    })),
                            ))
                        },
                    )
                    .when(
                        !special
                            && self.page != "overview"
                            && self.items.iter().any(|i| i.area == self.page),
                        |d| d.child(self.filters(cx)),
                    )
                    .child(body)
                    .when(!special, |d| d.child(self.selection_bar(cx))),
            )
            .when_some(self.confirm.as_ref(), |d, confirm| {
                d.child(self.dialog(confirm, cx))
            })
    }
}
