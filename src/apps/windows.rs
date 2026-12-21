//! Windows apps: the "Apps & features" list (registry Uninstall keys) and the
//! folders apps leave in AppData. The rules below are pure and tested on any OS;
//! `scan` itself only exists on Windows.

use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// One Uninstall registry entry.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    /// Registry path, e.g. `HKEY_CURRENT_USER\Software\...\Uninstall\Key`.
    pub key: String,
    /// Installed for this user only (HKCU): no admin prompt needed.
    pub per_user: bool,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub uninstall: String,
    pub location: String,
    pub icon: String,
    pub size_kb: u64,
    /// The app's icon as a PNG data URL (made by the PowerShell script).
    pub png: Option<String>,
}

/// PowerShell output (`Get-ItemProperty ... | ConvertTo-Json`) -> the apps a
/// person installed: no system components, updates or entries without an uninstaller.
pub fn parse_entries(json: &str) -> Vec<Entry> {
    let Ok(v) = serde_json::from_str::<Value>(json.trim()) else { return vec![] };
    let list = match v {
        Value::Array(a) => a,
        obj @ Value::Object(_) => vec![obj],
        _ => vec![],
    };
    list.iter()
        .filter_map(|o| {
            let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
            let n = |k: &str| o.get(k).and_then(Value::as_u64).unwrap_or(0);
            let name = s("DisplayName");
            let uninstall = s("UninstallString");
            let release = s("ReleaseType").to_lowercase();
            if name.is_empty()
                || uninstall.is_empty()
                || n("SystemComponent") == 1
                || !s("ParentKeyName").is_empty()
                || release.contains("update")
                || release.contains("hotfix")
            {
                return None;
            }
            let path = s("PSPath");
            let key = path.split("::").nth(1).unwrap_or(&path).to_string();
            Some(Entry {
                per_user: key.starts_with("HKEY_CURRENT_USER"),
                key,
                name,
                version: s("DisplayVersion"),
                publisher: s("Publisher"),
                uninstall,
                location: s("InstallLocation").trim_matches('"').to_string(),
                icon: s("DisplayIcon"),
                size_kb: n("EstimatedSize"),
                // Only base64 text: the value goes straight into an <img src>.
                png: Some(s("Icon"))
                    .filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c)))
                    .map(|b| format!("data:image/png;base64,{b}")),
            })
        })
        .collect()
}

/// An UninstallString -> (program, arguments as one string).
/// `"C:\Program Files\X\unins000.exe" /S`, `C:\Program Files\X\uninstall.exe`
/// (unquoted, with spaces) and `MsiExec.exe /I{GUID}` all work. MsiExec's `/I`
/// (repair) becomes `/X` (remove).
pub fn split_command(cmd: &str) -> Option<(String, String)> {
    let cmd = cmd.trim();
    let (program, rest) = if let Some(q) = cmd.strip_prefix('"') {
        let end = q.find('"')?;
        (&q[..end], &q[end + 1..])
    } else if let Some(i) = cmd.to_lowercase().find(".exe") {
        cmd.split_at(i + 4)
    } else {
        cmd.split_once(' ').unwrap_or((cmd, ""))
    };
    let program = program.trim();
    if program.is_empty() {
        return None;
    }
    let mut args = rest.trim().to_string();
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program).to_lowercase();
    if (file == "msiexec.exe" || file == "msiexec") && args.len() >= 2 && args[..2].eq_ignore_ascii_case("/i") {
        args.replace_range(..2, "/X");
    }
    Some((program.to_string(), args))
}

/// Last part of a Windows path (`C:\a\Code.exe` -> `Code.exe`), on any OS.
fn file_name(p: &str) -> &str {
    p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or("")
}

/// The program in a DisplayIcon value (`"C:\a\Code.exe",0` -> `Code.exe`), if any.
fn icon_exe(icon: &str) -> Option<&str> {
    let f = file_name(icon.split(',').next().unwrap_or("").trim().trim_matches('"'));
    f.to_lowercase().ends_with(".exe").then_some(f)
}

/// Apps Headroom never removes.
pub fn locked_reason(name: &str, publisher: &str) -> Option<String> {
    let n = name.to_lowercase();
    if n == "headroom" || publisher.eq_ignore_ascii_case("shahriyardx") {
        Some("This is Headroom".into())
    } else if n.contains("webview2") {
        Some("Headroom and other apps need it".into())
    } else if n.contains("microsoft edge") {
        Some("Part of Windows".into())
    } else if ["microsoft visual c++", "microsoft .net", "windows software development kit", "windows sdk", "windows app runtime", "windows desktop runtime"]
        .iter()
        .any(|r| n.contains(r))
    {
        Some("Other apps need it".into())
    } else {
        None
    }
}

/// Generic names that never prove a folder belongs to one app.
pub const GENERIC: &[&str] = &[
    "app", "apps", "bin", "launcher", "update", "updater", "uninstall", "uninst", "unins000", "setup", "install", "installer", "helper",
    "microsoft", "google", "packages", "programs", "temp", "crashdumps", "npm", "npm-cache", "pip", "uv", "nuget", "yarn", "local",
    "roaming", "locallow", "windows", "common files", "publishers", "virtualstore", "comms", "connecteddevicesplatform", "d3dscache",
];

/// Names that may name an app's folders: its display name (without a trailing
/// `(x64 en-US)`), its install folder's name and its main program's name.
/// Lower-case, at least 3 letters, never generic.
pub fn candidate_names(e: &Entry) -> Vec<String> {
    let mut raw = vec![e.name.clone()];
    if let Some(i) = e.name.find(" (") {
        raw.push(e.name[..i].to_string());
    }
    if !e.location.is_empty() {
        raw.push(file_name(&e.location).to_string());
    }
    if let Some(exe) = icon_exe(&e.icon) {
        raw.push(exe[..exe.len() - 4].to_string());
    }
    let mut out: Vec<String> = raw
        .into_iter()
        .map(|n| n.trim().to_lowercase())
        .filter(|n| n.len() >= 3 && !GENERIC.contains(&n.as_str()) && !n.contains(['\\', '/']) && n != "." && n != "..")
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Leftover folders in AppData named exactly like the app (also `Publisher\Name`),
/// skipping names other apps share (`others`) and the install folder itself,
/// which the uninstaller removes. Returns (path, is_cache): always data on Windows.
pub fn win_leftovers(home: &Path, e: &Entry, others: &[String]) -> Vec<(PathBuf, bool)> {
    let names: Vec<String> = candidate_names(e).into_iter().filter(|n| !others.contains(n)).collect();
    let publisher = e.publisher.to_lowercase();
    let install = (!e.location.is_empty()).then(|| PathBuf::from(&e.location));
    let mut out = vec![];
    for root in ["AppData\\Roaming", "AppData\\Local", "AppData\\LocalLow"] {
        let root = home.join(root);
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for d in rd.flatten() {
            if !d.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let n = d.file_name().to_string_lossy().to_lowercase();
            if names.contains(&n) {
                out.push(d.path());
            } else if n.len() >= 3 && n == publisher && !GENERIC.contains(&n.as_str()) {
                // Publisher\Name: only the app's own folder inside the publisher's.
                for sub in fs::read_dir(d.path()).into_iter().flatten().flatten() {
                    let sn = sub.file_name().to_string_lossy().to_lowercase();
                    if sub.file_type().map(|t| t.is_dir()).unwrap_or(false) && names.contains(&sn) {
                        out.push(sub.path());
                    }
                }
            }
        }
    }
    out.retain(|p| install.as_ref().is_none_or(|i| !p.starts_with(i) && !i.starts_with(p)));
    out.into_iter().map(|p| (p, false)).collect()
}

/// Whether the app runs now: a running program's file name matches one of the
/// app's programs (its main program, or any `.exe` directly in its install folder).
pub fn is_running(e: &Entry, running: &HashSet<String>) -> bool {
    let mut exes: Vec<String> = icon_exe(&e.icon).map(str::to_lowercase).into_iter().collect();
    if !e.location.is_empty() {
        for f in fs::read_dir(&e.location).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().to_lowercase();
            if n.ends_with(".exe") && !n.starts_with("unins") {
                exes.push(n);
            }
        }
    }
    exes.iter().any(|x| running.contains(x))
}

/// `tasklist /fo csv /nh` -> lower-case program file names.
pub fn parse_tasklist(text: &str) -> HashSet<String> {
    text.lines().filter_map(|l| l.split("\",").next()).map(|n| n.trim_matches('"').to_lowercase()).filter(|n| !n.is_empty()).collect()
}

#[cfg(windows)]
// Icon: the DisplayIcon file ("C:\a\app.exe,0" or an .ico) as base64 PNG, or null.
const SCRIPT: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Drawing; function ic($v) { try { $p = ($v -replace ',\s*-?\d+$', '').Trim('"', ' '); if (-not $p -or -not (Test-Path -LiteralPath $p -PathType Leaf)) { return $null }; $i = if ($p -like '*.ico') { New-Object Drawing.Icon($p, 64, 64) } else { [Drawing.Icon]::ExtractAssociatedIcon($p) }; $m = New-Object IO.MemoryStream; $i.ToBitmap().Save($m, [Drawing.Imaging.ImageFormat]::Png); [Convert]::ToBase64String($m.ToArray()) } catch { $null } }; $k='HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*','HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'; Get-ItemProperty $k -ErrorAction SilentlyContinue | Select-Object PSPath,DisplayName,DisplayVersion,Publisher,UninstallString,InstallLocation,DisplayIcon,EstimatedSize,SystemComponent,ParentKeyName,ReleaseType,@{n='Icon';e={ic $_.DisplayIcon}} | ConvertTo-Json -Compress"#;

#[cfg(windows)]
pub fn scan(home: &Path, seen: &std::sync::Mutex<HashSet<(u64, u64)>>) -> Vec<crate::model::Item> {
    use crate::model::Action;
    use crate::util::{dir_size, output};
    use rayon::prelude::*;
    use std::collections::HashMap;

    let json = output("powershell", &["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).unwrap_or_default();
    let mut entries = parse_entries(&json);
    // The same app can be listed twice (64- and 32-bit keys): keep the first.
    let mut seen_names = HashSet::new();
    entries.retain(|e| seen_names.insert((e.name.to_lowercase(), e.version.clone())));
    let running = parse_tasklist(&output("tasklist", &["/fo", "csv", "/nh"]).unwrap_or_default());

    let mut claims: HashMap<String, usize> = HashMap::new();
    for e in &entries {
        for n in candidate_names(e) {
            *claims.entry(n).or_default() += 1;
        }
    }
    let shared: Vec<String> = claims.into_iter().filter(|(_, c)| *c > 1).map(|(n, _)| n).collect();

    let mut items: Vec<_> = entries
        .par_iter()
        .filter_map(|e| {
            let (program, args) = split_command(&e.uninstall)?;
            let loc = PathBuf::from(&e.location);
            let size = if !e.location.is_empty() && loc.is_dir() { dir_size(&loc, seen) } else { e.size_kb * 1024 };
            let mut meta = vec!["App".to_string()];
            meta.extend([e.publisher.clone(), e.version.clone()].into_iter().filter(|s| !s.is_empty()));
            Some(super::build(
                super::Spec {
                    id_path: PathBuf::from(&e.key),
                    name: e.name.clone(),
                    meta: meta.join(" · "),
                    kind: "win",
                    app_desc: "runs the app's uninstaller",
                    action: Action::Uninstall(program, args, !e.per_user),
                    size,
                    locked: locked_reason(&e.name, &e.publisher),
                    running: is_running(e, &running),
                    package: false,
                    review_app: false,
                    icon: e.png.clone(),
                },
                win_leftovers(home, e, &shared),
                seen,
            ))
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"[
      {"PSPath":"Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\7-Zip","DisplayName":"7-Zip 24.08 (x64)","DisplayVersion":"24.08","Publisher":"Igor Pavlov","UninstallString":"\"C:\\Program Files\\7-Zip\\Uninstall.exe\"","InstallLocation":"C:\\Program Files\\7-Zip\\","DisplayIcon":"C:\\Program Files\\7-Zip\\7zFM.exe","EstimatedSize":5800,"Icon":"iVBORw0KGgo="},
      {"PSPath":"Microsoft.PowerShell.Core\\Registry::HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{771FD6B0}_is1","DisplayName":"Microsoft Visual Studio Code (User)","Publisher":"Microsoft Corporation","UninstallString":"\"C:\\Users\\u\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe\"","InstallLocation":"C:\\Users\\u\\AppData\\Local\\Programs\\Microsoft VS Code\\","DisplayIcon":"C:\\Users\\u\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe"},
      {"PSPath":"x::HKEY_LOCAL_MACHINE\\...\\KB123","DisplayName":"Security Update for X","UninstallString":"msiexec /x{A}","ReleaseType":"Security Update"},
      {"PSPath":"x::HKEY_LOCAL_MACHINE\\...\\Sys","DisplayName":"Driver","UninstallString":"x.exe","SystemComponent":1},
      {"PSPath":"x::HKEY_LOCAL_MACHINE\\...\\Child","DisplayName":"Child","UninstallString":"x.exe","ParentKeyName":"Office"},
      {"PSPath":"x::HKEY_LOCAL_MACHINE\\...\\NoUninstall","DisplayName":"Half"}
    ]"#;

    #[test]
    fn reads_installed_apps_and_skips_system_parts_and_updates() {
        let e = parse_entries(JSON);
        assert_eq!(e.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["7-Zip 24.08 (x64)", "Microsoft Visual Studio Code (User)"]);
        assert!(!e[0].per_user && e[1].per_user);
        assert_eq!(e[0].key, r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\Uninstall\7-Zip");
        assert_eq!(e[0].size_kb, 5800);
        assert_eq!(e[0].png.as_deref(), Some("data:image/png;base64,iVBORw0KGgo="));
        assert_eq!(e[1].png, None, "no icon");
        // A single app comes back as an object, not a list.
        let one = parse_entries(r#"{"DisplayName":"One","UninstallString":"a.exe","Icon":"x\" onerror=\"y"}"#);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].png, None, "only base64 becomes an image");
        assert!(parse_entries("").is_empty());
    }

    #[test]
    fn splits_uninstall_commands() {
        let s = |c: &str| split_command(c).unwrap();
        assert_eq!(s(r#""C:\Program Files\7-Zip\Uninstall.exe""#), (r"C:\Program Files\7-Zip\Uninstall.exe".into(), "".into()));
        assert_eq!(s(r#""C:\a b\unins000.exe" /SILENT"#), (r"C:\a b\unins000.exe".into(), "/SILENT".into()));
        assert_eq!(s(r"C:\Program Files\App\uninstall.exe --remove"), (r"C:\Program Files\App\uninstall.exe".into(), "--remove".into()));
        assert_eq!(s("MsiExec.exe /I{1234-ABCD}"), ("MsiExec.exe".into(), "/X{1234-ABCD}".into()));
        assert_eq!(s("MsiExec.exe /X{1234-ABCD}"), ("MsiExec.exe".into(), "/X{1234-ABCD}".into()));
        assert!(split_command("").is_none());
        assert!(split_command("\"unterminated").is_none());
    }

    #[test]
    fn runtimes_webview_and_headroom_are_locked() {
        assert!(locked_reason("Microsoft Visual C++ 2015-2022 Redistributable (x64)", "Microsoft Corporation").is_some());
        assert!(locked_reason("Microsoft Edge WebView2 Runtime", "Microsoft Corporation").is_some());
        assert!(locked_reason("Headroom", "shahriyardx").is_some());
        assert!(locked_reason("7-Zip 24.08 (x64)", "Igor Pavlov").is_none());
    }

    #[test]
    fn leftovers_match_exact_names_and_never_the_install_folder() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let roaming = h.join("AppData\\Roaming");
        let local = h.join("AppData\\Local");
        let vscode = local.join("Programs").join("Microsoft VS Code");
        let pavlov = roaming.join("Igor Pavlov");
        for d in [roaming.join("Code"), roaming.join("Codecs"), vscode.clone(), pavlov.join("7-Zip"), pavlov.join("Other"), local.join("Google")] {
            fs::create_dir_all(d).unwrap();
        }
        let e = parse_entries(JSON);
        let mut vs = e[1].clone();
        vs.location = vscode.display().to_string();
        let found: Vec<PathBuf> = win_leftovers(h, &vs, &[]).into_iter().map(|(p, _)| p).collect();
        assert_eq!(found, vec![roaming.join("Code")], "Code.exe names AppData\\Roaming\\Code; install folder and look-alikes are skipped");

        let zip = &e[0];
        let found: Vec<PathBuf> = win_leftovers(h, zip, &[]).into_iter().map(|(p, _)| p).collect();
        assert_eq!(found, vec![pavlov.join("7-Zip")]);
        // A name another app also uses is shared.
        assert!(win_leftovers(h, &vs, &["code".into()]).is_empty());
    }

    #[test]
    fn candidate_names_are_never_generic_or_paths() {
        let e = Entry { name: "Setup".into(), icon: r"C:\x\app.exe,0".into(), location: r"C:\Program Files\..\".into(), ..Default::default() };
        assert!(candidate_names(&e).is_empty());
    }

    #[test]
    fn running_check_uses_program_names() {
        let e = parse_entries(JSON);
        let running = parse_tasklist("\"Code.exe\",\"1234\",\"Console\",\"1\",\"90,000 K\"\r\n\"explorer.exe\",\"4\",\"Console\",\"1\",\"1 K\"\r\n");
        assert!(running.contains("code.exe"));
        assert!(is_running(&e[1], &running));
        assert!(!is_running(&e[0], &running));
    }
}
