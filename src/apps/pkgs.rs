//! The system package tool: pacman (Arch), dpkg and apt (Debian, Ubuntu, Mint)
//! or rpm (Fedora, openSUSE). Every query here runs without root; only the
//! removal line runs in the admin batch, and it refuses to take other packages
//! along (`pacman -Rn`, `dpkg -r`, `rpm -e`), just like the checks here do.

use crate::util::{on_path, output, run_for, SCAN_TIMEOUT};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tool {
    Pacman,
    Dpkg,
    Rpm,
}

impl Tool {
    /// The tool this system uses. Arch can have dpkg or rpm installed as extras,
    /// and Ubuntu can have rpm, so the order matters.
    pub fn current() -> Option<Tool> {
        static TOOL: OnceLock<Option<Tool>> = OnceLock::new();
        *TOOL.get_or_init(|| {
            if on_path("pacman") {
                Some(Tool::Pacman)
            } else if on_path("dpkg-query") {
                Some(Tool::Dpkg)
            } else if on_path("rpm") {
                Some(Tool::Rpm)
            } else {
                None
            }
        })
    }

    /// The name people know, shown before the package name ("apt · vlc").
    pub fn label(self) -> &'static str {
        match self {
            Tool::Pacman => "pacman",
            Tool::Dpkg => "apt",
            Tool::Rpm => "rpm",
        }
    }

    /// The app kind the app list shows a tag for.
    pub fn kind(self) -> &'static str {
        match self {
            Tool::Pacman => "package",
            Tool::Dpkg => "deb",
            Tool::Rpm => "rpm",
        }
    }

    /// Names of all installed packages.
    pub fn installed(self) -> Vec<String> {
        let o = match self {
            Tool::Pacman => output("pacman", &["-Qq"]),
            Tool::Dpkg => output("dpkg-query", &["-W", "-f=${Package}\n"]),
            Tool::Rpm => output("rpm", &["-qa", "--qf", "%{NAME}\n"]),
        };
        o.unwrap_or_default().lines().map(String::from).collect()
    }

    /// The package that installed this file.
    pub fn owner(self, path: &Path) -> Option<String> {
        let ask = |p: &str| match self {
            Tool::Pacman => output("pacman", &["-Qqo", p]).map(|s| s.trim().to_string()),
            Tool::Dpkg => output("dpkg-query", &["-S", p]).and_then(|s| parse_dpkg_owner(&s)),
            Tool::Rpm => output("rpm", &["-qf", "--qf", "%{NAME}\n", p]).and_then(|s| s.lines().next().map(String::from)),
        }
        .filter(|s| !s.is_empty() && !s.contains(' '));
        let p = path.to_string_lossy();
        // Debian lists some files as /bin/x while the system finds /usr/bin/x.
        ask(&p).or_else(|| p.strip_prefix("/usr").filter(|r| r.starts_with("/bin/") || r.starts_with("/sbin/") || r.starts_with("/lib")).and_then(ask))
    }

    /// Installed size, and why it must stay (other packages need it).
    pub fn info(self, pkg: &str) -> (u64, Option<String>) {
        let needed = |by: Vec<String>| (!by.is_empty()).then(|| format!("Needed by {}", by.join(", ")));
        match self {
            Tool::Pacman => {
                let (size, by) = crate::apps::linux::parse_qi(&output("pacman", &["-Qi", pkg]).unwrap_or_default());
                (size, needed(by))
            }
            Tool::Dpkg => {
                let kib: u64 = output("dpkg-query", &["-W", "-f=${Installed-Size}", pkg]).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                // A simulation: apt says what removing it would take along.
                let sim = output_any("apt-get", &["-s", "remove", pkg]);
                (kib * 1024, parse_apt_sim(&sim, pkg))
            }
            Tool::Rpm => {
                let size = output("rpm", &["-q", "--qf", "%{SIZE}", pkg]).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                (size, needed(parse_rpm_test(&output_any("rpm", &["-e", "--test", pkg]))))
            }
        }
    }

    /// The package's files, one per line.
    pub fn files(self, pkg: &str) -> Option<String> {
        match self {
            Tool::Pacman => output("pacman", &["-Qlq", pkg]),
            Tool::Dpkg => output("dpkg-query", &["-L", pkg]),
            Tool::Rpm => output("rpm", &["-ql", pkg]),
        }
    }

    /// The admin command that removes the packages given as `"$@"`. Each one
    /// fails rather than remove a package something else still needs.
    pub fn remove_line(self) -> &'static str {
        match self {
            Tool::Pacman => r#"pacman -Rn --noconfirm "$@""#,
            Tool::Dpkg => r#"dpkg -r "$@""#,
            Tool::Rpm => r#"rpm -e "$@""#,
        }
    }
}

/// stdout and stderr of a command that may fail (a failed check still says why).
fn output_any(cmd: &str, args: &[&str]) -> String {
    run_for(cmd, args, SCAN_TIMEOUT)
        .map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
        .unwrap_or_default()
}

/// `dpkg -S` output -> the owning package ("vlc-bin:amd64: /usr/bin/vlc" -> "vlc-bin").
pub fn parse_dpkg_owner(text: &str) -> Option<String> {
    let line = text.lines().find(|l| !l.starts_with("diversion "))?;
    let (pkgs, _) = line.split_once(": ")?;
    let first = pkgs.split(", ").next()?;
    Some(first.split(':').next()?.to_string())
}

/// `apt-get -s remove PKG` -> why it must stay: other packages it would take
/// along, or apt refusing (essential packages, broken states).
pub fn parse_apt_sim(text: &str, pkg: &str) -> Option<String> {
    if text.lines().any(|l| l.starts_with("E:")) {
        return Some("Needed by the system".into());
    }
    let others: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|l| l.split_whitespace().next())
        .map(|n| n.split(':').next().unwrap_or(n))
        .filter(|n| *n != pkg)
        .collect();
    (!others.is_empty()).then(|| format!("Needed by {}", others.join(", ")))
}

/// `rpm -e --test PKG` -> the installed packages that need it, by name.
pub fn parse_rpm_test(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in text.lines() {
        let Some(nvra) = l.split("needed by (installed) ").nth(1) else { continue };
        // name-version-release.arch -> name (names can contain dashes).
        let nvr = nvra.trim().rsplit_once('.').map_or(nvra.trim(), |(a, _)| a);
        let name = nvr.rsplitn(3, '-').nth(2).unwrap_or(nvr).to_string();
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpkg_owner() {
        assert_eq!(parse_dpkg_owner("gzip: /bin/gzip\n").as_deref(), Some("gzip"));
        assert_eq!(parse_dpkg_owner("libc6:amd64: /lib/x86_64-linux-gnu/libc.so.6\n").as_deref(), Some("libc6"));
        assert_eq!(parse_dpkg_owner("diversion by dash from: /bin/sh\ndash: /bin/sh\n").as_deref(), Some("dash"));
        assert_eq!(parse_dpkg_owner("vlc-bin, vlc-data: /usr/share/x\n").as_deref(), Some("vlc-bin"));
        assert_eq!(parse_dpkg_owner(""), None);
    }

    #[test]
    fn apt_simulation() {
        assert_eq!(parse_apt_sim("NOTE: This is only a simulation!\nRemv gzip [1.12-1]\n", "gzip"), None);
        assert_eq!(
            parse_apt_sim("Remv vlc-plugin-qt [3.0]\nRemv vlc:amd64 [3.0]\nRemv libvlc5 [3.0]\n", "libvlc5").as_deref(),
            Some("Needed by vlc-plugin-qt, vlc")
        );
        assert_eq!(parse_apt_sim("E: Error, pkgProblemResolver::Resolve generated breaks\n", "libc6").as_deref(), Some("Needed by the system"));
    }

    #[test]
    fn rpm_dependents() {
        let t = "error: Failed dependencies:\n\tgzip is needed by (installed) cracklib-2.9.11-6.fc41.x86_64\n\
                 \tlibacl.so.1()(64bit) is needed by (installed) shadow-utils-2:4.15.1-12.fc41.x86_64\n\
                 \tx is needed by (installed) shadow-utils-2:4.15.1-12.fc41.x86_64\n";
        assert_eq!(parse_rpm_test(t), vec!["cracklib", "shadow-utils"]);
        assert!(parse_rpm_test("").is_empty());
    }

    #[test]
    fn removal_never_takes_other_packages() {
        assert!(Tool::Pacman.remove_line().contains("-Rn") && !Tool::Pacman.remove_line().contains("-Rns"));
        assert_eq!(Tool::Dpkg.remove_line(), r#"dpkg -r "$@""#);
        assert_eq!(Tool::Rpm.remove_line(), r#"rpm -e "$@""#);
    }
}
