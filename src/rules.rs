use crate::model::{Reason, Risk};
use crate::util::ago;

pub const IDLE_DAYS: u64 = 14;

pub struct Facts {
    pub has_git: bool,
    pub idle_days: u64,
    pub dirty: bool,
    pub in_use: bool,
}

/// Every check, passing or failing, in display order.
pub fn fact_reasons(f: &Facts) -> Vec<Reason> {
    let idle = f.idle_days >= IDLE_DAYS;
    let first = match (f.has_git, idle) {
        (true, true) => Reason::ok(format!("No commits in {} days", f.idle_days)),
        (true, false) => Reason::bad(format!("Last commit {}", ago(f.idle_days))),
        (false, true) => Reason::ok(format!("No changes in {} days", f.idle_days)),
        (false, false) => Reason::bad(format!("Last changed {}", ago(f.idle_days))),
    };
    let mut r = vec![first];
    if f.has_git {
        r.push(if f.dirty {
            Reason::bad("Has unsaved changes in git")
        } else {
            Reason::ok("No unsaved changes in git")
        });
    }
    if f.in_use {
        r.push(Reason::bad("An app is running in this folder"));
    } else if cfg!(not(windows)) {
        // Windows cannot tell which folders running apps use, so it makes no claim.
        r.push(Reason::ok("No running app uses this folder"));
    }
    r
}

/// A project folder is safe only when every check passes. `.turbo` is always safe.
pub fn classify(folder: &str, f: &Facts) -> (Risk, Vec<Reason>) {
    if folder == ".turbo" {
        return (Risk::Safe, vec![Reason::ok("Turborepo rebuilds this cache on the next build")]);
    }
    let reasons = fact_reasons(f);
    let risk = if reasons.iter().all(|r| r.ok) { Risk::Safe } else { Risk::Review };
    (risk, reasons)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(idle_days: u64, dirty: bool, in_use: bool) -> Facts {
        Facts { has_git: true, idle_days, dirty, in_use }
    }

    #[test]
    fn turbo_is_always_safe() {
        let (risk, reasons) = classify(".turbo", &f(0, true, true));
        assert_eq!(risk, Risk::Safe);
        assert_eq!(reasons, vec![Reason::ok("Turborepo rebuilds this cache on the next build")]);
    }

    #[test]
    fn idle_clean_unused_is_safe() {
        let (risk, reasons) = classify("node_modules", &f(41, false, false));
        assert_eq!(risk, Risk::Safe);
        assert_eq!(
            reasons,
            vec![
                Reason::ok("No commits in 41 days"),
                Reason::ok("No unsaved changes in git"),
                Reason::ok("No running app uses this folder"),
            ]
        );
    }

    #[test]
    fn recent_commit_needs_review() {
        let (risk, reasons) = classify(".next", &f(3, false, false));
        assert_eq!(risk, Risk::Review);
        assert_eq!(reasons[0], Reason::bad("Last commit 3 days ago"));
    }

    #[test]
    fn dirty_tree_needs_review() {
        let (risk, reasons) = classify("node_modules", &f(41, true, false));
        assert_eq!(risk, Risk::Review);
        assert_eq!(reasons[1], Reason::bad("Has unsaved changes in git"));
    }

    #[test]
    fn running_app_needs_review() {
        let (risk, reasons) = classify(".venv", &f(41, false, true));
        assert_eq!(risk, Risk::Review);
        assert_eq!(reasons[2], Reason::bad("An app is running in this folder"));
    }

    #[test]
    fn fourteen_days_is_the_boundary() {
        assert_eq!(classify("target", &f(14, false, false)).0, Risk::Safe);
        assert_eq!(classify("target", &f(13, false, false)).0, Risk::Review);
    }

    #[test]
    fn without_git_uses_change_wording() {
        let facts = Facts { has_git: false, idle_days: 20, dirty: false, in_use: false };
        let (risk, reasons) = classify("node_modules", &facts);
        assert_eq!(risk, Risk::Safe);
        assert_eq!(
            reasons,
            vec![Reason::ok("No changes in 20 days"), Reason::ok("No running app uses this folder")]
        );
    }
}
