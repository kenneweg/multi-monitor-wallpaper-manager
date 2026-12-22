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
    /// Apply only what an editor changed since its snapshot, and list newly set folders.
    /// Pausing is not editable there, so it always keeps its current value.
    pub fn merge(&self, snapshot: &Self, edited: Self) -> Result<(Self, Vec<PathBuf>), String> {
        let mut changed = Vec::new();
        let mut merged = self.clone();
        if edited.folder != snapshot.folder {
            changed.push(edited.folder.clone());
            merged.folder = edited.folder;
        }
        if edited.minutes != snapshot.minutes {
            merged.minutes = edited.minutes;
        }
        if edited.fullscreen_pause != snapshot.fullscreen_pause {
            merged.fullscreen_pause = edited.fullscreen_pause;
        }
        if edited.fit != snapshot.fit {
            merged.fit = edited.fit;
        }
        fn new_rules<K: Ord>(
            old: &BTreeMap<K, PathBuf>,
            new: &BTreeMap<K, PathBuf>,
        ) -> Vec<PathBuf> {
            new.iter()
                .filter(|(key, path)| old.get(key) != Some(path))
                .map(|(_, path)| path.clone())
                .collect()
        }
        changed.extend(new_rules(&snapshot.monitors, &edited.monitors));
        changed.extend(new_rules(&snapshot.resolutions, &edited.resolutions));
        if edited.monitors != snapshot.monitors {
            merged.monitors = edited.monitors;
        }
        if edited.resolutions != snapshot.resolutions {
            merged.resolutions = edited.resolutions;
        }
        if merged.folder.as_os_str().is_empty() {
            return Err("Choose a default folder before saving".into());
        }
        Ok((merged, changed))
    }
    pub fn same_folders(&self, other: &Self) -> bool {
        self.folder == other.folder
            && self.monitors == other.monitors
            && self.resolutions == other.resolutions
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
    /// Return a valid, unapplied member of a failed plan.
    fn return_unapplied(&mut self, path: PathBuf) {
        if self.files.contains_key(&path)
            && !self.bad.contains_key(&path)
            && !self.remaining.contains(&path)
        {
            self.remaining.push(path);
        }
    }
    pub fn available(&self) -> usize {
        self.files.len() - self.bad.len()
    }
    pub fn total(&self) -> usize {
        self.files.len()
    }
    /// Take one image that is not already in the plan.
    /// At a cycle boundary deferred duplicates stay in the next bag.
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

/// One shuffle bag per distinct, normalized folder.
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
    fn reject(&mut self, folder: &PathBuf, path: &PathBuf) {
        if let Some(bag) = self.bags.get_mut(folder) {
            bag.reject(path);
        }
    }
    fn draw(&mut self, folder: &PathBuf, plan: &[PathBuf]) -> Result<PathBuf, String> {
        self.bags.get_mut(folder).ok_or(NOT_ENOUGH)?.draw(plan)
    }
}

pub struct Unusable {
    pub path: PathBuf,
    /// A read failure such as a sharing violation, not a verdict on the image data.
    pub transient: bool,
}
/// Assign one image per monitor, replacing unusable and refused images in place.
/// `set` returns the Windows error when it refuses an image, or fails the rotation.
/// Refused images stay rejected only if the rotation succeeds; corrupt ones always do.
/// Returns the override folder of each monitor that fell back to the default.
pub fn assign_wallpapers(
    config: &Config,
    folders: &mut Folders,
    targets: &[(String, Resolution)],
    mut unusable: impl FnMut(&[PathBuf]) -> Result<Vec<Unusable>, String>,
    mut set: impl FnMut(usize, &std::path::Path) -> Result<Option<String>, String>,
) -> Result<Vec<PathBuf>, String> {
    let count = targets.len();
    let mut rules = vec![(PathBuf::new(), false); count];
    let mut plan = vec![PathBuf::new(); count];
    let mut unchecked: Vec<usize> = (0..count).collect();
    let mut applied = 0;
    let mut transient = Vec::new();
    let mut refused = Vec::new();
    let mut refusal = None;
    let result = loop {
        if let Err(e) = unchecked.iter().try_for_each(|&i| {
            let (monitor, resolution) = &targets[i];
            rules[i] = folders.resolve(config, monitor, *resolution);
            folders.draw(&rules[i].0, &plan).map(|path| plan[i] = path)
        }) {
            break Err(refusal.unwrap_or(e));
        }
        if !unchecked.is_empty() {
            let candidates: Vec<_> = unchecked.iter().map(|&i| plan[i].clone()).collect();
            let bad = match unusable(&candidates) {
                Ok(bad) => bad,
                Err(e) => break Err(e),
            };
            unchecked.retain(|&i| {
                let Some(image) = bad.iter().find(|image| image.path == plan[i]) else {
                    return false;
                };
                folders.reject(&rules[i].0, &plan[i]);
                if image.transient {
                    transient.push((rules[i].0.clone(), plan[i].clone()));
                }
                true
            });
        } else if applied == count {
            break Ok(());
        } else {
            match set(applied, &plan[applied]) {
                Ok(None) => applied += 1,
                Ok(Some(e)) => {
                    folders.reject(&rules[applied].0, &plan[applied]);
                    refused.push((rules[applied].0.clone(), plan[applied].clone()));
                    let first = refusal.get_or_insert(e);
                    if refused.len() == count + 3 {
                        break Err(first.clone());
                    }
                    unchecked.push(applied);
                }
                Err(e) => break Err(e),
            }
        }
    };
    if result.is_err() {
        for ((folder, _), path) in rules.iter().zip(plan).skip(applied) {
            if let Some(bag) = folders.bags.get_mut(folder) {
                bag.return_unapplied(path);
            }
        }
        transient.append(&mut refused);
    }
    for (folder, path) in &transient {
        if let Some(bag) = folders.bags.get_mut(folder) {
            bag.release(path);
        }
    }
    result?;
    Ok(targets
        .iter()
        .zip(rules)
        .filter(|(_, (_, fallback))| *fallback)
        .map(|((monitor, resolution), _)| config.folder_for(monitor, *resolution).to_owned())
        .collect())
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
#[cfg(windows)]
const REPARSE_POINT: u32 = 0x400;
/// Directory enumeration only: no image is opened, and reparse points are skipped.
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
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & REPARSE_POINT != 0 {
                continue;
            }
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

/// Scale logical pixels, rounding to the nearest physical pixel.
pub fn scaled(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}
/// Place a window of fixed logical content entirely inside a work area. Returns its
/// rectangle and the layout DPI, reduced only when the content would not fit.
pub fn fit_window(
    origin: (i32, i32),
    frame: (i32, i32),
    content: (i32, i32),
    work: Bounds,
    dpi: u32,
) -> (Bounds, u32) {
    let room = |space: i32, frame: i32, content: i32| ((space - frame) * 96 / content).max(1);
    let layout = dpi
        .min(room(work.right - work.left, frame.0, content.0) as u32)
        .min(room(work.bottom - work.top, frame.1, content.1) as u32);
    let width = scaled(content.0, layout) + frame.0;
    let height = scaled(content.1, layout) + frame.1;
    let left = origin.0.min(work.right - width).max(work.left);
    let top = origin.1.min(work.bottom - height).max(work.top);
    let window = Bounds {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    (window, layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Collection {
        fn assign(&mut self, count: usize) -> Result<Vec<PathBuf>, String> {
            (0..count).try_fold(Vec::new(), |mut plan, _| {
                plan.push(self.draw(&plan)?);
                Ok(plan)
            })
        }
    }
    const SCREEN: Resolution = Resolution {
        width: 1920,
        height: 1080,
    };
    /// One bag per monitor rule; `rules` names the override folder of each monitor.
    fn setup(
        bags: &[(&str, usize)],
        rules: &[&str],
    ) -> (Config, Folders, Vec<(String, Resolution)>) {
        let mut config = Config {
            folder: "default".into(),
            ..Config::default()
        };
        let mut folders = Folders::default();
        for (seed, (name, count)) in bags.iter().enumerate() {
            let mut bag = Collection::new(seed as u64 + 3);
            bag.reconcile(
                files(*count)
                    .into_iter()
                    .map(|(path, stamp)| (PathBuf::from(name).join(path), stamp))
                    .collect(),
            );
            folders.bags.insert(name.into(), bag);
        }
        let mut targets = Vec::new();
        for (index, rule) in rules.iter().enumerate() {
            if *rule != "default" {
                config.monitors.insert(index.to_string(), rule.into());
            }
            targets.push((index.to_string(), SCREEN));
        }
        (config, folders, targets)
    }
    type SetCalls = Vec<(usize, PathBuf)>;
    /// Refuse the named images on two monitors; return the result, set calls and
    /// validated batch sizes.
    fn assign_with_refusals(
        folders: &mut Folders,
        refuse: impl Fn(&std::path::Path) -> bool,
    ) -> (Result<Vec<PathBuf>, String>, SetCalls, Vec<usize>) {
        let (config, _, targets) = setup(&[], &["default"; 2]);
        let mut calls = Vec::new();
        let mut validated = Vec::new();
        let result = assign_wallpapers(
            &config,
            folders,
            &targets,
            |paths| {
                validated.push(paths.len());
                Ok(Vec::new())
            },
            |monitor, path| {
                calls.push((monitor, path.to_path_buf()));
                Ok(refuse(path).then(|| format!("refused {}", path.display())))
            },
        );
        (result, calls, validated)
    }
    fn default_images(count: usize) -> Folders {
        setup(&[("default", count)], &[]).1
    }
    fn available(folders: &Folders) -> usize {
        folders.bags[&PathBuf::from("default")].available()
    }
    fn order(count: usize) -> Vec<PathBuf> {
        let mut folders = default_images(count);
        folders
            .bags
            .get_mut(&PathBuf::from("default"))
            .unwrap()
            .assign(count)
            .unwrap()
    }
    #[test]
    fn a_rotation_validates_only_drawn_images_in_a_large_folder() {
        let (config, mut folders, targets) = setup(
            &[("default", 20_000), ("other", 20_000)],
            &["default", "default", "other"],
        );
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..50 {
            let mut validated = 0;
            assign_wallpapers(
                &config,
                &mut folders,
                &targets,
                |paths| {
                    validated += paths.len();
                    Ok(Vec::new())
                },
                |_, path| {
                    assert!(seen.insert(path.to_path_buf()));
                    Ok(None)
                },
            )
            .unwrap();
            assert_eq!(validated, 3);
        }
    }
    #[test]
    fn one_refused_image_is_replaced_and_rejected() {
        let mut folders = default_images(5);
        let bad = order(5).remove(1);
        let (result, calls, validated) = assign_with_refusals(&mut folders, |path| path == bad);
        result.unwrap();
        assert_eq!(calls.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1, 1]);
        assert_ne!(calls[0].1, calls[2].1);
        assert_eq!(validated, [2, 1]);
        assert_eq!(available(&folders), 4);
    }
    #[test]
    fn several_refused_images_do_not_abort_two_monitors() {
        let mut order = order(8);
        let good = [order.remove(5), order.remove(2)];
        let mut folders = default_images(8);
        let (result, calls, validated) =
            assign_with_refusals(&mut folders, |path| !good.iter().any(|g| g == path));
        result.unwrap();
        let mut shown: Vec<_> = calls
            .iter()
            .filter(|(_, path)| good.contains(path))
            .collect();
        shown.sort();
        assert_eq!(shown.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1]);
        assert_ne!(shown[0].1, shown[1].1);
        assert_eq!(calls.len(), 6);
        assert_eq!(validated, [2, 1, 1, 1, 1]);
        assert_eq!(available(&folders), 4);
    }
    #[test]
    fn refusing_every_image_is_bounded_and_releases_them_all() {
        let mut folders = default_images(1000);
        let (result, calls, _) = assign_with_refusals(&mut folders, |_| true);
        assert_eq!(calls.len(), 5);
        assert_eq!(
            result.unwrap_err(),
            format!("refused {}", calls[0].1.display())
        );
        assert_eq!(available(&folders), 1000);
    }
    #[test]
    fn small_collections_report_the_refusal_and_release_images() {
        for (count, attempts) in [(2, 1), (3, 2)] {
            let mut folders = default_images(count);
            let (result, calls, _) = assign_with_refusals(&mut folders, |_| true);
            assert!(result.unwrap_err().starts_with("refused"));
            assert_eq!(calls.len(), attempts);
            assert_eq!(available(&folders), count);
            assert!(assign_with_refusals(&mut folders, |_| false).0.is_ok());
        }
    }
    #[test]
    fn other_failures_release_refused_images_but_keep_corrupt_ones_rejected() {
        let (config, mut folders, targets) = setup(&[("default", 6)], &["default"; 2]);
        let mut corrupt = None;
        let mut calls = 0;
        let result = assign_wallpapers(
            &config,
            &mut folders,
            &targets,
            |paths| {
                if corrupt.is_some() {
                    return Ok(Vec::new());
                }
                corrupt = Some(paths[0].clone());
                Ok(vec![Unusable {
                    path: paths[0].clone(),
                    transient: false,
                }])
            },
            |_, _| {
                calls += 1;
                if calls == 1 {
                    Ok(Some("refused".into()))
                } else {
                    Err("monitor detached".into())
                }
            },
        );
        assert_eq!(result.unwrap_err(), "monitor detached");
        assert_eq!(available(&folders), 5);
        let corrupt = corrupt.unwrap();
        for _ in 0..10 {
            let (result, calls, _) = assign_with_refusals(&mut folders, |_| false);
            result.unwrap();
            assert!(calls.iter().all(|(_, path)| *path != corrupt));
        }
        let bag = folders.bags.get_mut(&PathBuf::from("default")).unwrap();
        let mut files = bag.files.clone();
        files.get_mut(&corrupt).unwrap().length += 1;
        bag.reconcile(files);
        assert_eq!(available(&folders), 6);
    }
    #[test]
    fn transient_read_failures_skip_an_image_without_rejecting_it() {
        for (transient, expected) in [(true, 3), (false, 2)] {
            let (config, mut folders, targets) = setup(&[("default", 3)], &["default"; 2]);
            let mut skipped = false;
            assign_wallpapers(
                &config,
                &mut folders,
                &targets,
                |paths| {
                    if skipped {
                        assert_eq!(paths.len(), 1);
                        return Ok(Vec::new());
                    }
                    skipped = true;
                    let path = paths[0].clone();
                    Ok(vec![Unusable { path, transient }])
                },
                |_, _| Ok(None),
            )
            .unwrap();
            assert_eq!(available(&folders), expected);
        }
    }
    #[test]
    fn a_corrupt_override_falls_back_to_the_default_folder() {
        let (config, mut folders, targets) = setup(
            &[("default", 4), ("corrupt", 3), ("other", 1)],
            &["corrupt", "default", "other"],
        );
        let mut shown = Vec::new();
        let fallbacks = assign_wallpapers(
            &config,
            &mut folders,
            &targets,
            |paths| {
                Ok(paths
                    .iter()
                    .filter(|path| path.starts_with("corrupt"))
                    .map(|path| Unusable {
                        path: path.clone(),
                        transient: false,
                    })
                    .collect())
            },
            |_, path| {
                shown.push(path.to_path_buf());
                Ok(None)
            },
        )
        .unwrap();
        assert_eq!(fallbacks, [PathBuf::from("corrupt")]);
        assert!(shown[0].starts_with("default") && shown[1].starts_with("default"));
        assert_ne!(shown[0], shown[1]);
        assert!(shown[2].starts_with("other"));
    }
    #[test]
    fn a_short_cycle_boundary_picks_the_extra_image_at_random() {
        let mut extras = std::collections::BTreeSet::new();
        for seed in 0..200 {
            let mut bag = Collection::new(seed);
            bag.reconcile(files(5));
            bag.assign(2).unwrap();
            bag.assign(2).unwrap();
            extras.insert(bag.assign(2).unwrap().remove(1));
        }
        assert_eq!(extras.len(), 5);
    }
    #[test]
    fn editor_changes_do_not_overwrite_newer_resident_values() {
        let snapshot = Config {
            folder: "old".into(),
            ..Config::default()
        };
        let mut resident = Config {
            folder: "picked".into(),
            minutes: 15,
            fullscreen_pause: true,
            paused: true,
            ..snapshot.clone()
        };
        let edited = Config {
            fit: Fit::Center,
            ..snapshot.clone()
        };
        let (merged, changed) = resident.merge(&snapshot, edited.clone()).unwrap();
        assert!(changed.is_empty());
        resident.fit = Fit::Center;
        assert_eq!(merged, resident);
        let edited = Config {
            folder: "typed".into(),
            minutes: 30,
            ..edited
        };
        let (merged, changed) = resident.merge(&snapshot, edited).unwrap();
        assert_eq!(changed, [PathBuf::from("typed")]);
        assert_eq!((merged.minutes, merged.paused), (30, true));
        assert_eq!(merged.folder, PathBuf::from("typed"));
    }
    #[test]
    fn only_newly_set_rules_need_an_available_folder() {
        let mut snapshot = Config {
            folder: "default".into(),
            ..Config::default()
        };
        snapshot.monitors.insert("kept".into(), "unplugged".into());
        snapshot
            .monitors
            .insert("removed".into(), "unplugged".into());
        snapshot.resolutions.insert(SCREEN, "before".into());
        let mut edited = snapshot.clone();
        edited.monitors.remove("removed");
        edited.monitors.insert("added".into(), "new".into());
        edited.resolutions.insert(SCREEN, "after".into());
        let (merged, changed) = snapshot.merge(&snapshot, edited.clone()).unwrap();
        assert_eq!(merged, edited);
        assert_eq!(changed, [PathBuf::from("new"), PathBuf::from("after")]);
    }
    #[test]
    fn saving_requires_a_default_folder_but_not_an_edited_one() {
        let empty = Config::default();
        let mut edited = empty.clone();
        edited.resolutions.insert(SCREEN, "override".into());
        assert!(empty.merge(&empty, edited.clone()).is_err());
        let resident = Config {
            folder: "unplugged".into(),
            ..Config::default()
        };
        let (merged, changed) = resident.merge(&empty, edited).unwrap();
        assert_eq!(merged.folder, resident.folder);
        assert_eq!(changed, [PathBuf::from("override")]);
        assert!(!merged.same_folders(&resident));
        assert!(resident.merge(&resident, empty).is_err());
        let (merged, changed) = resident.merge(&resident, resident.clone()).unwrap();
        assert!(changed.is_empty() && merged == resident);
    }
    #[test]
    fn fixed_content_always_fits_the_work_area() {
        for (width, height, dpi, unscaled) in [
            (1920, 1080, 96, true),
            (1920, 1080, 144, true),
            (1920, 1080, 168, false),
            (1920, 1080, 192, false),
            (1080, 1920, 168, false),
        ] {
            let taskbar = scaled(48, dpi);
            let work = Bounds {
                left: -width,
                top: 0,
                right: 0,
                bottom: height - taskbar,
            };
            let frame = (scaled(16, dpi), scaled(39, dpi));
            let (window, layout) = fit_window((-200, 900), frame, (660, 600), work, dpi);
            assert!(covers_monitor(work, window), "{window:?} {work:?}");
            assert_eq!(layout == dpi, unscaled, "{layout} at {dpi}");
            assert!(window.right - window.left >= scaled(660, layout) + frame.0);
            assert!(window.bottom - window.top >= scaled(600, layout) + frame.1);
        }
    }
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
        let mut folders = default_images(6);
        let mut cycle = Vec::new();
        for _ in 0..3 {
            let (result, calls, _) = assign_with_refusals(&mut folders, |_| false);
            result.unwrap();
            cycle.extend(calls.into_iter().map(|(_, path)| path));
        }
        cycle.sort();
        cycle.dedup();
        assert_eq!(cycle.len(), 6);
        for _ in 0..30 {
            let (result, calls, _) = assign_with_refusals(&mut folders, |_| false);
            result.unwrap();
            assert_ne!(calls[0].1, calls[1].1);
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
        plan.into_iter().for_each(|path| c.return_unapplied(path));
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
