//! The scenes, and which one is on screen when.

use std::time::{SystemTime, UNIX_EPOCH};

pub struct Scene {
    /// Used in the config file, so do not rename.
    pub key: &'static str,
    pub name: &'static str,
}

const fn scene(key: &'static str, name: &'static str) -> Scene {
    Scene { key, name }
}

/// The order must match the switch in `assets/sacred.glsl`.
pub const SCENES: [Scene; 11] = [
    scene("flower", "Flower of Life"),
    scene("metatron", "Metatron's Cube"),
    scene("sunflower", "Sunflower"),
    scene("julia", "Julia Set"),
    scene("pi", "Digits of Pi"),
    scene("sri_yantra", "Sri Yantra"),
    scene("torus", "Tube Torus"),
    scene("solids", "Platonic Solids"),
    scene("golden", "Golden Spiral"),
    scene("stars", "Islamic Stars"),
    scene("quasicrystal", "Quasicrystal"),
];

pub fn find(key: &str) -> Option<usize> {
    SCENES.iter().position(|s| s.key == key)
}

/// A shuffled round of the chosen scenes, repeated for as long as needed.
pub struct Playlist(Vec<usize>);

impl Playlist {
    pub fn shuffled(chosen: &[usize]) -> Self {
        let mut seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        let mut list = chosen.to_vec();
        for i in (1..list.len()).rev() {
            // xorshift: plenty for choosing pictures
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            list.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        Self(list)
    }

    /// Which scene is on after `seconds`, and for how long it has been on.
    pub fn at(&self, seconds: f64, scene_seconds: f64) -> (usize, f64) {
        let round = (seconds / scene_seconds) as usize;
        let scene = self.0.get(round % self.0.len().max(1)).copied().unwrap_or(0);
        (scene, seconds % scene_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_plays_each_chosen_scene_once() {
        let list = Playlist::shuffled(&[1, 4, 7, 10]);
        let mut seen: Vec<_> = (0..4).map(|i| list.at(f64::from(i) * 20.0 + 3.0, 20.0)).collect();
        assert!(seen.iter().all(|(_, t)| (t - 3.0).abs() < 1e-9));
        assert_eq!(list.at(83.0, 20.0).0, seen[0].0, "then it starts again");
        seen.sort_by_key(|s| s.0);
        assert_eq!(seen.iter().map(|s| s.0).collect::<Vec<_>>(), [1, 4, 7, 10]);
    }

    #[test]
    fn keys_are_unique_and_match_the_artwork() {
        for (i, s) in SCENES.iter().enumerate() {
            assert_eq!(find(s.key), Some(i));
        }
        let art = include_str!("../../assets/sacred.glsl");
        let branches = art.matches("break;").count() - art.matches(") break;").count();
        assert_eq!(branches, SCENES.len());
    }
}
