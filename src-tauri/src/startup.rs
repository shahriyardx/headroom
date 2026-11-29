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
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }

    pub fn set(home: &Path, id: &str, on: bool) -> Result<(), String> {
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
    use std::path::Path;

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

    pub fn list(home: &Path) -> Result<Vec<Entry>, String> {
        let disabled = parse_disabled(&output("launchctl", &["print-disabled", &format!("gui/{}", uid())]).unwrap_or_default());
        let mut out = vec![];
        for e in fs::read_dir(home.join("Library/LaunchAgents")).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if !file.ends_with(".plist") || file.starts_with('.') {
                continue;
            }
            if let Some((label, program)) = label(&e.path()) {
                let on = !disabled.contains(&label);
                out.push(Entry { id: format!("agent:{file}"), name: label, detail: program, kind: "Launch agent", on, admin: false });
            }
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
        if let Some(file) = id.strip_prefix("agent:") {
            if file.contains('/') || !file.ends_with(".plist") {
                return Err("Unknown startup entry".into());
            }
            let plist = home.join("Library/LaunchAgents").join(file);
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
        .map(|r| {
            let folder = r.kind == "folder";
            Entry {
                id: format!("{}:{}:{}", r.kind, r.scope, r.name),
                name: if folder { r.name.trim_end_matches(".lnk").to_string() } else { r.name.clone() },
                detail: r.cmd,
                kind: if folder { "Startup folder" } else { "Run key" },
                on: !r.off,
                admin: r.scope != "HKCU" && r.scope != "user",
            }
        })
        .collect()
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
ConvertTo-Json -InputObject @($out) -Compress"#;

    pub fn list(_home: &Path) -> Result<Vec<Entry>, String> {
        let json = output("powershell", &["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).ok_or("Could not read the startup apps")?;
        let mut out = parse_windows(&json);
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }

    pub fn set(_home: &Path, id: &str, on: bool) -> Result<(), String> {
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
        // A single row comes back as an object.
        assert_eq!(parse_windows(r#"{"scope":"HKCU","kind":"run","name":"A","cmd":"a","off":false}"#).len(), 1);
    }
}
