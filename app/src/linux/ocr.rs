//! Linux OCR backed by runtime-loaded system Tesseract (`dlopen`).
//!
//! Loading `libtesseract` dynamically avoids pinning release binaries to a
//! distro-specific SONAME (`libtesseract.so.5.5`, `liblept.so.5`, or
//! `libleptonica.so.6`) while letting Tesseract use the host distribution's
//! own Leptonica library.

use jiffshot_doc::editor::Analyzer;
use jiffshot_doc::smart::TextLine;
use jiffshot_doc::{IRect, Pixmap};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_uchar, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{self, NonNull};

/// `TessPageIteratorLevel::RIL_TEXTLINE` from `<tesseract/capi.h>`.
const RIL_TEXTLINE: c_int = 2;
/// `TessPageIteratorLevel::RIL_WORD` from `<tesseract/capi.h>`.
const RIL_WORD: c_int = 3;
/// Default DPI passed to Tesseract for screen captures without embedded DPI metadata.
const DEFAULT_SCREEN_PPI: c_int = 70;

/// Known `libtesseract` SONAMEs across Ubuntu/Debian, Arch, Fedora, openSUSE, and older distros.
const CANDIDATE_SONAMES: &[&str] = &[
    "libtesseract.so.5",
    "libtesseract.so.5.6",
    "libtesseract.so.5.5",
    "libtesseract.so.5.4",
    "libtesseract.so.5.3",
    "libtesseract.so.5.2",
    "libtesseract.so.5.1",
    "libtesseract.so.5.0",
    "libtesseract.so.4",
    "libtesseract.so",
];

/// Standard Linux library directories scanned when no known SONAME matched.
const STANDARD_LIB_DIRS: &[&str] = &[
    "/usr/lib64",
    "/usr/lib",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib/aarch64-linux-gnu",
    "/lib64",
    "/lib",
    "/lib/x86_64-linux-gnu",
    "/lib/aarch64-linux-gnu",
    "/usr/local/lib64",
    "/usr/local/lib",
    "/run/current-system/sw/lib",
];

/// Standard Linux `tessdata` directories scanned when English (`eng`) data is absent.
const STANDARD_TESSDATA_DIRS: &[&str] = &[
    "/usr/share/tessdata",
    "/usr/share/tesseract/tessdata",
    "/usr/local/share/tessdata",
    "/run/current-system/sw/share/tessdata",
];

#[repr(C)]
struct TessBaseAPI {
    _private: [u8; 0],
}

#[repr(C)]
struct TessResultIterator {
    _private: [u8; 0],
}

#[repr(C)]
struct TessPageIterator {
    _private: [u8; 0],
}

/// Resolved Tesseract C API entry points kept alive for the process lifetime.
struct TesseractLib {
    create: unsafe extern "C" fn() -> *mut TessBaseAPI,
    delete: unsafe extern "C" fn(*mut TessBaseAPI),
    init3: unsafe extern "C" fn(*mut TessBaseAPI, *const c_char, *const c_char) -> c_int,
    set_image: unsafe extern "C" fn(*mut TessBaseAPI, *const c_uchar, c_int, c_int, c_int, c_int),
    set_source_resolution: unsafe extern "C" fn(*mut TessBaseAPI, c_int),
    recognize: unsafe extern "C" fn(*mut TessBaseAPI, *mut c_void) -> c_int,
    get_iterator: unsafe extern "C" fn(*mut TessBaseAPI) -> *mut TessResultIterator,
    clear: unsafe extern "C" fn(*mut TessBaseAPI),
    result_iterator_delete: unsafe extern "C" fn(*mut TessResultIterator),
    result_iterator_get_page_iterator_const:
        unsafe extern "C" fn(*const TessResultIterator) -> *const TessPageIterator,
    result_iterator_next: unsafe extern "C" fn(*mut TessResultIterator, c_int) -> c_int,
    result_iterator_get_utf8_text:
        unsafe extern "C" fn(*const TessResultIterator, c_int) -> *mut c_char,
    page_iterator_is_at_beginning_of: unsafe extern "C" fn(*const TessPageIterator, c_int) -> c_int,
    page_iterator_bounding_box: unsafe extern "C" fn(
        *const TessPageIterator,
        c_int,
        *mut c_int,
        *mut c_int,
        *mut c_int,
        *mut c_int,
    ) -> c_int,
    delete_text: unsafe extern "C" fn(*const c_char),
}

// Keep a successfully loaded library handle open for the process lifetime;
// failures are not cached so installing Tesseract later works without restart.
static LOADED_LIBRARY: Mutex<Option<&'static TesseractLib>> = Mutex::new(None);

fn last_dlerror() -> String {
    // SAFETY: `dlerror` returns either null or a NUL-terminated error string for the current thread.
    let err = unsafe { libc::dlerror() };
    if err.is_null() {
        "unknown dynamic linker error".to_owned()
    } else {
        // SAFETY: `err` is non-null and guaranteed NUL-terminated by POSIX `dlerror`.
        unsafe { CStr::from_ptr(err) }
            .to_string_lossy()
            .into_owned()
    }
}

/// Resolves a function symbol `F` from an open `dlopen` handle.
///
/// # Safety
/// `handle` must be a valid non-null handle returned by `libc::dlopen`, and `F`
/// must match the C ABI signature of `name` in that library.
unsafe fn load_symbol<F: Copy>(handle: *mut c_void, name: &CStr) -> Result<F, String> {
    assert_eq!(
        std::mem::size_of::<F>(),
        std::mem::size_of::<*mut c_void>(),
        "function pointer size must match dlsym pointer size"
    );
    // SAFETY: Clearing any prior error on this thread before calling `dlsym`.
    unsafe { libc::dlerror() };
    // SAFETY: `handle` is valid per caller contract and `name` is NUL-terminated.
    let symbol = unsafe { libc::dlsym(handle, name.as_ptr()) };
    // SAFETY: Checking thread-local dynamic linker error state after `dlsym`.
    let err = unsafe { libc::dlerror() };
    if !err.is_null() || symbol.is_null() {
        let detail = if err.is_null() {
            "symbol resolved to null".to_owned()
        } else {
            // SAFETY: `err` is non-null and NUL-terminated.
            unsafe { CStr::from_ptr(err) }
                .to_string_lossy()
                .into_owned()
        };
        return Err(format!(
            "missing symbol {}: {detail}",
            name.to_string_lossy()
        ));
    }
    // SAFETY: `symbol` is a non-null function pointer from `dlsym` matching `F` per caller contract.
    Ok(unsafe { std::mem::transmute_copy(&symbol) })
}

fn try_open_library(candidate: &CStr) -> Result<TesseractLib, String> {
    // SAFETY: `candidate` is NUL-terminated; `RTLD_NOW | RTLD_LOCAL` eagerly
    // resolves Tesseract's own dependencies (such as the distro's Leptonica) and
    // isolates its symbols from the global namespace.
    let handle = unsafe { libc::dlopen(candidate.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if handle.is_null() {
        return Err(last_dlerror());
    }

    // SAFETY: `handle` is a live `dlopen` handle and each signature matches `<tesseract/capi.h>`.
    let resolved = (|| unsafe {
        Ok(TesseractLib {
            create: load_symbol(handle, c"TessBaseAPICreate")?,
            delete: load_symbol(handle, c"TessBaseAPIDelete")?,
            init3: load_symbol(handle, c"TessBaseAPIInit3")?,
            set_image: load_symbol(handle, c"TessBaseAPISetImage")?,
            set_source_resolution: load_symbol(handle, c"TessBaseAPISetSourceResolution")?,
            recognize: load_symbol(handle, c"TessBaseAPIRecognize")?,
            get_iterator: load_symbol(handle, c"TessBaseAPIGetIterator")?,
            clear: load_symbol(handle, c"TessBaseAPIClear")?,
            result_iterator_delete: load_symbol(handle, c"TessResultIteratorDelete")?,
            result_iterator_get_page_iterator_const: load_symbol(
                handle,
                c"TessResultIteratorGetPageIteratorConst",
            )?,
            result_iterator_next: load_symbol(handle, c"TessResultIteratorNext")?,
            result_iterator_get_utf8_text: load_symbol(handle, c"TessResultIteratorGetUTF8Text")?,
            page_iterator_is_at_beginning_of: load_symbol(
                handle,
                c"TessPageIteratorIsAtBeginningOf",
            )?,
            page_iterator_bounding_box: load_symbol(handle, c"TessPageIteratorBoundingBox")?,
            delete_text: load_symbol(handle, c"TessDeleteText")?,
        })
    })();

    if resolved.is_err() {
        // SAFETY: `handle` is a valid non-null handle and no resolved symbols escaped.
        unsafe {
            libc::dlclose(handle);
        }
    }
    resolved
}

/// Parses a `libtesseract.so.<major>[.<minor>...]` filename into its numeric version parts.
fn parse_tesseract_soname_version(name: &str) -> Option<Vec<u32>> {
    let suffix = name.strip_prefix("libtesseract.so.")?;
    if suffix.is_empty() {
        return None;
    }
    let parts: Option<Vec<u32>> = suffix
        .split('.')
        .map(|part| part.parse::<u32>().ok())
        .collect();
    let parts = parts?;
    let &major = parts.first()?;
    (major >= 4).then_some(parts)
}

/// Finds versioned `libtesseract.so.*` files in `dirs`, preferring Tesseract 5.x highest-first.
fn discover_library_paths(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen_dirs = HashSet::new();
    let mut matches: Vec<(Vec<u32>, PathBuf)> = Vec::new();

    for dir in dirs {
        if !seen_dirs.insert(dir.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let Some(version) = parse_tesseract_soname_version(name) else {
                continue;
            };
            matches.push((version, entry.path()));
        }
    }

    matches.sort_by(|(ver_a, path_a), (ver_b, path_b)| {
        let major_rank = |ver: &[u32]| match ver.first().copied() {
            Some(5) => 0u8,
            Some(major) if major > 5 => 1u8,
            _ => 2u8,
        };
        major_rank(ver_a)
            .cmp(&major_rank(ver_b))
            .then_with(|| ver_b.cmp(ver_a))
            .then_with(|| path_a.cmp(path_b))
    });

    let mut seen_paths = HashSet::new();
    matches
        .into_iter()
        .map(|(_, path)| path)
        .filter(|path| seen_paths.insert(path.clone()))
        .collect()
}

fn library_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(ld_library_path) = std::env::var_os("LD_LIBRARY_PATH") {
        dirs.extend(
            std::env::split_paths(&ld_library_path).filter(|path| !path.as_os_str().is_empty()),
        );
    }
    dirs.extend(STANDARD_LIB_DIRS.iter().map(PathBuf::from));
    dirs
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CandidateFailure {
    candidate: String,
    error: String,
    candidate_missing: bool,
}

/// Returns true when `dlerror` indicates `candidate` itself was not found, rather
/// than a broken transitive dependency, ABI mismatch, or missing C API symbol.
fn is_candidate_missing(candidate: &str, dlerror: &str) -> bool {
    dlerror
        .strip_prefix(candidate)
        .is_some_and(|rest| rest.starts_with(": cannot open shared object file"))
}

/// Picks the most actionable `dlopen` failure: any real load/symbol error on a
/// discovered library beats a trailing "file not found" on a fallback candidate.
fn select_load_error(failures: &[CandidateFailure]) -> String {
    let chosen = failures
        .iter()
        .find(|failure| !failure.candidate_missing)
        .or_else(|| failures.first());
    match chosen {
        Some(failure) => format!("{}: {}", failure.candidate, failure.error),
        None => "no candidate Tesseract libraries were probed".to_owned(),
    }
}

fn load_tesseract() -> Result<&'static TesseractLib, String> {
    let mut cached = LOADED_LIBRARY.lock();
    if let Some(lib) = *cached {
        return Ok(lib);
    }

    let mut failures = Vec::new();
    for &soname in CANDIDATE_SONAMES {
        let Ok(c_name) = CString::new(soname) else {
            continue;
        };
        match try_open_library(&c_name) {
            Ok(lib) => {
                let leaked: &'static TesseractLib = Box::leak(Box::new(lib));
                *cached = Some(leaked);
                return Ok(leaked);
            }
            Err(error) => failures.push(CandidateFailure {
                candidate_missing: is_candidate_missing(soname, &error),
                candidate: soname.to_owned(),
                error,
            }),
        }
    }

    for path in discover_library_paths(&library_search_dirs()) {
        let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
            continue;
        };
        let display = path.display().to_string();
        match try_open_library(&c_path) {
            Ok(lib) => {
                let leaked: &'static TesseractLib = Box::leak(Box::new(lib));
                *cached = Some(leaked);
                return Ok(leaked);
            }
            Err(error) => failures.push(CandidateFailure {
                candidate_missing: is_candidate_missing(&display, &error),
                candidate: display,
                error,
            }),
        }
    }

    let detail = select_load_error(&failures);
    Err(format!(
        "could not load Tesseract OCR library ({detail}); install Tesseract and English language data \
         (for example: Ubuntu/Debian libtesseract5 + tesseract-ocr-eng, Fedora tesseract + tesseract-langpack-eng, \
         Arch tesseract + tesseract-data-eng, openSUSE tesseract-ocr + tesseract-ocr-traineddata-english)"
    ))
}

struct TessHandle {
    lib: &'static TesseractLib,
    raw: NonNull<TessBaseAPI>,
}

// SAFETY: Each `TessHandle` uniquely owns its `TessBaseAPI` instance and only
// calls into it through `&mut self`; Tesseract permits distinct `TessBaseAPI`
// instances to be moved between threads as long as one instance is not used
// concurrently.
unsafe impl Send for TessHandle {}

impl Drop for TessHandle {
    fn drop(&mut self) {
        // SAFETY: `self.raw` was created by `TessBaseAPICreate` and is uniquely owned here.
        unsafe { (self.lib.delete)(self.raw.as_ptr()) };
    }
}

struct ResultIterator<'a> {
    lib: &'static TesseractLib,
    raw: NonNull<TessResultIterator>,
    page: *const TessPageIterator,
    _owner: &'a mut TessHandle,
}

impl<'a> ResultIterator<'a> {
    fn new(owner: &'a mut TessHandle) -> Option<Self> {
        // SAFETY: `owner.raw` is a recognized `TessBaseAPI` handle.
        let raw = unsafe { (owner.lib.get_iterator)(owner.raw.as_ptr()) };
        let raw = NonNull::new(raw)?;
        // SAFETY: `raw` is a valid non-null `TessResultIterator`; the returned page iterator
        // borrows from `raw` and stays valid until `raw` is deleted in `Drop`.
        let page = unsafe { (owner.lib.result_iterator_get_page_iterator_const)(raw.as_ptr()) };
        if page.is_null() {
            // SAFETY: `raw` was returned by `TessBaseAPIGetIterator` and has not been freed.
            unsafe { (owner.lib.result_iterator_delete)(raw.as_ptr()) };
            return None;
        }
        Some(Self {
            lib: owner.lib,
            raw,
            page,
            _owner: owner,
        })
    }

    fn is_at_beginning_of(&self, level: c_int) -> bool {
        // SAFETY: `self.page` is a valid non-null page iterator tied to `self.raw`.
        unsafe { (self.lib.page_iterator_is_at_beginning_of)(self.page, level) != 0 }
    }

    fn bounding_box(&self, level: c_int, max_w: i32, max_h: i32) -> Option<IRect> {
        let (mut left, mut top, mut right, mut bottom) = (0, 0, 0, 0);
        // SAFETY: `self.page` is valid and all four output pointers refer to stack integers.
        let ok = unsafe {
            (self.lib.page_iterator_bounding_box)(
                self.page,
                level,
                &mut left,
                &mut top,
                &mut right,
                &mut bottom,
            )
        };
        if ok == 0 {
            return None;
        }
        let left = left.clamp(0, max_w);
        let top = top.clamp(0, max_h);
        let right = right.clamp(0, max_w);
        let bottom = bottom.clamp(0, max_h);
        if right <= left || bottom <= top {
            return None;
        }
        Some(IRect::new(left, top, right - left, bottom - top))
    }

    fn utf8_text(&self, level: c_int) -> Option<String> {
        // SAFETY: `self.raw` is a valid `TessResultIterator`; returned buffer is freed below.
        let text = unsafe { (self.lib.result_iterator_get_utf8_text)(self.raw.as_ptr(), level) };
        if text.is_null() {
            return None;
        }
        // SAFETY: `text` is a non-null NUL-terminated string allocated by Tesseract.
        let owned = unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: `text` was allocated by `TessResultIteratorGetUTF8Text` and freed with `TessDeleteText`.
        unsafe { (self.lib.delete_text)(text) };
        Some(owned)
    }

    fn next(&mut self, level: c_int) -> bool {
        // SAFETY: `self.raw` is a valid `TessResultIterator`.
        unsafe { (self.lib.result_iterator_next)(self.raw.as_ptr(), level) != 0 }
    }
}

impl Drop for ResultIterator<'_> {
    fn drop(&mut self) {
        // SAFETY: `self.raw` was allocated by `TessBaseAPIGetIterator` and is uniquely owned here.
        unsafe { (self.lib.result_iterator_delete)(self.raw.as_ptr()) };
    }
}

/// Maps a POSIX locale tag (such as `fr_CA.UTF-8`) to its Tesseract language code.
fn locale_to_tesseract_lang(locale: &str) -> Option<&'static str> {
    let primary = locale
        .split(['.', '@'])
        .next()?
        .split(['_', '-'])
        .next()?
        .to_ascii_lowercase();
    match primary.as_str() {
        "de" => Some("deu"),
        "en" => Some("eng"),
        "es" => Some("spa"),
        "fr" => Some("fra"),
        "it" => Some("ita"),
        "ja" => Some("jpn"),
        "ko" => Some("kor"),
        "nl" => Some("nld"),
        "pl" => Some("pol"),
        "pt" => Some("por"),
        "ru" => Some("rus"),
        "sv" => Some("swe"),
        "uk" => Some("ukr"),
        "zh" => {
            if locale.to_ascii_uppercase().contains("TW")
                || locale.to_ascii_uppercase().contains("HK")
            {
                Some("chi_tra")
            } else {
                Some("chi_sim")
            }
        }
        _ => None,
    }
}

fn current_locale_tesseract_lang() -> Option<&'static str> {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var) {
            if let Some(lang) = locale_to_tesseract_lang(&value) {
                return Some(lang);
            }
        }
    }
    None
}

fn tessdata_search_dirs() -> Vec<PathBuf> {
    if let Some(prefix) = std::env::var_os("TESSDATA_PREFIX") {
        if !prefix.is_empty() {
            let prefix = PathBuf::from(prefix);
            let nested = prefix.join("tessdata");
            return vec![prefix, nested];
        }
    }
    let mut dirs: Vec<PathBuf> = STANDARD_TESSDATA_DIRS.iter().map(PathBuf::from).collect();
    // Debian/Ubuntu place tessdata under `/usr/share/tesseract-ocr/<major>/tessdata`.
    if let Ok(entries) = std::fs::read_dir("/usr/share/tesseract-ocr") {
        let mut versioned: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path().join("tessdata"))
            .filter(|path| path.is_dir())
            .collect();
        versioned.sort();
        versioned.reverse();
        dirs.extend(versioned);
    }
    dirs
}

/// Discovers installed non-English `.traineddata` languages in `dirs`, preferring
/// `preferred` (if present) and skipping auxiliary non-OCR models like `osd`.
fn discover_fallback_languages(dirs: &[PathBuf], preferred: Option<&str>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut languages = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let Some(lang) = name.strip_suffix(".traineddata") else {
                continue;
            };
            if lang.is_empty() || matches!(lang, "eng" | "osd" | "equ" | "snum") {
                continue;
            }
            if seen.insert(lang.to_owned()) {
                languages.push(lang.to_owned());
            }
        }
    }
    languages.sort_by(|a, b| {
        let a_pref = preferred.is_some_and(|pref| pref == a);
        let b_pref = preferred.is_some_and(|pref| pref == b);
        b_pref.cmp(&a_pref).then_with(|| a.cmp(b))
    });
    languages
}

pub struct Recognizer {
    api: TessHandle,
}

impl Recognizer {
    pub fn new() -> Result<Self, String> {
        let lib = load_tesseract()?;
        // SAFETY: `TessBaseAPICreate` takes no arguments and returns a new handle or null.
        let raw = unsafe { (lib.create)() };
        let Some(raw) = NonNull::new(raw) else {
            return Err("could not allocate Tesseract OCR instance".to_owned());
        };
        let handle = TessHandle { lib, raw };
        // SAFETY: `handle.raw` is valid; null datapath uses Tesseract's default search path.
        if unsafe { (lib.init3)(handle.raw.as_ptr(), ptr::null(), c"eng".as_ptr()) } == 0 {
            return Ok(Self { api: handle });
        }

        let preferred = current_locale_tesseract_lang();
        for lang in discover_fallback_languages(&tessdata_search_dirs(), preferred) {
            let Ok(c_lang) = CString::new(lang) else {
                continue;
            };
            // SAFETY: `handle.raw` is valid and `c_lang` is NUL-terminated.
            if unsafe { (lib.init3)(handle.raw.as_ptr(), ptr::null(), c_lang.as_ptr()) } == 0 {
                return Ok(Self { api: handle });
            }
        }

        Err(
            "could not initialize Tesseract OCR language data; install English language data \
             (tesseract-ocr-eng, tesseract-langpack-eng, tesseract-data-eng, or \
             tesseract-ocr-traineddata-english)"
                .to_owned(),
        )
    }

    pub fn recognize(&mut self, image: &Pixmap) -> Result<Vec<TextLine>, String> {
        self.recognize_area(image, IRect::of_size(image.width(), image.height()))
    }

    /// Composites premultiplied pixels over opaque white into packed 24-bit RGB bytes.
    fn rgb_pixels(image: &Pixmap) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(image.pixels().len().saturating_mul(3));
        for pixel in image.pixels() {
            let inverse_alpha = 255 - pixel.alpha() as u16;
            let composite = |channel: u8| (channel as u16 + inverse_alpha).min(255) as u8;
            rgb.push(composite(pixel.red()));
            rgb.push(composite(pixel.green()));
            rgb.push(composite(pixel.blue()));
        }
        rgb
    }

    fn recognize_area(&mut self, image: &Pixmap, area: IRect) -> Result<Vec<TextLine>, String> {
        let Some(area) = area.intersect(&IRect::of_size(image.width(), image.height())) else {
            return Ok(Vec::new());
        };
        let Some(part) = jiffshot_doc::raster::extract(image, area) else {
            return Ok(Vec::new());
        };

        let width = i32::try_from(part.width())
            .map_err(|_| "selected OCR image width exceeds Tesseract limits".to_owned())?;
        let height = i32::try_from(part.height())
            .map_err(|_| "selected OCR image height exceeds Tesseract limits".to_owned())?;
        let bytes_per_line = width
            .checked_mul(3)
            .ok_or_else(|| "selected OCR image stride exceeds Tesseract limits".to_owned())?;
        let rgb = Self::rgb_pixels(&part);

        let lib = self.api.lib;
        // SAFETY: `rgb` holds `width * height * 3` contiguous bytes matching `bytes_per_pixel = 3`
        // and `bytes_per_line = width * 3`; Tesseract copies the image before returning.
        unsafe {
            (lib.set_image)(
                self.api.raw.as_ptr(),
                rgb.as_ptr(),
                width,
                height,
                3,
                bytes_per_line,
            );
            (lib.set_source_resolution)(self.api.raw.as_ptr(), DEFAULT_SCREEN_PPI);
        }

        // SAFETY: An image has just been provided to `self.api.raw`.
        if unsafe { (lib.recognize)(self.api.raw.as_ptr(), ptr::null_mut()) } != 0 {
            // SAFETY: Clearing resets per-image buffers inside Tesseract.
            unsafe { (lib.clear)(self.api.raw.as_ptr()) };
            return Err("Tesseract could not recognize the selected image".to_owned());
        }

        let mut result = Vec::new();
        if let Some(mut iter) = ResultIterator::new(&mut self.api) {
            let mut current_line: Option<TextLine> = None;
            loop {
                if iter.is_at_beginning_of(RIL_TEXTLINE) || current_line.is_none() {
                    if let Some(line) = current_line.take() {
                        if !line.text.is_empty() {
                            result.push(line);
                        }
                    }
                    if let (Some(line_rect), Some(line_text)) = (
                        iter.bounding_box(RIL_TEXTLINE, width, height),
                        iter.utf8_text(RIL_TEXTLINE),
                    ) {
                        let trimmed = line_text.trim();
                        if !trimmed.is_empty() {
                            current_line = Some(TextLine {
                                area: IRect::new(
                                    area.x + line_rect.x,
                                    area.y + line_rect.y,
                                    line_rect.w,
                                    line_rect.h,
                                ),
                                text: trimmed.to_owned(),
                                words: Vec::new(),
                            });
                        }
                    }
                }

                if let Some(line) = current_line.as_mut() {
                    if let (Some(word_rect), Some(word_text)) = (
                        iter.bounding_box(RIL_WORD, width, height),
                        iter.utf8_text(RIL_WORD),
                    ) {
                        let trimmed = word_text.trim();
                        if !trimmed.is_empty() {
                            line.words.push((
                                IRect::new(
                                    area.x + word_rect.x,
                                    area.y + word_rect.y,
                                    word_rect.w,
                                    word_rect.h,
                                ),
                                trimmed.to_owned(),
                            ));
                        }
                    }
                }

                if !iter.next(RIL_WORD) {
                    break;
                }
            }
            if let Some(line) = current_line {
                if !line.text.is_empty() {
                    result.push(line);
                }
            }
        }

        // SAFETY: All iterators have been dropped; clearing releases Tesseract's image buffer.
        unsafe { (lib.clear)(self.api.raw.as_ptr()) };
        Ok(result)
    }
}

impl Analyzer for Recognizer {
    fn text_in(&mut self, image: &Pixmap, area: IRect) -> Vec<TextLine> {
        match self.recognize_area(image, area) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("Linux OCR failed: {error}");
                Vec::new()
            }
        }
    }

    fn try_text_in(&mut self, image: &Pixmap, area: IRect) -> Result<Vec<TextLine>, String> {
        self.recognize_area(image, area)
    }
}

/// Defers `libtesseract` loading and language initialization until OCR is invoked.
///
/// Initialization failures are not cached, so installing Tesseract later enables
/// Text Replace without restarting the editor.
#[derive(Default)]
pub struct LazyRecognizer {
    inner: Option<Recognizer>,
}

impl LazyRecognizer {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Analyzer for LazyRecognizer {
    fn text_in(&mut self, image: &Pixmap, area: IRect) -> Vec<TextLine> {
        match self.try_text_in(image, area) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("Linux OCR failed: {error}");
                Vec::new()
            }
        }
    }

    fn try_text_in(&mut self, image: &Pixmap, area: IRect) -> Result<Vec<TextLine>, String> {
        let recognizer = match self.inner.as_mut() {
            Some(recognizer) => recognizer,
            None => self.inner.insert(Recognizer::new()?),
        };
        recognizer.recognize_area(image, area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiffshot_doc::object::{Kind, Style};
    use jiffshot_doc::{Box2, Document, Rgba};

    #[test]
    fn rgb_pixels_composites_transparency_over_white() {
        let mut image = Pixmap::new(2, 1).expect("a 2x1 pixmap should be valid");
        // Transparent pixel -> white (255, 255, 255); opaque black -> (0, 0, 0).
        image.pixels_mut()[0] = tiny_skia::PremultipliedColorU8::TRANSPARENT;
        image.pixels_mut()[1] =
            tiny_skia::PremultipliedColorU8::from_rgba(0, 0, 0, 255).expect("opaque black");
        assert_eq!(Recognizer::rgb_pixels(&image), vec![255, 255, 255, 0, 0, 0]);
    }

    #[test]
    fn parses_and_orders_tesseract_sonames_across_distros() {
        assert_eq!(
            parse_tesseract_soname_version("libtesseract.so.5"),
            Some(vec![5])
        );
        assert_eq!(
            parse_tesseract_soname_version("libtesseract.so.5.5"),
            Some(vec![5, 5])
        );
        assert_eq!(
            parse_tesseract_soname_version("libtesseract.so.5.0.5"),
            Some(vec![5, 0, 5])
        );
        assert_eq!(
            parse_tesseract_soname_version("libtesseract.so.4"),
            Some(vec![4])
        );
        assert_eq!(parse_tesseract_soname_version("libtesseract.so.3"), None);
        assert_eq!(parse_tesseract_soname_version("libtesseract.so"), None);
        assert_eq!(
            parse_tesseract_soname_version("libtesseract.so.5.bad"),
            None
        );

        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "libtesseract.so.4",
            "libtesseract.so.5",
            "libtesseract.so.5.0.5",
            "libtesseract.so.5.5",
            "libtesseract.so.5.6",
            "libtesseract.so.3",
            "liblept.so.5",
        ] {
            std::fs::write(dir.path().join(name), b"").expect("create fake library entry");
        }
        let discovered: Vec<String> =
            discover_library_paths(&[dir.path().to_path_buf(), dir.path().to_path_buf()])
                .into_iter()
                .map(|path| {
                    path.file_name()
                        .expect("file name")
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
        assert_eq!(
            discovered,
            vec![
                "libtesseract.so.5.6",
                "libtesseract.so.5.5",
                "libtesseract.so.5.0.5",
                "libtesseract.so.5",
                "libtesseract.so.4",
            ]
        );
    }

    #[test]
    fn recognizes_text_from_an_image() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/images/editor.png");
        let document = jiffshot_doc::io::open(&path).expect("editor screenshot should load");
        let mut recognizer = Recognizer::new().expect("Tesseract should initialize");
        let area = IRect::new(400, 300, 300, 100);
        let lines = recognizer.text_in(document.background(), area);

        assert!(
            lines
                .iter()
                .any(|line| line.text.to_ascii_lowercase().contains("capture")),
            "OCR should recognize text from a cropped image region; got {lines:?}"
        );
        assert!(
            lines.iter().any(|line| !line.words.is_empty()),
            "OCR should return word bounds for Text Replace"
        );
        assert!(
            lines
                .iter()
                .flat_map(|line| &line.words)
                .all(|(word_area, _)| {
                    word_area.x >= area.x
                        && word_area.y >= area.y
                        && word_area.x + word_area.w <= area.x + area.w
                        && word_area.y + word_area.h <= area.y + area.h
                }),
            "word positions should be relative to the original image, not the OCR crop"
        );
    }

    #[test]
    fn text_replace_creates_editable_objects_from_recognized_text() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/images/editor.png");
        let document = jiffshot_doc::io::open(&path).expect("editor screenshot should load");
        let mut editor = jiffshot_doc::editor::Editor::new(document);
        editor.analyzer = Some(Box::new(
            Recognizer::new().expect("Tesseract should initialize"),
        ));
        editor.set_tool(jiffshot_doc::editor::Tool::TextReplace);
        let start = jiffshot_doc::Pt::new(400.0, 300.0);
        let end = jiffshot_doc::Pt::new(700.0, 400.0);
        let modifiers = jiffshot_doc::editor::Modifiers::default();
        editor.pointer_down(start, modifiers, 4.0);
        editor.pointer_up(end, modifiers);

        assert!(
            !editor.document().objects.is_empty(),
            "Text Replace should create editable text objects from the selected text"
        );
        assert_ne!(
            editor.take_events() & jiffshot_doc::editor::EVENT_FOCUS_TEXT,
            0,
            "Text Replace should request focus for the first recognized text object"
        );
    }

    #[test]
    fn full_document_recognition_drives_conservative_smart_redaction() {
        let mut document = Document::blank(900, 160, Rgba::WHITE);
        document.add(
            Kind::Text {
                rect: Box2::from_xywh(20.0, 20.0, 850.0, 100.0),
                text: "Contact test@example.com".to_owned(),
            },
            Style {
                font: "DejaVu Sans".to_owned(),
                font_size: 48.0,
                text_color: Rgba::BLACK,
                width: 0.0,
                ..Style::default()
            },
        );
        let mut recognizer = Recognizer::new().expect("Tesseract should initialize");
        let lines = recognizer
            .recognize(&document.flatten())
            .expect("full-image text recognition should succeed");
        assert!(
            lines
                .iter()
                .any(|line| line.text.contains("test@example.com")),
            "OCR should recognize the email in the rendered document: {lines:?}"
        );
        let mut editor = jiffshot_doc::editor::Editor::new(document);
        assert_eq!(crate::linux::editor::smart_redact(&mut editor, &lines), 1);
        assert!(
            matches!(
                editor.document().objects.last().map(|object| &object.kind),
                Some(Kind::Blur {
                    mode: jiffshot_doc::object::BlurMode::Redact,
                    ..
                })
            ),
            "recognized sensitive text should produce an editable redaction"
        );
    }

    #[test]
    fn select_load_error_preserves_dependency_or_symbol_failures_over_missing_candidates() {
        assert!(is_candidate_missing(
            "libtesseract.so.5",
            "libtesseract.so.5: cannot open shared object file: No such file or directory"
        ));
        assert!(
            !is_candidate_missing(
                "libtesseract.so.5",
                "liblept.so.5: cannot open shared object file: No such file or directory"
            ),
            "missing transitive dependency must not be classified as candidate missing"
        );
        assert!(!is_candidate_missing(
            "libtesseract.so.5",
            "missing symbol TessBaseAPIInit3: undefined symbol"
        ));

        let missing_only = vec![
            CandidateFailure {
                candidate: "libtesseract.so.5".to_owned(),
                error:
                    "libtesseract.so.5: cannot open shared object file: No such file or directory"
                        .to_owned(),
                candidate_missing: true,
            },
            CandidateFailure {
                candidate: "libtesseract.so".to_owned(),
                error: "libtesseract.so: cannot open shared object file: No such file or directory"
                    .to_owned(),
                candidate_missing: true,
            },
        ];
        assert!(
            select_load_error(&missing_only).starts_with("libtesseract.so.5:"),
            "all-missing fallback should report the primary SONAME, not unversioned libtesseract.so"
        );

        let mixed = vec![
            CandidateFailure {
                candidate: "libtesseract.so.5".to_owned(),
                error: "liblept.so.5: cannot open shared object file: No such file or directory"
                    .to_owned(),
                candidate_missing: false,
            },
            CandidateFailure {
                candidate: "libtesseract.so".to_owned(),
                error: "libtesseract.so: cannot open shared object file: No such file or directory"
                    .to_owned(),
                candidate_missing: true,
            },
        ];
        assert!(
            select_load_error(&mixed).contains("liblept.so.5"),
            "transitive dependency error must not be overwritten by later missing candidates"
        );
    }

    #[test]
    fn discover_fallback_languages_prefers_locale_and_skips_non_ocr_models() {
        assert_eq!(locale_to_tesseract_lang("fr_CA.UTF-8"), Some("fra"));
        assert_eq!(locale_to_tesseract_lang("de_DE@euro"), Some("deu"));
        assert_eq!(locale_to_tesseract_lang("zh_TW.UTF-8"), Some("chi_tra"));
        assert_eq!(locale_to_tesseract_lang("zh_CN.UTF-8"), Some("chi_sim"));
        assert_eq!(locale_to_tesseract_lang("C"), None);

        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "eng.traineddata",
            "osd.traineddata",
            "equ.traineddata",
            "snum.traineddata",
            "deu.traineddata",
            "fra.traineddata",
            "spa.traineddata",
            "readme.txt",
        ] {
            std::fs::write(dir.path().join(name), b"").expect("create fake traineddata");
        }
        assert_eq!(
            discover_fallback_languages(&[dir.path().to_path_buf()], Some("fra")),
            vec!["fra", "deu", "spa"]
        );
        assert_eq!(
            discover_fallback_languages(&[dir.path().to_path_buf()], None),
            vec!["deu", "fra", "spa"]
        );
    }

    #[test]
    fn lazy_recognizer_defers_initialization_until_use() {
        let mut lazy = LazyRecognizer::new();
        assert!(lazy.inner.is_none());
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/images/editor.png");
        let document = jiffshot_doc::io::open(&path).expect("editor screenshot should load");
        let lines = lazy
            .try_text_in(document.background(), IRect::new(400, 300, 300, 100))
            .expect("lazy OCR should initialize on first use");
        assert!(lazy.inner.is_some());
        assert!(
            lines
                .iter()
                .any(|line| line.text.to_ascii_lowercase().contains("capture")),
            "lazy OCR should recognize text; got {lines:?}"
        );
    }
}
