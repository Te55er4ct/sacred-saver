//! What the desktop is doing, and what the screensaver should do about it.

use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Desktop,
    LockScreen,
}

/// COSMIC's lock screen keeps `cosmic-greeter-<session>.lock` in the runtime
/// folder for as long as the session is locked.
pub fn locked() -> bool {
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else { return false };
    let id = std::env::var("XDG_SESSION_ID").ok().filter(|s| !s.is_empty());
    locked_in(Path::new(&dir), id.as_deref())
}

fn locked_in(dir: &Path, session: Option<&str>) -> bool {
    if let Some(id) = session {
        return dir.join(format!("cosmic-greeter-{id}.lock")).exists();
    }
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("cosmic-greeter-") && name.ends_with(".lock")
        })
    })
}

/// Browsers report video through media controls, not to idle timers, so ask.
pub fn media_playing() -> bool {
    Command::new("timeout")
        .args(["2", "playerctl", "-a", "status"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.starts_with("Playing")))
}

pub struct Situation {
    pub locked: bool,
    pub idle_lock: bool,
    pub idle_desktop: bool,
    pub on_desktop: bool,
    /// Wanted by the user, and supported by the desktop.
    pub on_lock: bool,
    pub dismissed: bool,
    pub showing: Option<Place>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Decision {
    pub hide: bool,
    pub show: Option<Place>,
}

pub fn decide(s: &Situation) -> Decision {
    let here = if s.locked { Place::LockScreen } else { Place::Desktop };
    let hide = s.showing.is_some_and(|at| s.dismissed || at != here);
    let due = match here {
        Place::LockScreen => s.idle_lock && s.on_lock,
        Place::Desktop => s.idle_desktop && s.on_desktop,
    };
    let free = s.showing.is_none() || hide;
    Decision { hide, show: (free && due).then_some(here) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn situation() -> Situation {
        Situation {
            locked: false,
            idle_lock: false,
            idle_desktop: false,
            on_desktop: true,
            on_lock: true,
            dismissed: false,
            showing: None,
        }
    }

    #[test]
    fn appears_only_after_the_right_delay() {
        // the short lock-screen timer alone must not trigger it on the desktop
        let s = Situation { idle_lock: true, ..situation() };
        assert_eq!(decide(&s), Decision { hide: false, show: None });
        let s = Situation { idle_lock: true, idle_desktop: true, ..situation() };
        assert_eq!(decide(&s).show, Some(Place::Desktop));
        let s = Situation { locked: true, idle_lock: true, ..situation() };
        assert_eq!(decide(&s).show, Some(Place::LockScreen));
    }

    #[test]
    fn never_covers_the_lock_screen_without_support() {
        let s = Situation {
            locked: true, idle_lock: true, idle_desktop: true, on_lock: false, ..situation()
        };
        assert_eq!(decide(&s).show, None);
    }

    #[test]
    fn can_be_turned_off_in_each_place() {
        let s = Situation { idle_lock: true, idle_desktop: true, on_desktop: false, ..situation() };
        assert_eq!(decide(&s).show, None);
        assert_eq!(decide(&Situation { locked: true, ..s }).show, Some(Place::LockScreen));
    }

    #[test]
    fn activity_hides_it() {
        let s = Situation { dismissed: true, showing: Some(Place::Desktop), ..situation() };
        assert_eq!(decide(&s), Decision { hide: true, show: None });
    }

    #[test]
    fn moves_when_the_session_locks_or_unlocks() {
        let s = Situation { locked: true, idle_lock: true, showing: Some(Place::Desktop), ..situation() };
        assert_eq!(decide(&s), Decision { hide: true, show: Some(Place::LockScreen) });
        let s = Situation { showing: Some(Place::LockScreen), ..situation() };
        assert_eq!(decide(&s), Decision { hide: true, show: None });
    }

    #[test]
    fn stays_up_while_idle() {
        let s = Situation { idle_lock: true, idle_desktop: true, showing: Some(Place::Desktop), ..situation() };
        assert_eq!(decide(&s), Decision { hide: false, show: None });
    }

    #[test]
    fn finds_the_lock_file() {
        let dir = std::env::temp_dir().join(format!("sacred-saver-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!locked_in(&dir, None));
        std::fs::write(dir.join("cosmic-greeter-7.lock"), "").unwrap();
        assert!(locked_in(&dir, Some("7")));
        assert!(!locked_in(&dir, Some("8")));
        assert!(locked_in(&dir, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
