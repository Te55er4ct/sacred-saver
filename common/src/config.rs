//! Settings, read from `~/.config/sacred-saver.conf`.

use crate::scenes::{self, SCENES};
use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Whether to appear on the desktop, and over the lock screen.
    pub desktop: bool,
    pub lock_screen: bool,
    pub desktop_delay: f64,
    pub lock_delay: f64,
    pub brightness: f64,
    pub scene_seconds: f64,
    /// Positions in [`SCENES`]; never empty.
    pub scenes: Vec<usize>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            desktop: true,
            lock_screen: true,
            desktop_delay: 180.0,
            lock_delay: 30.0,
            brightness: 0.45,
            scene_seconds: 75.0,
            scenes: (0..SCENES.len()).collect(),
        }
    }
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

pub const FILE_NAME: &str = "sacred-saver.conf";

pub fn folder() -> PathBuf {
    home().join(".config")
}

const KEYS: [&str; 7] =
    ["desktop", "desktop_delay", "lock_screen", "lock_delay", "brightness", "scene_seconds", "scenes"];
const HEADER: &str = "# Sacred Saver settings. Changes apply straight away.\n";

impl Config {
    pub fn load() -> Self {
        let text = std::fs::read(folder().join(FILE_NAME)).unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&text))
    }

    pub fn save(&self) -> io::Result<()> {
        // follow a link, so a config kept in a dotfiles folder stays there
        let path = folder().join(FILE_NAME);
        let path = path.canonicalize().unwrap_or(path);
        let old = match std::fs::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => HEADER.into(),
            Err(e) => return Err(e),
        };
        std::fs::create_dir_all(folder())?;
        // write beside it and swap, so a crash cannot leave half a file
        let new = path.with_extension("conf.new");
        std::fs::write(&new, self.updated(&old))?;
        std::fs::rename(&new, &path)
    }

    /// `text` with this config's values in it. Comments and anything
    /// unrecognised stay as they were.
    fn updated(&self, text: &str) -> String {
        let on_off = |b| if b { "on" } else { "off" }.to_string();
        let scenes = if self.scenes.len() == SCENES.len() {
            "all".to_string()
        } else {
            self.scenes.iter().map(|i| SCENES[*i].key).collect::<Vec<_>>().join(", ")
        };
        let mut left = vec![
            ("desktop", on_off(self.desktop)),
            ("desktop_delay", self.desktop_delay.to_string()),
            ("lock_screen", on_off(self.lock_screen)),
            ("lock_delay", self.lock_delay.to_string()),
            ("brightness", self.brightness.to_string()),
            ("scene_seconds", self.scene_seconds.to_string()),
            ("scenes", scenes),
        ];
        let mut out = String::new();
        for line in text.lines() {
            let (body, comment) = line.find('#').map_or((line, ""), |i| line.split_at(i));
            let key = body.split_once('=').map(|(k, _)| k.trim());
            match key.and_then(|k| left.iter().position(|(name, _)| *name == k)) {
                Some(i) => {
                    let (name, value) = left.remove(i);
                    let line = format!("{name:<13} = {value:<6} {comment}");
                    out.push_str(line.trim_end());
                }
                // a repeat of a key already written would override it
                None if key.is_some_and(|k| KEYS.contains(&k)) => continue,
                None => out.push_str(line),
            }
            out.push('\n');
        }
        for (name, value) in left {
            out.push_str(&format!("{name:<13} = {value}\n"));
        }
        out
    }

    /// Unknown keys, unreadable values and out-of-range values are ignored,
    /// so a typo falls back to the default rather than breaking the saver.
    pub fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            let Some((key, value)) = line.split_once('=') else { continue };
            let switch = match value.trim() {
                "on" | "yes" | "true" => Some(true),
                "off" | "no" | "false" => Some(false),
                _ => None,
            };
            match (key.trim(), switch) {
                ("desktop", Some(on)) => cfg.desktop = on,
                ("lock_screen", Some(on)) => cfg.lock_screen = on,
                _ => {}
            }
            if key.trim() == "scenes" {
                let mut chosen: Vec<_> = value.split(',').filter_map(|s| scenes::find(s.trim())).collect();
                chosen.sort_unstable();
                chosen.dedup();
                if !chosen.is_empty() {
                    cfg.scenes = chosen;
                }
                continue;
            }
            let Ok(v) = value.trim().parse::<f64>() else { continue };
            // a day is a generous ceiling, and keeps the idle timers in range
            let delay = (5.0..=86_400.0).contains(&v);
            match key.trim() {
                "desktop_delay" if delay => cfg.desktop_delay = v,
                "lock_delay" if delay => cfg.lock_delay = v,
                "brightness" if v > 0.0 && v <= 1.0 => cfg.brightness = v,
                "scene_seconds" if (15.0..=86_400.0).contains(&v) => cfg.scene_seconds = v,
                _ => {}
            }
        }
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_config_from_the_c_version() {
        let cfg = Config::parse(include_str!("../testdata/sacred-saver.conf"));
        let want = Config { brightness: 0.3, ..Config::default() };
        assert_eq!(cfg, want);
    }

    #[test]
    fn bad_values_keep_the_defaults() {
        let cfg = Config::parse(
            "desktop_delay = 1\nlock_delay = NaN\nbrightness = 7\nscene_seconds = soon\nnonsense\ncolour = 3\n# brightness = 0.1",
        );
        assert_eq!(cfg, Config::default());
        assert_eq!(Config::parse("lock_delay = inf"), Config::default());
    }

    #[test]
    fn chooses_scenes() {
        assert_eq!(Config::parse("scenes = golden, flower,golden, typo").scenes, [0, 8]);
        assert_eq!(Config::parse("scenes = typo").scenes.len(), SCENES.len());
        assert_eq!(Config::parse("scenes = all").scenes.len(), SCENES.len());
    }

    #[test]
    fn saving_keeps_comments_and_reads_back_the_same() {
        let old = include_str!("../testdata/sacred-saver.conf");
        let cfg = Config {
            desktop: false,
            lock_delay: 60.0,
            brightness: 0.35,
            scenes: vec![2, 5],
            ..Config::parse(old)
        };
        let new = cfg.updated(&format!("{old}brightness = 0.9\nmine = 1\n"));
        assert_eq!(Config::parse(&new), cfg);
        assert!(new.contains("# seconds idle before it appears on the lock screen") && new.contains("mine = 1"));
        assert_eq!(cfg.updated(&new), new, "saving again changes nothing");
        assert_eq!(Config::parse(&Config::default().updated(HEADER)), Config::default());
    }

    #[test]
    fn spacing_and_comments_do_not_matter() {
        let cfg = Config::parse("  brightness=0.2# dim\n\tlock_delay   =  60   ");
        assert_eq!((cfg.brightness, cfg.lock_delay), (0.2, 60.0));
    }
}
