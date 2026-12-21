//! Startup apps: what starts when the user logs in, and switching it off or on.
//! Turning something off never deletes it: Linux writes `Hidden=true` into the
//! user's copy of the autostart file, Windows sets the same "disabled" flag Task
//! Manager uses, macOS disables the launch agent or remembers the login item.

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// What `set` needs to find it again.
    pub id: String,
    pub name: String,
    /// The command, file or app it starts.
    pub detail: String,
    /// "Autostart", "Login item", "Launch agent", "Run key" or "Startup folder".
    pub kind: &'static str,
    pub on: bool,
    /// Needs the admin prompt to change.
    pub admin: bool,
}

/// `[Desktop Entry]` values Headroom needs from an autostart file:
/// (name, exec, on, runs on this desktop).
pub fn parse_desktop(text: &str, desktop: &str) -> Option<(String, String, bool, bool)> {
    let mut in_entry = false;
    let (mut name, mut exec, mut hidden, mut gnome_off) = (None, String::new(), false, false);
    let (mut only, mut not) = (None::<String>, None::<String>);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "Exec" => exec = v.trim().to_string(),
            "Hidden" => hidden = v.trim().eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" => gnome_off = v.trim().eq_ignore_ascii_case("false"),
            "OnlyShowIn" => only = Some(v.to_string()),
            "NotShowIn" => not = Some(v.to_string()),
            _ => {}
        }
    }
    let here = |list: &str| desktop.split(':').any(|d| !d.is_empty() && list.split(';').any(|x| x.eq_ignore_ascii_case(d)));
    let shown = only.as_deref().is_none_or(here) && !not.as_deref().is_some_and(here);
    Some((name?, exec, !hidden && !gnome_off, shown))
}

/// The same autostart file with `Hidden` set (and the GNOME switch matching).
pub fn with_hidden(text: &str, hidden: bool) -> String {
    let mut out = vec![];
    let (mut in_entry, mut done) = (false, false);
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_entry && !done {
                out.push(format!("Hidden={hidden}"));
                done = true;
            }
            in_entry = t == "[Desktop Entry]";
            out.push(line.to_string());
            continue;
        }
        if in_entry && (t.starts_with("Hidden=") || t.starts_with("X-GNOME-Autostart-enabled=")) {
            if t.starts_with("Hidden=") && !done {
                out.push(format!("Hidden={hidden}"));
                done = true;
            } else if t.starts_with("X-GNOME-Autostart-enabled=") {
                out.push(format!("X-GNOME-Autostart-enabled={}", !hidden));
            }
            continue;
        }
        out.push(line.to_string());
    }
    if in_entry && !done {
        out.push(format!("Hidden={hidden}"));
    }
    out.join("\n") + "\n"
}

/// An autostart file name Headroom will touch: one plain file name. Not only
/// `.desktop`: systemd's autostart generator also runs renamed files such as
/// `app.desktop.disabled`, and skips only hidden and backup names (as here).
#[cfg(any(target_os = "linux", test))]
fn safe_file(name: &str) -> bool {
    const BACKUP: [&str; 17] = [
        ".bak", ".old", ".new", ".swp", ".rpmnew", ".rpmsave", ".rpmorig", ".dpkg-old", ".dpkg-new", ".dpkg-tmp", ".dpkg-dist", ".dpkg-bak",
        ".dpkg-backup", ".dpkg-remove", ".ucf-new", ".ucf-old", ".ucf-dist",
    ];
    !name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.') && !name.ends_with('~') && !BACKUP.iter().any(|s| name.ends_with(s))
}

/// A systemd user unit: (command, starts with the session). Only units with
/// `WantedBy=` the login targets are startup apps; the rest start on demand.
pub fn parse_unit(text: &str) -> (String, bool) {
    let (mut exec, mut login, mut section) = (String::new(), false, String::new());
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line.to_string();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        match (section.as_str(), k.trim()) {
            ("[Service]", "ExecStart") if exec.is_empty() => exec = v.trim().trim_start_matches(['-', '@', '+', '!', ':']).to_string(),
            ("[Install]", "WantedBy") => login |= v.split_whitespace().any(|t| SESSION_TARGETS.contains(&t)),
            _ => {}
        }
    }
    (exec, login)
}

/// Targets that start with the user's session.
pub const SESSION_TARGETS: [&str; 3] = ["default.target", "graphical-session.target", "graphical-session-pre.target"];

/// Desktop plumbing (sound, keyring, portals, the desktop's own helpers): turning
/// these off breaks the desktop, so they are never listed.
pub fn plumbing(unit: &str) -> bool {
    const P: &[&str] = &[
        "pipewire", "wireplumber", "pulseaudio", "xdg-", "dbus", "at-spi", "gnome-", "gcr-", "p11-kit", "gpg-agent", "ssh-agent", "polkit",
        "obex", "mpris-proxy", "bt-agent", "omarchy-", "uwsm", "fcitx", "ibus", "plasma-", "kde", "xfce", "cinnamon", "mate-",
    ];
    P.iter().any(|p| unit.starts_with(p))
}

/// A user unit name Headroom will pass to systemctl.
pub fn valid_unit(name: &str) -> bool {
    name.ends_with(".service") && !name.starts_with(['-', '.']) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._:-".contains(&b))
}

/// How Headroom marks an `exec-once` line it turned off.
const HYPR_OFF: &str = "# headroom-off: ";

/// Hyprland `exec-once` lines in one config file: (command, on). Lines a person
/// commented out are not listed; only ones Headroom turned off.
pub fn hypr_execs(text: &str) -> Vec<(String, bool)> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let (rest, on) = match l.strip_prefix(HYPR_OFF) {
                Some(r) => (r, false),
                None => (l, true),
            };
            let (k, v) = rest.split_once('=')?;
            (k.trim() == "exec-once" && !v.trim().is_empty()).then(|| (v.trim().to_string(), on))
        })
        .collect()
}

/// The file with that `exec-once` line switched on or off; everything else kept.
pub fn hypr_toggle(text: &str, cmd: &str, on: bool) -> Option<String> {
    let mut done = false;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if done {
                return line.to_string();
            }
            let indent = &line[..line.len() - line.trim_start().len()];
            let found = hypr_execs(line).into_iter().next();
            match found {
                Some((c, was_on)) if c == cmd && was_on != on => {
                    done = true;
                    if on { format!("{indent}exec-once = {cmd}") } else { format!("{indent}{HYPR_OFF}exec-once = {cmd}") }
                }
                _ => line.to_string(),
            }
        })
        .collect();
    done.then(|| lines.join("\n"))
}

/// A short name for a startup command: the program, without launch wrappers
/// ("uwsm-app -- mako" -> "mako", "[workspace 2 silent] /opt/x/slack -s" -> "slack").
pub fn command_name(cmd: &str) -> String {
    let mut s = cmd.trim();
    if s.starts_with('[') {
        s = s.split_once(']').map_or(s, |(_, r)| r.trim());
    }
    for w in ["uwsm-app --", "uwsm app --", "app2unit --", "app2unit"] {
        if let Some(r) = s.strip_prefix(w) {
            s = r.trim();
        }
    }
    let prog = s.split_whitespace().find(|w| !w.contains('=')).unwrap_or(s);
    prog.rsplit('/').next().unwrap_or(prog).to_string()
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn user_dir(home: &Path) -> PathBuf {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("autostart")
    }

    fn system_dirs() -> Vec<PathBuf> {
        let dirs = std::env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
        dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join("autostart")).collect()
    }

    pub fn list(home: &Path) -> Result<Vec<Entry>, String> {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut out = vec![];
        for dir in std::iter::once(user_dir(home)).chain(system_dirs()) {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if !safe_file(&file) || !seen.insert(file.clone()) {
                    continue;
                }
                let Some((name, exec, on, shown)) = fs::read_to_string(e.path()).ok().and_then(|t| parse_desktop(&t, &desktop)) else { continue };
                if shown {
                    out.push(Entry { id: file, name, detail: exec, kind: "Autostart", on, admin: false });
                }
            }
        }
        out.extend(services(home));
        out.extend(hyprland(home));
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }

    fn systemd_dir(home: &Path) -> PathBuf {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("systemd/user")
    }

    fn enabled(dir: &Path, unit: &str) -> bool {
        SESSION_TARGETS.iter().any(|t| dir.join(format!("{t}.wants")).join(unit).exists())
    }

    /// User services that start with the session: units in the user's own folder
    /// (apps and people put them there), and package units the user enabled.
    fn services(home: &Path) -> Vec<Entry> {
        let dir = systemd_dir(home);
        let mut out: Vec<Entry> = vec![];
        // `kept`: one Headroom switched off, listed even though its link is gone.
        let mut add = |unit: String, text: &str, on: bool, kept: bool| {
            if !valid_unit(&unit) || plumbing(&unit) || out.iter().any(|e| e.id == format!("unit:{unit}")) {
                return;
            }
            let (exec, login) = parse_unit(text);
            if login || kept {
                out.push(Entry { id: format!("unit:{unit}"), name: unit.trim_end_matches(".service").into(), detail: exec, kind: "Service", on, admin: false });
            }
        };
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let unit = e.file_name().to_string_lossy().into_owned();
            if e.file_type().is_ok_and(|t| t.is_file()) {
                let text = fs::read_to_string(e.path()).unwrap_or_default();
                add(unit.clone(), &text, enabled(&dir, &unit), false);
            }
        }
        for t in SESSION_TARGETS {
            for e in fs::read_dir(dir.join(format!("{t}.wants"))).into_iter().flatten().flatten() {
                let unit = e.file_name().to_string_lossy().into_owned();
                // A link to a package unit; its text says what it runs.
                let text = fs::read_to_string(e.path()).unwrap_or_default();
                add(unit, &text, true, false);
            }
        }
        for unit in crate::config::load(&crate::config::path(home)).disabled_units {
            let text = ["/usr/lib/systemd/user", "/etc/systemd/user"].iter().find_map(|d| fs::read_to_string(Path::new(d).join(&unit)).ok()).unwrap_or_default();
            add(unit, &text, false, true);
        }
        out
    }

    fn hypr_dir(home: &Path) -> PathBuf {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("hypr")
    }

    /// `exec-once` lines in the user's Hyprland config files.
    fn hyprland(home: &Path) -> Vec<Entry> {
        let mut out = vec![];
        for e in fs::read_dir(hypr_dir(home)).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if !file.ends_with(".conf") || file.contains(':') || !e.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            for (cmd, on) in hypr_execs(&fs::read_to_string(e.path()).unwrap_or_default()) {
                out.push(Entry { id: format!("hypr:{file}:{cmd}"), name: command_name(&cmd), detail: cmd, kind: "Hyprland", on, admin: false });
            }
        }
        out
    }

    fn set_unit(home: &Path, unit: &str, on: bool) -> Result<(), String> {
        if !valid_unit(unit) || plumbing(unit) {
            return Err("Unknown startup entry".into());
        }
        let o = crate::util::run_for("systemctl", &["--user", if on { "enable" } else { "disable" }, unit], crate::util::SCAN_TIMEOUT)?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
        }
        // A package unit vanishes from the list once disabled; remember it.
        if !systemd_dir(home).join(unit).is_file() {
            let file = crate::config::path(home);
            let mut cfg = crate::config::load(&file);
            cfg.disabled_units.retain(|u| u != unit);
            if !on {
                cfg.disabled_units.push(unit.to_string());
            }
            crate::config::save(&file, &cfg).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn set_hypr(home: &Path, rest: &str, on: bool) -> Result<(), String> {
        let (file, cmd) = rest.split_once(':').ok_or("Unknown startup entry")?;
        if !file.ends_with(".conf") || file.contains(['/', '\\']) || file.starts_with('.') {
            return Err("Unknown startup entry".into());
        }
        let path = hypr_dir(home).join(file);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("The Hyprland file is a link, not changed".into());
        }
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let new = hypr_toggle(&text, cmd, on).ok_or("The line changed; scan again")?;
        // Write a copy, then swap it in: a cut-off write never breaks the config.
        let tmp = path.with_extension("conf.headroom-tmp");
        fs::write(&tmp, new).and_then(|_| fs::rename(&tmp, &path)).map_err(|e| e.to_string())
    }

    pub fn set(home: &Path, id: &str, on: bool) -> Result<(), String> {
        if let Some(unit) = id.strip_prefix("unit:") {
            return set_unit(home, unit, on);
        }
        if let Some(rest) = id.strip_prefix("hypr:") {
            return set_hypr(home, rest, on);
        }
        if !safe_file(id) {
            return Err("Unknown startup entry".into());
        }
        let user = user_dir(home).join(id);
        // The user's own copy wins; a system entry gets a user copy that hides it.
        let source = if user.is_file() { user.clone() } else { system_dirs().into_iter().map(|d| d.join(id)).find(|p| p.is_file()).ok_or("Startup entry not found")? };
        if fs::symlink_metadata(&user).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("The autostart file is a link, not changed".into());
        }
        let text = fs::read_to_string(&source).map_err(|e| e.to_string())?;
        fs::create_dir_all(user_dir(home)).map_err(|e| e.to_string())?;
        fs::write(&user, with_hidden(&text, !on)).map_err(|e| e.to_string())
    }
}

/// `launchctl print-disabled gui/<uid>` -> labels that are switched off.
pub fn parse_disabled(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let (label, state) = l.trim().split_once("=>")?;
            let state = state.trim();
            (state == "disabled" || state == "true").then(|| label.trim().trim_matches('"').to_string())
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use crate::util::output;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn uid() -> String {
        output("id", &["-u"]).unwrap_or_default().trim().to_string()
    }

    /// Login items as (name, path) from System Events.
    fn login_items() -> Vec<(String, String)> {
        let script = ["tell application \"System Events\"", "set out to \"\"", "repeat with i in login items", "set out to out & (name of i) & tab & (path of i) & linefeed", "end repeat", "return out", "end tell"];
        let args: Vec<&str> = script.iter().flat_map(|l| ["-e", l]).collect();
        output("osascript", &args)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('\t').map(|(n, p)| (n.to_string(), p.to_string())))
            .collect()
    }

    fn label(plist: &Path) -> Option<(String, String)> {
        let json = output("plutil", &["-convert", "json", "-o", "-", &plist.to_string_lossy()])?;
        let v: serde_json::Value = serde_json::from_str(&json).ok()?;
        let label = v.get("Label")?.as_str()?.to_string();
        let program = v.get("Program").and_then(|p| p.as_str()).map(String::from).or_else(|| {
            v.get("ProgramArguments").and_then(|a| a.get(0)).and_then(|p| p.as_str()).map(String::from)
        });
        Some((label, program.unwrap_or_default()))
    }

    /// Launch agent folders: the user's, the shared one apps install into, and
    /// agents inside apps (macOS shows these as "background items").
    fn agent_plists(home: &Path) -> Vec<PathBuf> {
        let mut dirs = vec![home.join("Library/LaunchAgents"), PathBuf::from("/Library/LaunchAgents")];
        for app in fs::read_dir("/Applications").into_iter().flatten().flatten() {
            dirs.push(app.path().join("Contents/Library/LaunchAgents"));
        }
        dirs.iter()
            .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "plist") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
            .collect()
    }

    /// A plist `set` may act on: one `agent_plists` found.
    fn known_agent(home: &Path, path: &str) -> Option<PathBuf> {
        agent_plists(home).into_iter().find(|p| p.to_string_lossy() == path)
    }

    pub fn list(home: &Path) -> Result<Vec<Entry>, String> {
        let disabled = parse_disabled(&output("launchctl", &["print-disabled", &format!("gui/{}", uid())]).unwrap_or_default());
        // Agents inside apps only run once the app registers them: listed if loaded or switched off.
        let loaded: Vec<String> = output("launchctl", &["list"]).unwrap_or_default().lines().filter_map(|l| l.split('\t').nth(2).map(String::from)).collect();
        let mut out = vec![];
        for plist in agent_plists(home) {
            let Some((label, program)) = label(&plist) else { continue };
            let in_app = plist.starts_with("/Applications");
            let off = disabled.contains(&label);
            if in_app && !off && !loaded.contains(&label) {
                continue;
            }
            if out.iter().any(|e: &Entry| e.name == label) {
                continue;
            }
            let kind = if in_app { "Background item" } else { "Launch agent" };
            out.push(Entry { id: format!("agent:{}", plist.display()), name: label, detail: program, kind, on: !off, admin: false });
        }
        for (name, path) in login_items() {
            out.push(Entry { id: format!("login:{name}"), name, detail: path, kind: "Login item", on: true, admin: false });
        }
        let cfg = crate::config::load(&crate::config::path(home));
        for (name, path) in cfg.disabled_login_items {
            if !out.iter().any(|e| e.id == format!("login:{name}")) {
                out.push(Entry { id: format!("login:{name}"), name, detail: path, kind: "Login item", on: false, admin: false });
            }
        }
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }

    pub fn set(home: &Path, id: &str, on: bool) -> Result<(), String> {
        if let Some(path) = id.strip_prefix("agent:") {
            let plist = known_agent(home, path).ok_or("Unknown startup entry")?;
            let (label, _) = label(&plist).ok_or("Could not read the launch agent")?;
            let domain = format!("gui/{}", uid());
            let target = format!("{domain}/{label}");
            let p = plist.to_string_lossy().into_owned();
            if on {
                output("launchctl", &["enable", &target]).ok_or("launchctl enable failed")?;
                let _ = output("launchctl", &["bootstrap", &domain, &p]);
            } else {
                output("launchctl", &["disable", &target]).ok_or("launchctl disable failed")?;
                let _ = output("launchctl", &["bootout", &domain, &p]);
            }
            return Ok(());
        }
        let name = id.strip_prefix("login:").ok_or("Unknown startup entry")?;
        let file = crate::config::path(home);
        let mut cfg = crate::config::load(&file);
        if on {
            let (_, path) = cfg.disabled_login_items.iter().find(|(n, _)| n == name).cloned().ok_or("Headroom does not know where this app is")?;
            // Names and paths go in as script arguments, never into the script text.
            output("osascript", &["-e", "on run argv", "-e", "tell application \"System Events\" to make login item at end with properties {path:(item 1 of argv), hidden:false}", "-e", "end run", &path])
                .ok_or("Could not add the login item")?;
            cfg.disabled_login_items.retain(|(n, _)| n != name);
        } else {
            let path = login_items().into_iter().find(|(n, _)| n == name).map(|(_, p)| p).ok_or("Login item not found")?;
            output("osascript", &["-e", "on run argv", "-e", "tell application \"System Events\" to delete login item (item 1 of argv)", "-e", "end run", name])
                .ok_or("Could not remove the login item")?;
            cfg.disabled_login_items.push((name.to_string(), path));
        }
        crate::config::save(&file, &cfg).map_err(|e| e.to_string())
    }
}

/// One row of the Windows PowerShell listing.
#[derive(serde::Deserialize)]
struct WinRow {
    scope: String,
    kind: String,
    name: String,
    cmd: String,
    off: bool,
    /// Scheduled tasks: whether changing it needs the admin prompt.
    #[serde(default)]
    admin: Option<bool>,
}

/// Windows listing JSON -> entries. Ids keep the scope so `set` knows the key.
pub fn parse_windows(json: &str) -> Vec<Entry> {
    let rows: Vec<WinRow> = serde_json::from_str::<serde_json::Value>(json.trim())
        .ok()
        .map(|v| if v.is_array() { v } else { serde_json::Value::Array(vec![v]) })
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    rows.into_iter()
        .filter(|r| !r.name.is_empty() && !r.name.contains(['"', '\\']))
        .filter(|r| r.kind != "task" || task_ref(&format!("{}:{}", r.scope, r.name)).is_some())
        .map(|r| {
            let folder = r.kind == "folder";
            let task = r.kind == "task";
            Entry {
                id: format!("{}:{}:{}", r.kind, r.scope, r.name),
                name: if folder { r.name.trim_end_matches(".lnk").to_string() } else { r.name.clone() },
                detail: r.cmd,
                kind: if folder { "Startup folder" } else if task { "Scheduled task" } else { "Run key" },
                on: !r.off,
                admin: r.admin.unwrap_or(r.scope != "HKCU" && r.scope != "user"),
            }
        })
        .collect()
}

/// A scheduled task id's rest ("\\Vendor\\:Updater") -> (folder, name).
pub fn task_ref(rest: &str) -> Option<(&str, &str)> {
    let (path, name) = rest.split_once(':')?;
    let ok = |s: &str| !s.is_empty() && !s.contains(['"', '\n', '\r', '\0']);
    (ok(path) && ok(name) && path.starts_with('\\') && path.ends_with('\\') && !name.contains('\\')).then_some((path, name))
}

/// A PowerShell expression for this text that no character in it can break
/// out of: the text travels as base64 and is decoded by PowerShell. (Quoting
/// is not enough: PowerShell also treats curly quotes as quote marks.)
pub fn ps_text(s: &str) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for c in s.as_bytes().chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            b64.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    format!("([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{b64}')))")
}

/// The PowerShell command that switches a scheduled task on or off.
pub fn task_command(path: &str, name: &str, on: bool) -> String {
    format!("{}-ScheduledTask -TaskPath {} -TaskName {} -EA Stop | Out-Null", if on { "Enable" } else { "Disable" }, ps_text(path), ps_text(name))
}

/// The StartupApproved key for a Windows entry id, and the value name.
pub fn windows_approved(id: &str) -> Option<(&'static str, &str)> {
    let (kind, rest) = id.split_once(':')?;
    let (scope, name) = rest.split_once(':')?;
    let key = match (kind, scope) {
        ("run", "HKCU") => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ("run", "HKLM") => r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ("run", "HKLM32") => r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
        ("folder", "user") => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
        ("folder", "common") => r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
        _ => return None,
    };
    (!name.is_empty() && !name.contains(['"', '\\'])).then_some((key, name))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::util::{output, run_for, SCAN_TIMEOUT};
    use std::path::Path;

    const SCRIPT: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$out=@(); $b='Software\Microsoft\Windows\CurrentVersion'; $ap=$b+'\Explorer\StartupApproved'
foreach($s in @(@('HKCU',"HKCU:\$b\Run","HKCU:\$ap\Run"),@('HKLM',"HKLM:\$b\Run","HKLM:\$ap\Run"),@('HKLM32','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run',"HKLM:\$ap\Run32"))){
 $k=Get-Item -LiteralPath $s[1] -EA SilentlyContinue; if(!$k){continue}; $a=Get-Item -LiteralPath $s[2] -EA SilentlyContinue
 foreach($n in $k.GetValueNames()){ if(!$n){continue}; $v=$null; if($a){$v=$a.GetValue($n)}; $out+=[pscustomobject]@{scope=$s[0];kind='run';name=$n;cmd=[string]$k.GetValue($n);off=[bool]($v -and ($v[0] -band 1))} } }
foreach($f in @(@('user',[Environment]::GetFolderPath('Startup'),"HKCU:\$ap\StartupFolder"),@('common',[Environment]::GetFolderPath('CommonStartup'),"HKLM:\$ap\StartupFolder"))){
 $a=Get-Item -LiteralPath $f[2] -EA SilentlyContinue
 foreach($x in Get-ChildItem -LiteralPath $f[1] -File -EA SilentlyContinue){ if($x.Name -eq 'desktop.ini'){continue}; $v=$null; if($a){$v=$a.GetValue($x.Name)}; $out+=[pscustomobject]@{scope=$f[0];kind='folder';name=$x.Name;cmd=$x.FullName;off=[bool]($v -and ($v[0] -band 1))} } }
$me="$env:USERDOMAIN\$env:USERNAME"
foreach($t in Get-ScheduledTask -EA SilentlyContinue){ if($t.TaskPath -like '\Microsoft\*'){continue}
 if(!($t.Triggers | ? { $_.CimClass.CimClassName -in 'MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger' })){continue}
 $u=[string]$t.Principal.UserId; $out+=[pscustomobject]@{scope=$t.TaskPath;kind='task';name=$t.TaskName;cmd=[string](($t.Actions | % { $_.Execute }) -join ' ');off=($t.State -eq 'Disabled');admin=!($u -eq $env:USERNAME -or $u -eq $me)} }
ConvertTo-Json -InputObject @($out) -Compress"#;

    pub fn list(_home: &Path) -> Result<Vec<Entry>, String> {
        let json = output("powershell", &["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).ok_or("Could not read the startup apps")?;
        let mut out = parse_windows(&json);
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }

    pub fn set(_home: &Path, id: &str, on: bool) -> Result<(), String> {
        if let Some(rest) = id.strip_prefix("task:") {
            let (path, name) = task_ref(rest).ok_or("Unknown startup entry")?;
            let cmd = task_command(path, name, on);
            let o = run_for("powershell", &["-NoProfile", "-NonInteractive", "-Command", &cmd], SCAN_TIMEOUT)?;
            if o.status.success() {
                return Ok(());
            }
            // Tasks of other accounts or of the system: again with the admin prompt.
            return crate::win::run_and_wait("powershell.exe", &format!("-NoProfile -NonInteractive -Command \"{cmd}\""), true);
        }
        let (key, name) = windows_approved(id).ok_or("Unknown startup entry")?;
        // 02... = on, 03... = off: the flag Task Manager writes.
        let data = if on { "020000000000000000000000" } else { "030000000000000000000000" };
        if key.starts_with("HKCU") {
            let o = run_for("reg", &["add", key, "/v", name, "/t", "REG_BINARY", "/d", data, "/f"], SCAN_TIMEOUT)?;
            if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
        } else {
            // Machine-wide entries: reg.exe with the admin prompt. The name was checked for quotes.
            crate::win::run_and_wait("reg.exe", &format!("add \"{key}\" /v \"{name}\" /t REG_BINARY /d {data} /f"), true)
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    use super::*;
    pub fn list(_: &std::path::Path) -> Result<Vec<Entry>, String> {
        Ok(vec![])
    }
    pub fn set(_: &std::path::Path, _: &str, _: bool) -> Result<(), String> {
        Err("Not supported here".into())
    }
}

pub use imp::{list, set};

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "[Desktop Entry]\nName=Syncthing\nExec=syncthing serve\nX-GNOME-Autostart-enabled=true\n[Desktop Action x]\nName=Other\n";

    #[test]
    fn reads_autostart_files() {
        assert_eq!(parse_desktop(FILE, "Hyprland"), Some(("Syncthing".into(), "syncthing serve".into(), true, true)));
        let off = "[Desktop Entry]\nName=A\nExec=a\nHidden=true\n";
        assert_eq!(parse_desktop(off, "").map(|e| e.2), Some(false));
        let gnome_only = "[Desktop Entry]\nName=G\nExec=g\nOnlyShowIn=GNOME;\n";
        assert_eq!(parse_desktop(gnome_only, "Hyprland").map(|e| e.3), Some(false));
        assert_eq!(parse_desktop(gnome_only, "ubuntu:GNOME").map(|e| e.3), Some(true));
        let not_kde = "[Desktop Entry]\nName=K\nExec=k\nNotShowIn=KDE;\n";
        assert_eq!(parse_desktop(not_kde, "KDE").map(|e| e.3), Some(false));
    }

    #[test]
    fn switching_off_and_on_keeps_the_rest_of_the_file() {
        let off = with_hidden(FILE, true);
        assert!(off.contains("Hidden=true") && off.contains("X-GNOME-Autostart-enabled=false"));
        assert!(off.contains("[Desktop Action x]\nName=Other"));
        assert_eq!(parse_desktop(&off, "").map(|e| e.2), Some(false));
        let on = with_hidden(&off, false);
        assert_eq!(parse_desktop(&on, "").map(|e| e.2), Some(true));
        assert_eq!(on.matches("Hidden=").count(), 1);
    }

    #[test]
    fn file_names_systemd_also_runs() {
        assert!(safe_file("syncthing.desktop"));
        // systemd runs renamed files too ("turned off" by hand, still starts).
        assert!(safe_file("surfshark.desktop.disabled") && safe_file("app"));
        assert!(!safe_file("../x.desktop") && !safe_file("a/b.desktop") && !safe_file(".x.desktop"));
        // Backup names systemd skips.
        assert!(!safe_file("x.desktop.bak") && !safe_file("x.desktop~") && !safe_file("x.desktop.dpkg-old"));
    }

    #[test]
    fn user_services() {
        let unit = "[Unit]\nDescription=T3\n[Service]\nExecStart=-/home/u/.t3/t3 run\n[Install]\nWantedBy=default.target\n";
        assert_eq!(parse_unit(unit), ("/home/u/.t3/t3 run".into(), true));
        assert!(!parse_unit("[Service]\nExecStart=x\n[Install]\nWantedBy=sockets.target\n").1);
        assert!(!parse_unit("[Service]\nExecStart=x\n").1);
        assert!(plumbing("pipewire-pulse.service") && plumbing("omarchy-crash-watch.service") && !plumbing("syncthing.service"));
        assert!(valid_unit("syncthing@u.service") && !valid_unit("x.socket") && !valid_unit("-x.service") && !valid_unit("a b.service"));
    }

    #[test]
    fn hyprland_exec_once() {
        let conf = "# exec-once = uwsm-app -- my-service\nexec-once = uwsm-app -- mako\n  exec-once=[workspace 2 silent] /opt/Slack/slack -s\nexec = waybar\n";
        assert_eq!(hypr_execs(conf), vec![("uwsm-app -- mako".into(), true), ("[workspace 2 silent] /opt/Slack/slack -s".into(), true)]);
        let off = hypr_toggle(conf, "[workspace 2 silent] /opt/Slack/slack -s", false).unwrap();
        assert!(off.contains("  # headroom-off: exec-once = [workspace 2 silent] /opt/Slack/slack -s\n"));
        assert!(off.starts_with("# exec-once = uwsm-app -- my-service\nexec-once = uwsm-app -- mako\n") && off.ends_with("exec = waybar\n"));
        assert!(!hypr_execs(&off)[1].1);
        assert_eq!(hypr_toggle(&off, "[workspace 2 silent] /opt/Slack/slack -s", true).unwrap(), conf.replace("exec-once=[", "exec-once = ["));
        assert_eq!(hypr_toggle(conf, "nope", false), None);
        assert_eq!(command_name("uwsm-app -- mako"), "mako");
        assert_eq!(command_name("[workspace 2 silent] /opt/Slack/slack -s"), "slack");
    }

    #[test]
    fn reads_disabled_launch_agents() {
        let text = "disabled services = {\n\t\"com.google.keystone.agent\" => disabled\n\t\"com.spotify.webhelper\" => enabled\n\t\"com.old\" => true\n}\n";
        assert_eq!(parse_disabled(text), vec!["com.google.keystone.agent", "com.old"]);
    }

    #[test]
    fn windows_rows_and_keys() {
        let json = r#"[{"scope":"HKCU","kind":"run","name":"Discord","cmd":"C:\\Users\\u\\Discord.exe","off":false},
                      {"scope":"common","kind":"folder","name":"Tool.lnk","cmd":"C:\\x\\Tool.lnk","off":true},
                      {"scope":"HKCU","kind":"run","name":"Evil\"Name","cmd":"x","off":false}]"#;
        let e = parse_windows(json);
        assert_eq!(e.len(), 2, "names with quotes are skipped");
        assert_eq!((e[0].name.as_str(), e[0].on, e[0].admin), ("Discord", true, false));
        assert_eq!((e[1].name.as_str(), e[1].on, e[1].admin, e[1].kind), ("Tool", false, true, "Startup folder"));
        assert_eq!(windows_approved(&e[0].id), Some((r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run", "Discord")));
        assert_eq!(windows_approved("folder:common:Tool.lnk").map(|k| k.0), Some(r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"));
        assert!(windows_approved("run:HKCU:").is_none() && windows_approved("bogus").is_none());
        let tasks = r#"[{"scope":"\\Mozilla\\","kind":"task","name":"Firefox Background Update","cmd":"C:\\x\\ff.exe","off":true,"admin":false},
                       {"scope":"\\","kind":"task","name":"bad'name","cmd":"x","off":false,"admin":true}]"#;
        let t = parse_windows(tasks);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].kind, t[0].on, t[0].admin), ("Scheduled task", false, false));
        assert_eq!(task_ref(t[0].id.strip_prefix("task:").unwrap()), Some(("\\Mozilla\\", "Firefox Background Update")));
        assert!(task_ref("\\:a\"b").is_none() && task_ref("Mozilla:x").is_none());
        // Names reach PowerShell as base64 only, whatever they contain.
        assert_eq!(ps_text("Man"), "([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('TWFu')))");
        assert!(ps_text("Ma").contains("'TWE='") && ps_text("M").contains("'TQ=='"));
        assert!(ps_text("Firefox Background Update\u{2019}\u{e9}").contains("'RmlyZWZveCBCYWNrZ3JvdW5kIFVwZGF0ZeKAmcOp'"));
        let evil = task_command("\\", "x\u{2019}; Remove-Item C:\\ -Recurse; \u{2019}", false);
        assert!(!evil.contains("Remove-Item") && !evil.contains('\u{2019}') && evil.starts_with("Disable-ScheduledTask -TaskPath "));
        // A single row comes back as an object.
        assert_eq!(parse_windows(r#"{"scope":"HKCU","kind":"run","name":"A","cmd":"a","off":false}"#).len(), 1);
    }
}
