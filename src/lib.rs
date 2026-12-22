//! Platform-independent configuration, folder reconciliation and shuffle policy.
use std::{collections::BTreeMap, path::PathBuf, time::SystemTime};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub folder: PathBuf,
    pub minutes: u32,
    pub fullscreen_pause: bool,
    pub paused: bool,
    pub fit: Fit,
    pub monitors: BTreeMap<String, PathBuf>,
    pub resolutions: BTreeMap<Resolution, PathBuf>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            folder: PathBuf::new(),
            minutes: 60,
            fullscreen_pause: false,
            paused: false,
            fit: Fit::Fill,
            monitors: BTreeMap::new(),
            resolutions: BTreeMap::new(),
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
                "fit" => config.fit = Fit::parse(value)?,
                _ if key.starts_with("monitor.") => {
                    let id = decode_key(&key[8..])?;
                    if id.is_empty() {
                        return Err("Empty monitor identifier".into());
                    }
                    if config.monitors.insert(id, value.into()).is_some() {
                        return Err("Duplicate monitor rule".into());
                    }
                }
                _ if key.starts_with("resolution.") => {
                    if config
                        .resolutions
                        .insert(Resolution::parse(&key[11..])?, value.into())
                        .is_some()
                    {
                        return Err("Duplicate resolution rule".into());
                    }
                }
                _ => return Err(format!("Unknown setting: {key}")),
            }
        }
        config.encode()?;
        Ok(config)
    }
    pub fn encode(&self) -> Result<String, String> {
        fn folder(path: &std::path::Path) -> Result<&str, String> {
            let value = path.to_str().ok_or("Folder is not Unicode")?;
            if value.contains(['\r', '\n', '\0']) {
                return Err("Invalid folder name".into());
            }
            Ok(value)
        }
        let mut result = format!(
            "folder={}\nminutes={}\nfullscreen_pause={}\npaused={}\nfit={}\n",
            folder(&self.folder)?,
            self.minutes,
            self.fullscreen_pause,
            self.paused,
            self.fit.name()
        );
        for (id, path) in &self.monitors {
            result.push_str(&format!("monitor.{}={}\n", encode_key(id), folder(path)?));
        }
        for (resolution, path) in &self.resolutions {
            result.push_str(&format!(
                "resolution.{}={}\n",
                resolution.name(),
                folder(path)?
            ));
        }
        Ok(result)
    }
    /// Disconnected monitor rules remain in this map; enumeration never removes them.
    pub fn folder_for(&self, monitor: &str, resolution: Resolution) -> &std::path::Path {
        self.monitors
            .get(monitor)
            .or_else(|| self.resolutions.get(&resolution))
            .map(PathBuf::as_path)
            .unwrap_or(&self.folder)
    }
    pub fn folders(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.folder)
            .chain(self.monitors.values())
            .chain(self.resolutions.values())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
}
impl Fit {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Fit => "fit",
            Self::Stretch => "stretch",
            Self::Center => "center",
        }
    }
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "fill" => Ok(Self::Fill),
            "fit" => Ok(Self::Fit),
            "stretch" => Ok(Self::Stretch),
            "center" => Ok(Self::Center),
            _ => Err("Unknown picture fit".into()),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}
impl Resolution {
    pub fn parse(value: &str) -> Result<Self, String> {
        let (w, h) = value.split_once('x').ok_or("Use widthxheight")?;
        let width = w
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0 && *v <= 65535)
            .ok_or("Invalid width")?;
        let height = h
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0 && *v <= 65535)
            .ok_or("Invalid height")?;
        Ok(Self { width, height })
    }
    pub fn name(self) -> String {
        format!("{}x{}", self.width, self.height)
    }
}
// Encode identifiers rather than treating '=' or line breaks inside a device path as settings syntax.
fn encode_key(value: &str) -> String {
    value
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn decode_key(value: &str) -> Result<String, String> {
    if value.len() % 2 != 0 || !value.is_ascii() {
        return Err("Invalid monitor identifier".into());
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&value[i..i + 2], 16)
                .map_err(|_| "Invalid monitor identifier".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    String::from_utf8(bytes).map_err(|_| "Invalid monitor identifier".into())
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
    pub fn files_contains(&self, path: &std::path::Path) -> bool {
        self.files.contains_key(path)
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
        if !self.remaining.iter().any(|p| !plan.contains(p)) {
            let deferred = std::mem::take(&mut self.remaining);
            self.remaining = self
                .files
                .keys()
                .filter(|p| !self.bad.contains_key(*p) && !deferred.contains(p))
                .cloned()
                .collect();
            self.shuffle();
            // Leave excluded members in the next cycle, without discarding alternatives.
            self.remaining.extend(deferred);
        }
        let index = self
            .remaining
            .iter()
            .rposition(|p| !plan.contains(p))
            .ok_or(NOT_ENOUGH)?;
        Ok(self.remaining.remove(index))
    }
}

/// One shuffle bag per distinct, normalized folder. The caller supplies file identity
/// (Windows volume + file index) so hard links and differently cased paths also collide.
#[derive(Default)]
pub struct Folders {
    pub bags: BTreeMap<PathBuf, Collection>,
}
impl Folders {
    pub fn resolve(
        &self,
        config: &Config,
        monitor: &str,
        resolution: Resolution,
    ) -> (PathBuf, bool) {
        let rule = config.folder_for(monitor, resolution);
        if rule != config.folder && !self.bags.get(rule).is_some_and(|bag| bag.available() > 0) {
            (config.folder.clone(), true)
        } else {
            (rule.to_owned(), false)
        }
    }
    pub fn plan(
        &mut self,
        folders: &[PathBuf],
        identity: impl Fn(&std::path::Path) -> String,
    ) -> Result<Vec<PathBuf>, String> {
        self.plan_reserved(folders, &[], identity)
    }
    pub fn plan_reserved(
        &mut self,
        folders: &[PathBuf],
        shown: &[PathBuf],
        identity: impl Fn(&std::path::Path) -> String,
    ) -> Result<Vec<PathBuf>, String> {
        let mut choices = Vec::new();
        for (index, folder) in folders.iter().enumerate() {
            if let Some(path) = shown.get(index) {
                choices.push(vec![(identity(path), path.clone())]);
                continue;
            }
            let bag = self.bags.get_mut(folder).ok_or(NOT_ENOUGH)?;
            if bag.remaining.is_empty() {
                bag.remaining = bag
                    .files
                    .keys()
                    .filter(|p| !bag.bad.contains_key(*p))
                    .cloned()
                    .collect();
                bag.shuffle();
            }
            let mut candidates: Vec<PathBuf> = bag.remaining.iter().rev().cloned().collect();
            // Cross-monitor exclusions can require an early cycle boundary.
            candidates.extend(
                bag.files
                    .keys()
                    .filter(|p| !bag.bad.contains_key(*p) && !bag.remaining.contains(p))
                    .cloned(),
            );
            choices.push(
                candidates
                    .into_iter()
                    .map(|p| (identity(&p), p))
                    .collect::<Vec<_>>(),
            );
        }
        fn place(
            i: usize,
            choices: &[Vec<(String, PathBuf)>],
            owners: &mut BTreeMap<String, usize>,
            selected: &mut [Option<PathBuf>],
            visited: &mut Vec<usize>,
        ) -> bool {
            if visited.contains(&i) {
                return false;
            }
            visited.push(i);
            for (key, path) in &choices[i] {
                if let Some(previous) = owners.get(key).copied() {
                    if !place(previous, choices, owners, selected, visited) {
                        continue;
                    }
                }
                owners.insert(key.clone(), i);
                selected[i] = Some(path.clone());
                return true;
            }
            false
        }
        let mut owners = BTreeMap::new();
        let mut selected = vec![None; folders.len()];
        let mut unique = true;
        for i in 0..folders.len() {
            if !place(i, &choices, &mut owners, &mut selected, &mut Vec::new()) {
                unique = false;
            }
        }
        if !unique {
            // Only cross-folder duplicates are permissible when a unique assignment
            // does not exist; a shared folder still requires distinct images.
            for i in 0..folders.len() {
                if selected[i].is_some() {
                    continue;
                }
                selected[i] = choices[i]
                    .iter()
                    .find(|(key, _)| {
                        !(0..folders.len()).any(|j| {
                            folders[j] == folders[i]
                                && selected[j].as_ref().is_some_and(|p| identity(p) == *key)
                        })
                    })
                    .map(|(_, path)| path.clone());
                if selected[i].is_none() {
                    return Err(NOT_ENOUGH.into());
                }
            }
        }
        let result: Vec<_> = selected
            .into_iter()
            .collect::<Option<_>>()
            .ok_or(NOT_ENOUGH)?;
        for (folder, path) in folders.iter().zip(&result).skip(shown.len()) {
            let bag = self.bags.get_mut(folder).unwrap();
            if !bag.remaining.contains(path) {
                let deferred = std::mem::take(&mut bag.remaining);
                bag.remaining = bag
                    .files
                    .keys()
                    .filter(|p| !bag.bad.contains_key(*p) && !deferred.contains(p))
                    .cloned()
                    .collect();
                bag.shuffle();
                bag.remaining.extend(deferred);
            }
            bag.remaining.retain(|p| p != path);
        }
        Ok(result)
    }
    pub fn return_plan(&mut self, folders: &[PathBuf], plan: Vec<PathBuf>) {
        for (folder, path) in folders.iter().zip(plan) {
            if let Some(bag) = self.bags.get_mut(folder) {
                bag.return_unapplied(vec![path]);
            }
        }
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
    fn duplicate_logical_rules_and_invalid_values_are_rejected() {
        for text in [
            "monitor.4a=a\nmonitor.4A=b",
            "resolution.01920x1080=a\nresolution.1920x1080=b",
            "fit=span",
            "folder=bad\0path",
            "monitor.0=folder",
            "resolution.0x1080=folder",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }
    #[test]
    fn failed_global_matching_still_avoids_duplicates_in_other_folders() {
        let mut folders = Folders::default();
        for (name, paths) in [
            ("a", vec!["a/same.jpg"]),
            ("b", vec!["b/same.jpg"]),
            ("c", vec!["c/same.jpg", "c/alternative.jpg"]),
        ] {
            let mut bag = Collection::new(1);
            bag.reconcile(
                paths
                    .into_iter()
                    .map(|p| {
                        (
                            p.into(),
                            Stamp {
                                length: 1,
                                modified: None,
                            },
                        )
                    })
                    .collect(),
            );
            folders.bags.insert(name.into(), bag);
        }
        let identity = |p: &std::path::Path| p.file_name().unwrap().to_string_lossy().to_string();
        for _ in 0..4 {
            let plan = folders
                .plan(&["a".into(), "b".into(), "c".into()], identity)
                .unwrap();
            assert_eq!(identity(&plan[2]), "alternative.jpg");
        }
    }
    #[test]
    fn retries_reserve_already_shown_images_and_do_not_consume_them_twice() {
        let mut folders = Folders::default();
        let mut bag = Collection::new(2);
        bag.reconcile(files(3));
        folders.bags.insert("shared".into(), bag);
        let rules = vec!["shared".into(); 2];
        let first = folders.plan(&rules, |p| p.display().to_string()).unwrap();
        folders.bags.get_mut(&rules[1]).unwrap().reject(&first[1]);
        let next = folders
            .plan_reserved(&rules, &first[..1], |p| p.display().to_string())
            .unwrap();
        assert_eq!(next[0], first[0]);
        assert_ne!(next[0], next[1]);
        assert_ne!(first[1], next[1]);
    }
    #[test]
    fn old_settings_default_to_fill_and_keep_working() {
        let config = Config::parse(
            "folder=C:\\Wallpapers\nminutes=60\nfullscreen_pause=false\npaused=false\n",
        )
        .unwrap();
        assert_eq!(config.fit, Fit::Fill);
        assert!(config.monitors.is_empty());
        assert!(config.resolutions.is_empty());
        assert_eq!(Config::parse(&config.encode().unwrap()).unwrap(), config);
    }
    #[test]
    fn rule_precedence_orientation_and_disconnected_monitor_roundtrip() {
        let mut config = Config {
            folder: "default".into(),
            ..Config::default()
        };
        let landscape = Resolution::parse("3840x2160").unwrap();
        let portrait = Resolution::parse("2160x3840").unwrap();
        config.resolutions.insert(landscape, "landscape".into());
        config
            .monitors
            .insert("stable=device/path".into(), "monitor".into());
        assert_eq!(
            config.folder_for("stable=device/path", landscape),
            std::path::Path::new("monitor")
        );
        assert_eq!(
            config.folder_for("other", landscape),
            std::path::Path::new("landscape")
        );
        assert_eq!(
            config.folder_for("other", portrait),
            std::path::Path::new("default")
        );
        // Enumeration of a disconnected device does not participate in serialization.
        assert_eq!(Config::parse(&config.encode().unwrap()).unwrap(), config);
    }
    #[test]
    fn missing_and_empty_overrides_fall_back_to_default() {
        let resolution = Resolution::parse("2560x1440").unwrap();
        let mut config = Config {
            folder: "default".into(),
            ..Config::default()
        };
        config.monitors.insert("device".into(), "missing".into());
        config.resolutions.insert(resolution, "empty".into());
        let mut folders = Folders::default();
        folders.bags.insert("empty".into(), Collection::new(1));
        for id in ["device", "other"] {
            assert_eq!(
                folders.resolve(&config, id, resolution),
                ("default".into(), true)
            );
        }
    }
    #[test]
    fn shared_folder_has_independent_shuffle_and_never_repeats_together() {
        let mut folders = Folders::default();
        let mut bag = Collection::new(5);
        bag.reconcile(files(6));
        folders.bags.insert("shared".into(), bag);
        let rules = vec![PathBuf::from("shared"); 2];
        let mut cycle = Vec::new();
        for _ in 0..3 {
            cycle.extend(folders.plan(&rules, |p| p.display().to_string()).unwrap());
        }
        cycle.sort();
        cycle.dedup();
        assert_eq!(cycle.len(), 6);
        for _ in 0..30 {
            let plan = folders.plan(&rules, |p| p.display().to_string()).unwrap();
            assert_ne!(plan[0], plan[1]);
        }
    }
    #[test]
    fn cross_folder_identity_matching_finds_an_alternative_for_earlier_monitor() {
        let mut folders = Folders::default();
        for (folder, names) in [
            ("a", vec!["a/shared.jpg", "a/unique.jpg"]),
            ("b", vec!["b/shared.jpg"]),
        ] {
            let mut bag = Collection::new(42);
            bag.reconcile(
                names
                    .into_iter()
                    .map(|p| {
                        (
                            p.into(),
                            Stamp {
                                length: 1,
                                modified: None,
                            },
                        )
                    })
                    .collect(),
            );
            folders.bags.insert(folder.into(), bag);
        }
        let identity = |p: &std::path::Path| p.file_name().unwrap().to_string_lossy().to_string();
        for _ in 0..10 {
            let plan = folders.plan(&["a".into(), "b".into()], identity).unwrap();
            assert_ne!(identity(&plan[0]), identity(&plan[1]));
        }
    }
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
            ..Config::default()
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
