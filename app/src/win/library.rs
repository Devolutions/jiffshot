//! The library: recent captures with thumbnails made on a background
//! thread and cached under `%LOCALAPPDATA%\Jiffshot\thumbs`, shown in the
//! tray strip or the full library view, searched, filtered, sorted, pinned,
//! tagged, renamed, closed from the tray and deleted.

use crate::app::{self, ItemSink};
use crate::vm::{LibraryItemViewModel, LibraryItemViewModelSink};
use jiffshot_capture::library::CaptureMeta;
use jiffshot_doc::{io, raster, Document, Pixmap};
use rustolonia::Result;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

const THUMB_HEIGHT: u32 = 120;

/// What the library knows about one capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub meta: Option<CaptureMeta>,
    pub modified: SystemTime,
}

impl Entry {
    pub fn is_video(&self) -> bool {
        self.path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    }

    pub fn pinned(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| m.pinned)
    }

    pub fn tags(&self) -> &[String] {
        self.meta.as_ref().map_or(&[], |m| m.tags.as_slice())
    }

    pub fn app(&self) -> Option<&str> {
        self.meta.as_ref()?.process.as_deref()
    }

    /// The web site's host, for browser captures.
    pub fn site(&self) -> Option<&str> {
        let url = self.meta.as_ref()?.url.as_deref()?;
        let rest = url.split_once("://").map_or(url, |(_, r)| r);
        let authority = rest.split(['/', '?', '#']).next()?;
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        let host = if host_port.starts_with('[') {
            host_port.find(']').map(|end| &host_port[..=end])?
        } else {
            host_port.split_once(':').map_or(host_port, |(host, _)| host)
        };
        (!host.is_empty()).then_some(host)
    }

    fn name(&self) -> String {
        self.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Everything a search matches: name, window title, app, address, tags.
    fn haystack(&self) -> String {
        let mut s = self.name();
        if let Some(m) = &self.meta {
            for part in [
                m.window_title.as_deref(),
                m.process.as_deref(),
                m.url.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                s.push(' ');
                s.push_str(part);
            }
            for t in &m.tags {
                s.push(' ');
                s.push_str(t);
            }
            s.push(' ');
            s.push_str(&m.captured_at);
        }
        s.to_lowercase()
    }

    pub fn info(&self) -> String {
        let mut parts = vec![self.name()];
        if let Some(m) = &self.meta {
            parts.extend(m.window_title.clone());
            parts.extend(m.process.clone());
            parts.extend(m.url.clone());
            parts.push(m.captured_at.replace('T', " "));
            parts.push(format!("{} × {}", m.width, m.height));
            if !m.tags.is_empty() {
                parts.push(format!("Tags: {}", m.tags.join(", ")));
            }
        }
        parts.join("\n")
    }
}

/// Whether two apps, sites or tags are the same, ignoring case the way tag
/// input does (Unicode, not only ASCII).
fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// How many of `entries` are closed from the tray. Closed paths of captures
/// that were since deleted or moved are not counted.
pub fn closed_count(entries: &[Entry], closed: &[PathBuf]) -> usize {
    entries.iter().filter(|e| closed.contains(&e.path)).count()
}

/// The filters offered, from what the entries have: fixed ones, then
/// each app, web site and tag.
pub fn filters(entries: &[Entry]) -> Vec<String> {
    let mut out: Vec<String> = [
        "All",
        "Images",
        "Videos",
        "Pinned",
        "Today",
        "Last 7 days",
        "Tagged",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut add = |prefix: &str, values: Vec<&str>| {
        let mut v: Vec<&str> = values;
        v.sort_unstable_by_key(|s| s.to_lowercase());
        v.dedup_by(|a, b| same_name(a, b));
        out.extend(v.into_iter().map(|x| format!("{prefix}: {x}")));
    };
    add("App", entries.iter().filter_map(Entry::app).collect());
    add("Site", entries.iter().filter_map(Entry::site).collect());
    add(
        "Tag",
        entries
            .iter()
            .flat_map(|e| e.tags().iter().map(String::as_str))
            .collect(),
    );
    out
}

pub const SORTS: &[&str] = &["Newest", "Oldest", "Name", "App", "Size"];

/// The entries a search, filter and sort leave, pinned ones first.
pub fn select(
    entries: &[Entry],
    query: &str,
    filter: &str,
    sort: &str,
    now: SystemTime,
) -> Vec<Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let age = |e: &Entry| now.duration_since(e.modified).unwrap_or_default();
    let mut out: Vec<Entry> = entries
        .iter()
        .filter(|e| {
            let hay = e.haystack();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .filter(|e| match filter {
            "Images" => !e.is_video(),
            "Videos" => e.is_video(),
            "Pinned" => e.pinned(),
            "Today" => age(e) < Duration::from_secs(24 * 3600),
            "Last 7 days" => age(e) < Duration::from_secs(7 * 24 * 3600),
            "Tagged" => !e.tags().is_empty(),
            f => match f.split_once(": ") {
                Some(("App", a)) => e.app().is_some_and(|x| same_name(x, a)),
                Some(("Site", s)) => e.site().is_some_and(|x| same_name(x, s)),
                Some(("Tag", t)) => e.tags().iter().any(|x| same_name(x, t)),
                _ => true,
            },
        })
        .cloned()
        .collect();
    let pixels = |e: &Entry| {
        e.meta
            .as_ref()
            .map_or(0, |m| m.width as u64 * m.height as u64)
    };
    match sort {
        "Oldest" => out.sort_by_key(|e| e.modified),
        "Name" => out.sort_by_key(|e| e.name().to_lowercase()),
        "App" => out.sort_by(|a, b| {
            a.app()
                .unwrap_or("~")
                .to_lowercase()
                .cmp(&b.app().unwrap_or("~").to_lowercase())
                .then(b.modified.cmp(&a.modified))
        }),
        "Size" => out.sort_by_key(|e| std::cmp::Reverse(pixels(e))),
        _ => out.sort_by_key(|e| std::cmp::Reverse(e.modified)),
    }
    // Stable: pinned first, in the chosen order.
    out.sort_by_key(|e| !e.pinned());
    out
}

pub(crate) use crate::library_tags::parse_tags;

#[derive(Clone)]
pub struct Item {
    pub entry: Entry,
    pub path: PathBuf,
    current: Arc<Mutex<bool>>,
    selected: Arc<Mutex<bool>>,
    selection_order: Arc<Mutex<usize>>,
    unsaved: Arc<Mutex<bool>>,
    new_name: String,
    tag_text: String,
    thumb_height: f64,
    thumbnail_modified: Arc<Mutex<Option<SystemTime>>>,
    sink: ItemSink,
}

impl Item {
    pub fn new(entry: Entry, current: bool, selected: bool, thumb_height: f64) -> Item {
        let tags = entry.tags().join(", ");
        let thumbnail_modified = modified(&thumbnail_path(&entry.path));
        Item {
            path: entry.path.clone(),
            new_name: entry.name(),
            tag_text: tags,
            entry,
            current: Arc::new(Mutex::new(current)),
            selected: Arc::new(Mutex::new(selected)),
            selection_order: Arc::new(Mutex::new(0)),
            unsaved: Arc::new(Mutex::new(false)),
            thumb_height,
            thumbnail_modified: Arc::new(Mutex::new(thumbnail_modified)),
            sink: Arc::new(Mutex::new(None)),
        }
    }

    /// Keeps the attached tile when neither its contents nor its size changed.
    pub fn reuse_from(&mut self, previous: &Item) {
        let thumbnail_modified = *self
            .thumbnail_modified
            .lock()
            .expect("thumbnail lock poisoned");
        let previous_modified = *previous
            .thumbnail_modified
            .lock()
            .expect("thumbnail lock poisoned");
        if self.entry == previous.entry
            && self.thumb_height == previous.thumb_height
            && thumbnail_modified == previous_modified
        {
            let current = *self.current.lock().expect("current lock poisoned");
            let selected = *self.selected.lock().expect("selection lock poisoned");
            let selection_order = *self
                .selection_order
                .lock()
                .expect("selection order lock poisoned");
            *self = previous.clone();
            self.set_current(current);
            self.set_selected(selected);
            self.set_selection_order(selection_order);
        }
    }

    pub(crate) fn attached_key(&self) -> Option<u64> {
        self.sink().map(|sink| sink.key())
    }

    fn sink(&self) -> Option<LibraryItemViewModelSink> {
        // Never call a sink while holding the lock: another thread may be
        // waiting on the UI thread with it.
        self.sink.lock().unwrap().clone()
    }

    pub fn set_current(&self, value: bool) {
        *self.current.lock().unwrap() = value;
        if let Some(sink) = self.sink() {
            let _ = sink.set_is_current(value);
        }
    }

    pub fn set_selected(&self, value: bool) {
        let changed = std::mem::replace(&mut *self.selected.lock().unwrap(), value) != value;
        if let (true, Some(sink)) = (changed, self.sink()) {
            let _ = sink.set_is_selected(value);
        }
    }

    pub fn set_selection_order(&self, value: usize) {
        *self.selection_order.lock().unwrap() = value;
        if let Some(sink) = self.sink() {
            let _ = sink.set_selection_order(value);
        }
    }

    pub fn set_unsaved(&self, value: bool) {
        let changed = std::mem::replace(&mut *self.unsaved.lock().unwrap(), value) != value;
        if let (true, Some(sink)) = (changed, self.sink()) {
            let _ = sink.set_unsaved(value);
        }
    }

    fn label(&self) -> String {
        // "Capture 2026-10-28 141503" → "Oct 28 14:15"; renamed captures
        // keep their name.
        let stem = self.entry.name();
        let video = stem.starts_with("Recording ");
        let parts: Vec<&str> = stem
            .trim_start_matches("Capture ")
            .trim_start_matches("Recording ")
            .split(' ')
            .collect();
        if let [date, time, ..] = parts.as_slice() {
            let d: Vec<&str> = date.split('-').collect();
            if d.len() == 3
                && time
                    .as_bytes()
                    .get(..4)
                    .is_some_and(|b| b.iter().all(u8::is_ascii_digit))
            {
                const MONTHS: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                if let Ok(m) = d[1].parse::<usize>() {
                    return format!(
                        "{}{} {} {}:{}",
                        if video { "▶ " } else { "" },
                        MONTHS[(m.max(1) - 1).min(11)],
                        d[2].trim_start_matches('0'),
                        &time[..2],
                        &time[2..4]
                    );
                }
            }
        }
        stem
    }

    fn act(&self, what: &'static str, value: Option<String>) {
        let path = self.path.clone();
        app::post(move |app| app.library_action(&path, what, value));
    }
}

#[derive(Clone, Copy)]
pub enum Selection {
    Open,
    Toggle { include_current: bool },
    Range { additive: bool },
}

impl Selection {
    pub fn from_modifiers(modifiers: rustolonia::KeyModifiers) -> Self {
        let toggle = modifiers.contains(crate::ui::COMMAND_MODIFIER);
        if modifiers.contains(rustolonia::KeyModifiers::SHIFT) {
            Self::Range { additive: toggle }
        } else if toggle {
            Self::Toggle { include_current: true }
        } else {
            Self::Open
        }
    }
}

impl LibraryItemViewModel for Item {
    fn attach(&mut self, sink: LibraryItemViewModelSink) -> Result<()> {
        sink.set_path(self.path.to_string_lossy())?;
        sink.set_path_identity(self.path.clone())?;
        sink.set_label(self.label())?;
        sink.set_is_current(*self.current.lock().unwrap())?;
        sink.set_is_selected(*self.selected.lock().unwrap())?;
        sink.set_selection_order(*self.selection_order.lock().unwrap())?;
        sink.set_unsaved(*self.unsaved.lock().unwrap())?;
        sink.set_kind(if self.entry.is_video() {
            "Video"
        } else {
            "Image"
        })?;
        sink.set_is_pinned(self.entry.pinned())?;
        sink.set_tags(self.entry.tags().join(", "))?;
        sink.set_info(self.entry.info())?;
        sink.set_new_name(self.new_name.clone())?;
        sink.set_tag_text(self.tag_text.clone())?;
        sink.set_thumb_height(self.thumb_height)?;
        let thumb = thumbnail_path(&self.path);
        if thumb.exists() {
            let timestamp = modified(&thumb);
            *self
                .thumbnail_modified
                .lock()
                .expect("thumbnail lock poisoned") = timestamp;
            sink.set_thumbnail(thumb.to_string_lossy(), timestamp)?;
        }
        *self.sink.lock().unwrap() = Some(sink);
        Ok(())
    }

    fn detach(&mut self) -> Result<()> {
        *self.sink.lock().unwrap() = None;
        Ok(())
    }

    fn open(&mut self) -> Result<()> {
        let path = self.path.clone();
        app::post(move |app| app.open_in_editor(&path));
        Ok(())
    }

    fn select(&mut self, selection: Selection) -> Result<()> {
        let path = self.path.clone();
        app::post(move |app| app.select_library_item(&path, selection));
        Ok(())
    }

    fn toggle_pin(&mut self) -> Result<()> {
        self.act("pin", None);
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        self.act("close", None);
        Ok(())
    }

    fn delete(&mut self) -> Result<()> {
        self.act("delete", None);
        Ok(())
    }

    fn rename(&mut self, value: String) -> Result<()> {
        self.act("rename", Some(value));
        Ok(())
    }

    fn set_tags(&mut self, value: String) -> Result<()> {
        self.act("tags", Some(value));
        Ok(())
    }

    fn toggle_select(&mut self) -> Result<()> {
        self.select(Selection::Toggle { include_current: false })
    }

    fn show_in_folder(&mut self) -> Result<()> {
        self.act("reveal", None);
        Ok(())
    }

    fn copy(&mut self) -> Result<()> {
        self.act("copy", None);
        Ok(())
    }

    fn copy_file_paths(&mut self) -> Result<()> {
        self.act("copy-paths", None);
        Ok(())
    }
}

/// Format the saved capture paths themselves, without rendering edited copies.
pub(crate) fn file_paths_text(paths: &[PathBuf]) -> std::result::Result<String, String> {
    let paths = paths
        .iter()
        .map(|path| {
            let absolute = std::path::absolute(path).map_err(|error| error.to_string())?;
            let text = absolute
                .into_os_string()
                .into_string()
                .map_err(|_| "a file path contains invalid Unicode")?;
            if text.contains(['\r', '\n']) {
                return Err("a file path contains a line break".to_owned());
            }
            Ok(text)
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let newline = if cfg!(windows) { "\r\n" } else { "\n" };
    Ok(paths.join(newline))
}

fn cache_dir() -> PathBuf {
    jiffshot_capture::paths::local_dir().join("thumbs")
}

/// Where the thumbnail for a capture lives. The name hashes the path, so
/// moving the library never shows stale thumbnails.
pub fn thumbnail_path(capture: &Path) -> PathBuf {
    #[cfg(unix)]
    let bytes = {
        use std::os::unix::ffi::OsStrExt;
        capture.as_os_str().as_bytes()
    };
    #[cfg(windows)]
    let bytes: Vec<u8> = {
        use std::os::windows::ffi::OsStrExt;
        capture
            .as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes.iter().copied() {
        h = (h ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    }
    cache_dir().join(format!("{h:016x}.png"))
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Whether the thumbnail is older than the capture or its saved edits.
fn stale(capture: &Path) -> bool {
    let thumb = modified(&thumbnail_path(capture));
    let edits = jiffshot_capture::library::edits_of(capture);
    let newest = [modified(capture), edits.as_deref().and_then(modified)]
        .into_iter()
        .flatten()
        .max();
    match (thumb, newest) {
        (Some(t), Some(n)) => t < n,
        (None, _) => true,
        _ => false,
    }
}

fn shrink(pm: &Pixmap) -> Option<Pixmap> {
    let h = THUMB_HEIGHT.min(pm.height());
    let w = ((pm.width() as f32 * h as f32 / pm.height() as f32).round() as u32).clamp(1, 400);
    raster::resample(pm, w, h)
}

/// Writes the thumbnail of an edited document for its capture.
pub fn write_thumbnail(doc: &Document, capture: &Path) {
    if let Some(small) = shrink(&doc.flatten()) {
        let _ = std::fs::create_dir_all(cache_dir());
        if let Ok(bytes) = io::encode(&small, io::Format::Png, 0) {
            let _ = std::fs::write(thumbnail_path(capture), bytes);
        }
    }
}

pub fn is_video(capture: &Path) -> bool {
    capture
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

/// Whether the capture has saved edits on top of its original file.
fn has_edits(capture: &Path) -> io::Result<bool> {
    let edits = capture.with_extension(jiffshot_capture::library::EDITS_EXT);
    match std::fs::symlink_metadata(&edits) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("could not inspect {}: {error}", edits.display())),
    }
}

/// An image capture as it looks with its saved edits applied.
pub fn render_image(capture: &Path) -> io::Result<Pixmap> {
    if has_edits(capture)? {
        let edits = capture.with_extension(jiffshot_capture::library::EDITS_EXT);
        return io::load_document(&edits).map(|doc| doc.flatten());
    }
    io::load_image(capture)
}

#[cfg(windows)]
/// Prepares edited images without publishing any original in place of a failed export.
pub fn shareable_files(
    targets: &[PathBuf],
    modified: Option<&Path>,
    mut render: impl FnMut(&Path) -> io::Result<Pixmap>,
) -> io::Result<Vec<PathBuf>> {
    struct Exports(Vec<PathBuf>);
    impl Drop for Exports {
        fn drop(&mut self) {
            for path in &self.0 {
                if let Err(error) = std::fs::remove_file(path) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        eprintln!("could not remove unused share {}: {error}", path.display());
                    }
                }
                if let Some(parent) = path.parent() {
                    if let Err(error) = std::fs::remove_dir(parent) {
                        eprintln!(
                            "could not remove unused share folder {}: {error}",
                            parent.display()
                        );
                    }
                }
            }
        }
    }

    let mut exports = Exports(Vec::new());
    let mut files = Vec::new();
    let mut used = std::collections::HashSet::new();
    for path in targets {
        let metadata = std::fs::metadata(path)
            .map_err(|error| format!("could not read {}: {error}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("the capture is not a file: {}", path.display()));
        }
        if is_video(path) || !(modified == Some(path.as_path()) || has_edits(path)?) {
            files.push(path.clone());
            continue;
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut name = stem.to_string();
        let mut suffix = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("{stem} ({suffix})");
            suffix += 1;
        }
        let bytes = io::encode(&render(path)?, io::Format::Png, 0)?;
        let output = crate::share::temporary_export_path(&name, "png")?;
        exports.0.push(output.clone());
        std::fs::write(&output, bytes)
            .map_err(|error| format!("could not prepare {}: {error}", output.display()))?;
        files.push(output);
    }
    exports.0.clear();
    Ok(files)
}

fn render_source(capture: &Path) -> Option<Pixmap> {
    if is_video(capture) {
        return crate::video::thumbnail(capture);
    }
    match render_image(capture) {
        Ok(image) => Some(image),
        Err(error) => {
            eprintln!(
                "could not render thumbnail for {}: {error}",
                capture.display()
            );
            None
        }
    }
}

/// Counts [`make_thumbnails`] calls: workers from an older call stop, since
/// a newer one covers the tiles that are shown now.
static THUMBNAIL_PASS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Makes missing or stale thumbnails off the UI thread and shows each one
/// as it is ready. Several are made at once, in display order; each decodes
/// a full capture.
pub fn make_thumbnails(items: Vec<Item>) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let pass = THUMBNAIL_PASS.fetch_add(1, Ordering::AcqRel) + 1;
    let items = Arc::new(items);
    let next = Arc::new(AtomicUsize::new(0));
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
    let _ = std::fs::create_dir_all(cache_dir());
    for _ in 0..workers.min(items.len()) {
        let (items, next) = (items.clone(), next.clone());
        let spawned = std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || loop {
                if THUMBNAIL_PASS.load(Ordering::Acquire) != pass {
                    return;
                }
                let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    return;
                };
                make_thumbnail(item);
            });
        if spawned.is_err() {
            break;
        }
    }
}

fn make_thumbnail(item: &Item) {
    if !stale(&item.path) {
        return;
    }
    let Some(small) = render_source(&item.path).as_ref().and_then(shrink) else {
        return;
    };
    let thumb = thumbnail_path(&item.path);
    if io::encode(&small, io::Format::Png, 0)
        .ok()
        .and_then(|b| std::fs::write(&thumb, b).ok())
        .is_some()
    {
        // Sinks dispatch to the UI thread themselves.
        if let Some(sink) = item.sink() {
            let timestamp = modified(&thumb);
            *item
                .thumbnail_modified
                .lock()
                .expect("thumbnail lock poisoned") = timestamp;
            let _ = sink.set_thumbnail(thumb.to_string_lossy(), timestamp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiffshot_capture::library::CaptureKind;
    use jiffshot_capture::Rect;

    #[cfg(windows)]
    struct ShareFixture(PathBuf);

    #[cfg(windows)]
    impl ShareFixture {
        fn new() -> Self {
            let path = crate::share::temporary_export_path("Capture", "png").unwrap();
            let mut document = Document::blank(8, 8, jiffshot_doc::Rgba::RED);
            io::export(&document, &path).unwrap();
            document.add(
                jiffshot_doc::object::Kind::Blur {
                    rect: jiffshot_doc::Box2::new(0.0, 0.0, 8.0, 8.0),
                    mode: jiffshot_doc::object::BlurMode::Redact,
                    amount: 1.0,
                },
                jiffshot_doc::object::Style {
                    fill: jiffshot_doc::Rgba::BLACK,
                    ..Default::default()
                },
            );
            io::save_document(&document, &path.with_extension("jsd")).unwrap();
            Self(path)
        }
    }

    #[cfg(windows)]
    impl Drop for ShareFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn library_sharing_rejects_unreadable_edits_instead_of_returning_originals() {
        let fixture = ShareFixture::new();
        assert_eq!(
            jiffshot_doc::raster::pixel(&render_image(&fixture.0).unwrap(), 0, 0),
            jiffshot_doc::Rgba::BLACK
        );
        std::fs::write(fixture.0.with_extension("jsd"), b"damaged edits").unwrap();
        assert!(render_image(&fixture.0).is_err());
        assert!(shareable_files(std::slice::from_ref(&fixture.0), None, render_image).is_err());
        std::fs::remove_file(fixture.0.with_extension("jsd")).unwrap();
        assert_eq!(
            jiffshot_doc::raster::pixel(&render_image(&fixture.0).unwrap(), 0, 0),
            jiffshot_doc::Rgba::RED,
            "captures that genuinely have no edits remain supported"
        );
    }

    #[cfg(windows)]
    #[test]
    fn library_sharing_keeps_independent_snapshots_for_repeated_names() {
        let fixture = ShareFixture::new();
        let first = shareable_files(std::slice::from_ref(&fixture.0), None, render_image).unwrap();
        let document = Document::blank(8, 8, jiffshot_doc::Rgba::YELLOW);
        io::save_document(&document, &fixture.0.with_extension("jsd")).unwrap();
        let second = shareable_files(std::slice::from_ref(&fixture.0), None, render_image).unwrap();
        assert_ne!(first, second);
        assert_eq!(
            jiffshot_doc::raster::pixel(&io::load_image(&first[0]).unwrap(), 0, 0),
            jiffshot_doc::Rgba::BLACK
        );
        assert_eq!(
            jiffshot_doc::raster::pixel(&io::load_image(&second[0]).unwrap(), 0, 0),
            jiffshot_doc::Rgba::YELLOW
        );
        for path in first.iter().chain(&second) {
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn library_sharing_exports_unsaved_edits_and_retains_unedited_files() {
        let fixture = ShareFixture::new();
        std::fs::remove_file(fixture.0.with_extension("jsd")).unwrap();
        let targets = std::slice::from_ref(&fixture.0);
        let files = shareable_files(targets, None, |_| panic!("unedited source")).unwrap();
        assert_eq!(files, targets);
        let edited = shareable_files(targets, Some(&fixture.0), |_| {
            Ok(Document::blank(8, 8, jiffshot_doc::Rgba::BLACK).flatten())
        })
        .unwrap();
        assert_ne!(edited[0], fixture.0);
        assert_eq!(
            jiffshot_doc::raster::pixel(&io::load_image(&edited[0]).unwrap(), 0, 0),
            jiffshot_doc::Rgba::BLACK
        );
        std::fs::remove_dir_all(edited[0].parent().unwrap()).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn library_sharing_export_failure_aborts_the_transfer() {
        const SOURCE: &str = "JIFFSHOT_TEST_SHARE_FAILURE_SOURCE";
        if let Some(source) = std::env::var_os(SOURCE) {
            let result = shareable_files(&[source.into()], None, render_image);
            assert!(result.unwrap_err().contains("temporary sharing folder"));
            return;
        }
        let fixture = ShareFixture::new();
        let blocked = fixture.0.parent().unwrap().join("not-a-directory");
        std::fs::write(&blocked, b"occupied").unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "win::library::tests::library_sharing_export_failure_aborts_the_transfer",
                "--nocapture",
            ])
            .env(SOURCE, &fixture.0)
            .env("TMP", &blocked)
            .env("TEMP", &blocked)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("1 passed"), "{stdout}");
    }

    #[test]
    fn copied_paths_preserve_spaces_unicode_and_platform_line_endings() {
        let paths = [PathBuf::from("capture 雪.png"), PathBuf::from("recording.mp4")];
        let cwd = std::env::current_dir().unwrap();
        let first = cwd.join("capture 雪.png");
        let second = cwd.join("recording.mp4");
        assert_eq!(file_paths_text(&paths[..1]).unwrap(), first.to_str().unwrap());
        assert_eq!(
            file_paths_text(&paths).unwrap(),
            if cfg!(windows) {
                format!("{}\r\n{}", first.display(), second.display())
            } else {
                format!("{}\n{}", first.display(), second.display())
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn copied_paths_reject_unrepresentable_names() {
        use std::os::unix::ffi::OsStrExt;

        assert!(file_paths_text(&[PathBuf::from("capture\n2.png")]).is_err());
        let invalid = std::ffi::OsStr::from_bytes(b"capture\xff.png");
        assert!(file_paths_text(&[PathBuf::from(invalid)]).is_err());
    }

    fn entry(
        name: &str,
        age_hours: u64,
        app: Option<&str>,
        url: Option<&str>,
        tags: &[&str],
        pinned: bool,
    ) -> Entry {
        let meta = CaptureMeta {
            kind: CaptureKind::Region,
            rect: Rect::new(0, 0, 10, 10),
            width: 10,
            height: 10,
            captured_at: "2026-10-28T10:00:00".into(),
            window_title: Some(format!("{name} window")),
            process: app.map(str::to_owned),
            cursor_included: false,
            url: url.map(str::to_owned),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            pinned,
        };
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        Entry {
            path: PathBuf::from(format!("C:/lib/{name}.png")),
            meta: Some(meta),
            modified: now - Duration::from_secs(age_hours * 3600),
        }
    }

    #[test]
    fn search_filter_sort_and_pins() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let all = vec![
            entry(
                "alpha",
                1,
                Some("chrome.exe"),
                Some("https://docs.example.com/a?b"),
                &["docs"],
                false,
            ),
            entry("beta", 30, Some("code.exe"), None, &[], true),
            entry(
                "gamma",
                200,
                Some("chrome.exe"),
                None,
                &["Docs", "release"],
                false,
            ),
        ];
        let names = |v: Vec<Entry>| v.iter().map(|e| e.name()).collect::<Vec<_>>();
        assert_eq!(
            names(select(&all, "", "All", "Newest", now)),
            ["beta", "alpha", "gamma"],
            "pinned first"
        );
        assert_eq!(names(select(&all, "", "Today", "Newest", now)), ["alpha"]);
        assert_eq!(
            names(select(&all, "", "Last 7 days", "Oldest", now)),
            ["beta", "alpha"]
        );
        assert_eq!(
            names(select(&all, "CHROME window", "All", "Name", now)),
            ["alpha", "gamma"]
        );
        assert_eq!(
            names(select(&all, "", "Tag: docs", "Newest", now)),
            ["alpha", "gamma"]
        );
        assert_eq!(
            names(select(&all, "", "Site: docs.example.com", "Newest", now)),
            ["alpha"]
        );
        let f = filters(&all);
        assert!(
            f.contains(&"App: chrome.exe".to_string()) && f.contains(&"App: code.exe".to_string())
        );
        assert_eq!(
            f.iter().filter(|x| x.starts_with("Tag: ")).count(),
            2,
            "tags deduplicated ignoring case: {f:?}"
        );
        assert_eq!(parse_tags(" a, b ;; c ,A"), ["a", "b", "c"]);
    }

    #[test]
    fn unicode_tag_case_variants_share_one_filter_that_matches_both() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let all = vec![
            entry("first", 1, Some("Éditeur.exe"), None, &["École"], false),
            entry("second", 2, Some("éditeur.exe"), None, &["école"], false),
        ];
        let f = filters(&all);
        assert_eq!(
            f.iter().filter(|x| x.starts_with("Tag: ")).count(),
            1,
            "{f:?}"
        );
        assert_eq!(
            f.iter().filter(|x| x.starts_with("App: ")).count(),
            1,
            "{f:?}"
        );
        let tag = f.iter().find(|x| x.starts_with("Tag: ")).unwrap();
        let names = |v: Vec<Entry>| v.iter().map(|e| e.name()).collect::<Vec<_>>();
        assert_eq!(
            names(select(&all, "", tag, "Newest", now)),
            ["first", "second"]
        );
        let app = f.iter().find(|x| x.starts_with("App: ")).unwrap();
        assert_eq!(
            names(select(&all, "", app, "Newest", now)),
            ["first", "second"]
        );
    }

    #[test]
    fn closed_count_ignores_captures_no_longer_in_the_library() {
        let all = vec![entry("kept", 1, None, None, &[], false)];
        let closed = vec![all[0].path.clone(), PathBuf::from("C:/lib/deleted.png")];
        assert_eq!(closed_count(&all, &closed), 1);
        assert_eq!(closed_count(&[], &closed), 0);
    }

    #[test]
    fn site_filters_use_the_url_host_without_userinfo_or_port() {
        let mut item = entry(
            "capture",
            1,
            None,
            Some("https://agent:secret@docs.example.com:8443/page"),
            &[],
            false,
        );
        assert_eq!(item.site(), Some("docs.example.com"));
        item.meta.as_mut().unwrap().url = Some("https://[2001:db8::1]:8443/page".into());
        assert_eq!(item.site(), Some("[2001:db8::1]"));
    }

    #[test]
    fn labels_accept_unicode_in_date_like_names() {
        let renamed = entry("notes-for-review 雪雪", 1, None, None, &[], false);
        assert_eq!(
            Item::new(renamed, false, false, 88.0).label(),
            "notes-for-review 雪雪"
        );
        let captured = entry("Capture 2026-10-28 141503", 1, None, None, &[], false);
        assert_eq!(
            Item::new(captured, false, false, 88.0).label(),
            "Oct 28 14:15"
        );
    }

    #[test]
    fn unchanged_library_items_reuse_state_but_changed_content_does_not() {
        let source = entry("capture", 1, None, None, &["docs"], false);
        let previous = Item::new(source.clone(), false, false, 88.0);
        previous.set_unsaved(true);
        let mut unchanged = Item::new(source.clone(), true, true, 88.0);
        unchanged.reuse_from(&previous);
        assert!(
            Arc::ptr_eq(&unchanged.sink, &previous.sink),
            "retain the attached model"
        );
        assert!(*unchanged.current.lock().unwrap());
        assert!(*unchanged.selected.lock().unwrap());
        assert!(*unchanged.unsaved.lock().unwrap(), "retain unsaved state");

        let mut changed_tag = source.clone();
        changed_tag.meta.as_mut().unwrap().tags.push("new".into());
        let mut changed_file = source.clone();
        changed_file.modified += Duration::from_secs(1);
        let mut changed_pin = source.clone();
        changed_pin.meta.as_mut().unwrap().pinned = true;
        for changed in [changed_tag, changed_file, changed_pin] {
            let mut item = Item::new(changed, false, false, 88.0);
            item.reuse_from(&previous);
            assert!(
                !Arc::ptr_eq(&item.sink, &previous.sink),
                "changed content must refresh"
            );
        }
        let mut resized = Item::new(source.clone(), false, false, 132.0);
        resized.reuse_from(&previous);
        assert!(
            !Arc::ptr_eq(&resized.sink, &previous.sink),
            "changed tile size must refresh"
        );
        let mut thumbnail = Item::new(source, false, false, 88.0);
        *thumbnail.thumbnail_modified.lock().unwrap() =
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(123));
        thumbnail.reuse_from(&previous);
        assert!(
            !Arc::ptr_eq(&thumbnail.sink, &previous.sink),
            "overwritten thumbnails must reload"
        );
    }

    #[cfg(unix)]
    #[test]
    fn thumbnail_keys_preserve_case_and_native_path_bytes() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        assert_ne!(
            thumbnail_path(Path::new("/library/Example.png")),
            thumbnail_path(Path::new("/library/example.png"))
        );
        let invalid = |byte| {
            PathBuf::from(OsString::from_vec(vec![
                b'/', b'a', byte, b'.', b'p', b'n', b'g',
            ]))
        };
        assert_ne!(
            thumbnail_path(&invalid(0xfe)),
            thumbnail_path(&invalid(0xff))
        );
    }

    #[cfg(windows)]
    #[test]
    fn thumbnail_keys_preserve_unpaired_utf16() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        let path = |unit| {
            PathBuf::from(OsString::from_wide(&[
                b'C' as u16,
                b':' as u16,
                b'\\' as u16,
                unit,
                b'.' as u16,
                b'p' as u16,
                b'n' as u16,
                b'g' as u16,
            ]))
        };
        assert_ne!(thumbnail_path(&path(0xD800)), thumbnail_path(&path(0xD801)));
    }
}
