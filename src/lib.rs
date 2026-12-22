//! Platform-independent configuration, folder reconciliation and shuffle policy.
use std::{collections::BTreeMap, path::PathBuf, time::SystemTime};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub folder: PathBuf,
    pub minutes: u32,
    pub fullscreen_pause: bool,
    pub paused: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            folder: PathBuf::new(),
            minutes: 60,
            fullscreen_pause: false,
            paused: false,
        }
    }
}
impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut config = Self::default();
        let mut seen = Vec::new();
        for line in text.lines().filter(|line| !line.is_empty()) {
            let (key, value) = line.split_once('=').ok_or("Expected key=value")?;
            if seen.contains(&key) {
                return Err(format!("Duplicate setting: {key}"));
            }
            seen.push(key);
            match key {
                "folder" => config.folder = value.into(),
                "minutes" => {
                    config.minutes = value
                        .parse()
                        .ok()
                        .filter(|v| (1..=10080).contains(v))
                        .ok_or("Interval must be 1..10080 minutes")?
                }
                "fullscreen_pause" => {
                    config.fullscreen_pause = value.parse().map_err(|_| "Expected true or false")?
                }
                "paused" => config.paused = value.parse().map_err(|_| "Expected true or false")?,
                _ => return Err(format!("Unknown setting: {key}")),
            }
        }
        Ok(config)
    }
    pub fn encode(&self) -> Result<String, String> {
        let folder = self.folder.to_str().ok_or("Folder is not Unicode")?;
        if folder.contains(['\r', '\n', '\0']) {
            return Err("Invalid folder name".into());
        }
        Ok(format!(
            "folder={folder}\nminutes={}\nfullscreen_pause={}\npaused={}\n",
            self.minutes, self.fullscreen_pause, self.paused
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub length: u64,
    pub modified: Option<SystemTime>,
}

const NOT_ENOUGH: &str = "Not enough usable images for every monitor";

#[derive(Default)]
pub struct Collection {
    files: BTreeMap<PathBuf, Stamp>,
    bad: BTreeMap<PathBuf, Stamp>,
    remaining: Vec<PathBuf>,
    random: u64,
}
impl Collection {
    pub fn new(seed: u64) -> Self {
        Self {
            random: seed,
            ..Self::default()
        }
    }
    pub fn reconcile(&mut self, files: BTreeMap<PathBuf, Stamp>) {
        self.bad
            .retain(|path, stamp| files.get(path) == Some(stamp));
        self.remaining
            .retain(|path| files.get(path) == self.files.get(path) && !self.bad.contains_key(path));
        // New or repaired files join the current cycle; unchanged consumed files do not.
        for (path, stamp) in &files {
            if self.files.get(path) != Some(stamp) && !self.bad.contains_key(path) {
                self.remaining.push(path.clone());
            }
        }
        self.files = files;
        self.shuffle();
    }
    fn shuffle(&mut self) {
        for i in (1..self.remaining.len()).rev() {
            // SplitMix64: shuffle randomness, never used for security.
            self.random = self.random.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = self.random;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^= z >> 31;
            let j = (z % (i as u64 + 1)) as usize;
            self.remaining.swap(i, j);
        }
    }
    pub fn reject(&mut self, path: &PathBuf) {
        if let Some(stamp) = self.files.get(path) {
            self.bad.insert(path.clone(), *stamp);
        }
        self.remaining.retain(|p| p != path);
    }
    /// Make a rejected image eligible again from the next cycle.
    pub fn release(&mut self, path: &PathBuf) {
        self.bad.remove(path);
    }
    /// Return the valid, unapplied members of a failed plan.
    pub fn return_unapplied(&mut self, plan: Vec<PathBuf>) {
        for path in plan {
            if self.files.contains_key(&path)
                && !self.bad.contains_key(&path)
                && !self.remaining.contains(&path)
            {
                self.remaining.push(path);
            }
        }
    }
    pub fn available(&self) -> usize {
        self.files.len() - self.bad.len()
    }
    pub fn total(&self) -> usize {
        self.files.len()
    }
    /// Does not consume anything if there are too few usable files.
    /// At a cycle boundary deferred duplicates stay in the next bag.
    pub fn assign(&mut self, monitors: usize) -> Result<Vec<PathBuf>, String> {
        if monitors > self.available() {
            return Err(NOT_ENOUGH.into());
        }
        let mut result = Vec::with_capacity(monitors);
        while result.len() < monitors {
            result.push(self.draw(&result)?);
        }
        Ok(result)
    }
    /// Take one image that is not already in the plan.
    pub fn draw(&mut self, plan: &[PathBuf]) -> Result<PathBuf, String> {
        if self.remaining.is_empty() {
            self.remaining = self
                .files
                .keys()
                .filter(|p| !self.bad.contains_key(*p))
                .cloned()
                .collect();
            self.shuffle();
        }
        let index = self
            .remaining
            .iter()
            .rposition(|p| !plan.contains(p))
            .ok_or(NOT_ENOUGH)?;
        Ok(self.remaining.remove(index))
    }
}

pub fn supported(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        [
            "jpg", "jpeg", "jpe", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic",
            "heif", "avif",
        ]
        .iter()
        .any(|ext| e.eq_ignore_ascii_case(ext))
    })
}
pub fn scan(folder: &std::path::Path) -> std::io::Result<BTreeMap<PathBuf, Stamp>> {
    let mut result = BTreeMap::new();
    for entry in std::fs::read_dir(folder)? {
        let Ok(entry) = entry else {
            continue;
        };
        if !supported(&entry.path()) || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                result.insert(
                    entry.path(),
                    Stamp {
                        length: meta.len(),
                        modified: meta.modified().ok(),
                    },
                );
            }
        }
    }
    Ok(result)
}

/// Physical screen coordinates; negative origins and portrait monitors are valid.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
pub fn covers_monitor(window: Bounds, monitor: Bounds) -> bool {
    monitor.right > monitor.left
        && monitor.bottom > monitor.top
        && window.right > window.left
        && window.bottom > window.top
        && window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_fullscreen_bounds_cover_any_monitor_arrangement() {
        for monitor in [
            Bounds {
                left: -2560,
                top: 0,
                right: 0,
                bottom: 1440,
            },
            Bounds {
                left: 0,
                top: -1920,
                right: 1080,
                bottom: 0,
            },
            Bounds {
                left: 0,
                top: 0,
                right: 3840,
                bottom: 2160,
            },
        ] {
            assert!(covers_monitor(monitor, monitor));
            let inset = Bounds {
                right: monitor.right - 1,
                ..monitor
            };
            assert!(!covers_monitor(inset, monitor));
            let bigger = Bounds {
                left: monitor.left - 20,
                bottom: monitor.bottom + 20,
                ..monitor
            };
            assert!(covers_monitor(bigger, monitor));
        }
    }
    #[test]
    fn invalid_or_dpi_virtualized_rectangles_do_not_claim_fullscreen() {
        let physical = Bounds {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        assert!(!covers_monitor(
            Bounds {
                right: 2560,
                bottom: 1440,
                ..physical
            },
            physical
        ));
        let empty = Bounds {
            right: 0,
            bottom: 0,
            ..physical
        };
        assert!(!covers_monitor(empty, physical));
        assert!(!covers_monitor(physical, empty));
    }
    fn files(n: usize) -> BTreeMap<PathBuf, Stamp> {
        (0..n)
            .map(|i| {
                (
                    format!("image{i}.jpg").into(),
                    Stamp {
                        length: 1,
                        modified: None,
                    },
                )
            })
            .collect()
    }
    #[test]
    fn config_roundtrip_unicode_and_equals() {
        let c = Config {
            folder: "pictures/日本=a".into(),
            minutes: 30,
            fullscreen_pause: true,
            paused: true,
        };
        assert_eq!(Config::parse(&c.encode().unwrap()).unwrap(), c);
        assert_eq!(Config::parse("").unwrap(), Config::default());
        assert_eq!(
            Config::parse("\u{feff}minutes=60\n").unwrap(),
            Config::default()
        );
    }
    #[test]
    fn config_rejects_malformed() {
        for input in [
            "minutes=0",
            "minutes=10081",
            "minutes=-1",
            "minutes=a",
            "paused=yes",
            "unknown=x",
            "folder=a\nfolder=b",
            "no equals",
        ] {
            assert!(Config::parse(input).is_err(), "{input}");
        }
        let c = Config {
            folder: "bad\npath".into(),
            ..Config::default()
        };
        assert!(c.encode().is_err());
    }
    #[test]
    fn zero_one_many_monitors_and_exhaustion() {
        let mut c = Collection::new(42);
        c.reconcile(files(12));
        assert!(c.assign(0).unwrap().is_empty());
        let mut seen = Vec::new();
        for n in [1, 3, 4, 4] {
            let batch = c.assign(n).unwrap();
            for p in batch {
                assert!(!seen.contains(&p));
                seen.push(p);
            }
        }
        assert_eq!(seen.len(), 12);
        assert!(c.assign(13).is_err());
    }
    #[test]
    fn distinct_across_cycle_boundary() {
        for seed in 0..100 {
            let mut c = Collection::new(seed);
            c.reconcile(files(5));
            for _ in 0..30 {
                let mut batch = c.assign(3).unwrap();
                batch.sort();
                batch.dedup();
                assert_eq!(batch.len(), 3);
            }
        }
    }
    #[test]
    fn additions_removals_repair_mid_bag() {
        let mut c = Collection::new(1);
        let mut f = files(4);
        c.reconcile(f.clone());
        let used = c.assign(1).unwrap().pop().unwrap();
        let vanished: PathBuf = "image1.jpg".into();
        f.remove(&vanished);
        c.reconcile(f.clone());
        let bad: PathBuf = "image2.jpg".into();
        c.reject(&bad);
        c.reconcile(f.clone());
        assert_eq!(c.available(), 2);
        f.get_mut(&bad).unwrap().length = 2;
        c.reconcile(f.clone());
        assert_eq!(c.available(), 3);
        f.insert(
            "added.png".into(),
            Stamp {
                length: 4,
                modified: None,
            },
        );
        c.reconcile(f);
        for _ in 0..5 {
            assert!(!c.assign(4).unwrap().contains(&vanished));
        }
        assert!(c.files.contains_key(&used) || used == vanished);
    }
    #[test]
    fn failed_preflight_preserves_unshown_valid_images() {
        let mut c = Collection::new(17);
        c.reconcile(files(6));
        let plan = c.assign(3).unwrap();
        let bad = plan[0].clone();
        c.reject(&bad);
        c.return_unapplied(plan);
        let next = c.assign(5).unwrap();
        assert_eq!(next.len(), 5);
        assert!(!next.contains(&bad));
        let mut unique = next;
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 5);
    }
    #[test]
    fn unchanged_reconciliation_does_not_replay_consumed_images() {
        let mut c = Collection::new(37);
        c.reconcile(files(8));
        let first = c.assign(3).unwrap();
        c.reconcile(files(8));
        let rest = c.assign(5).unwrap();
        assert!(rest.iter().all(|p| !first.contains(p)));
    }
    #[test]
    fn changed_images_join_the_cycle_once() {
        let mut c = Collection::new(5);
        c.reconcile(files(6));
        c.assign(2).unwrap();
        let mut changed = files(6);
        for stamp in changed.values_mut() {
            stamp.length = 2;
        }
        c.reconcile(changed);
        let mut cycle: Vec<_> = (0..6).flat_map(|_| c.assign(1).unwrap()).collect();
        cycle.sort();
        cycle.dedup();
        assert_eq!(cycle.len(), 6);
    }
    #[test]
    fn supported_extensions() {
        for name in [
            "a.jpg", "a.JPEG", "a.jpe", "a.jfif", "a.png", "a.bmp", "a.gif", "a.tif", "a.tiff",
            "a.webp", "a.heic", "a.heif", "a.avif",
        ] {
            assert!(supported(name.as_ref()), "{name}");
        }
        for name in ["a.txt", "a.svg", "jpg"] {
            assert!(!supported(name.as_ref()), "{name}");
        }
    }
    #[test]
    fn all_bad_or_no_images_leave_plan_unchanged() {
        let mut c = Collection::new(0);
        assert!(c.assign(1).is_err());
        c.reconcile(files(1));
        c.reject(&"image0.jpg".into());
        assert!(c.assign(1).is_err());
        assert!(c.assign(0).unwrap().is_empty());
    }
    #[test]
    fn file_scan_and_missing_folder() {
        let dir = std::env::temp_dir().join(format!("stillshift-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("corrupt.JPG"), b"not an image").unwrap();
        std::fs::write(dir.join("ignored.txt"), b"text").unwrap();
        assert_eq!(scan(&dir).unwrap().len(), 1); // Decoding belongs to Windows WIC validation.
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(scan(&dir).is_err());
    }
}
