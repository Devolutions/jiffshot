//! Self-update for the portable (zip) Windows build.
//!
//! MSIX packages update through App Installer (`msix_update`) and the MSI is
//! left to its installer; a portable copy has neither, so it updates itself
//! from GitHub Releases. It checks for a newer release once a day while
//! "Check for updates automatically" is on (Preferences > Updates) and
//! announces it with a toast; "Check for updates…" (tray menu, editor's Help
//! menu) checks now and offers to install. Installing downloads the
//! architecture's portable zip and SHA256SUMS.txt, checks the zip's hash and
//! the Devolutions Authenticode signature of every binary in it, then, once
//! the capture side is idle and the editor has saved its work, swaps the
//! files in the portable folder (the old ones move to `.jiffshot-update`) and
//! restarts. The old executable, run from that backup, waits for this process
//! to exit before starting the new one, so the restart works whichever
//! version it starts; the next start removes the backup.

mod http;
mod install;
mod release;
mod trust;

use release::{Release, Version};
use rustolonia::AppScope;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const LATEST_RELEASE: &str = "https://api.github.com/repos/Devolutions/jiffshot/releases/latest";
/// The folder, beside the executable, that holds downloads and the files an
/// update replaced.
const STAGING: &str = ".jiffshot-update";
/// Left in [`STAGING`] for the new version to announce the update.
const UPDATED_MARKER: &str = "updated.txt";
/// The old executable's hidden command that restarts into the new one.
const FINISH_FLAG: &str = "--finish-portable-update";

const FIRST_CHECK: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(60 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_JSON: u64 = 1024 * 1024;
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;

/// A check or an install is under way.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The newest version an automatic check has announced this session.
static ANNOUNCED: Mutex<Option<Version>> = Mutex::new(None);

/// The portable folder Jiffshot runs from, or `None` when it is installed
/// (MSIX package or the MSI's install folder).
pub(crate) fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| match portable_folder() {
            Ok(folder) => folder,
            Err(error) => {
                jiffshot_workflow::log(&format!("Portable updates are unavailable: {error}"));
                None
            }
        })
        .as_deref()
}

/// Whether this copy is the portable build, which updates itself.
pub(crate) fn is_portable() -> bool {
    folder().is_some()
}

fn portable_folder() -> Result<Option<PathBuf>, String> {
    if has_package_identity()? {
        return Ok(None);
    }
    let exe = std::env::current_exe().map_err(|error| format!("could not locate jiffshot.exe: {error}"))?;
    let dir = exe.parent().ok_or("jiffshot.exe has no folder")?.to_path_buf();
    if let Some(installed) = msi_install_dir() {
        if same_folder(&installed, &dir) {
            return Ok(None);
        }
    }
    Ok(Some(dir))
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let normalize = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    normalize(a) == normalize(b)
}

fn has_package_identity() -> Result<bool, String> {
    use windows_sys::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER};
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

    let mut length = 0;
    // SAFETY: the documented size query; the output buffer is null.
    match unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(false),
        ERROR_INSUFFICIENT_BUFFER => Ok(true),
        error => Err(format!("could not read the package identity: {error}")),
    }
}

/// Where the MSI installed Jiffshot, from the value its installer writes.
fn msi_install_dir() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY};

    let key: Vec<u16> = "Software\\Devolutions\\Jiffshot\0".encode_utf16().collect();
    let value: Vec<u16> = "InstallDir\0".encode_utf16().collect();
    let mut buffer = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: NUL-terminated names; the buffer and its byte size are valid.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let chars = (size as usize / 2).saturating_sub(1).min(buffer.len());
    let text = std::ffi::OsString::from_wide(&buffer[..chars]);
    (!text.is_empty()).then(|| PathBuf::from(text))
}

fn architecture() -> Result<&'static str, String> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("x64"),
        "aarch64" => Ok("arm64"),
        other => Err(format!("there is no portable build for {other}")),
    }
}

/// The latest release when it is newer than this build.
fn newer_release() -> Result<Option<Release>, String> {
    let mut json = Vec::new();
    http::get(LATEST_RELEASE, "application/vnd.github+json", MAX_JSON, |chunk| {
        json.extend_from_slice(chunk);
        Ok(())
    })
    .map_err(|error| format!("Could not reach GitHub: {error}"))?;
    let json = String::from_utf8(json).map_err(|_| "GitHub returned an unreadable release description".to_owned())?;
    let release = release::parse(&json, architecture()?)?;
    Ok((release.version > Version::current()).then_some(release))
}

/// A downloaded, verified update waiting to be swapped in.
struct Staged {
    version: Version,
    /// This update's folder inside [`STAGING`].
    work: PathBuf,
    /// The new files.
    new: PathBuf,
    /// Where the replaced files go.
    old: PathBuf,
    names: Vec<String>,
}

/// Downloads and verifies `release` into the staging folder. Blocking.
fn stage(release: &Release) -> Result<Staged, String> {
    let dir = folder().ok_or("this copy of Jiffshot is not the portable build")?;
    let root = dir.join(STAGING);
    std::fs::create_dir_all(&root)
        .map_err(|error| format!("Jiffshot cannot write to its folder {}: {error}", dir.display()))?;
    remove_old_updates(&root);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let work = root.join(format!("{}-{stamp}", release.version));
    let result = stage_into(release, &work);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

fn stage_into(release: &Release, work: &Path) -> Result<Staged, String> {
    let new = work.join("new");
    std::fs::create_dir_all(&new).map_err(|error| format!("Could not prepare {}: {error}", new.display()))?;

    let mut sums = Vec::new();
    http::get(&release.checksums.url, "application/octet-stream", MAX_JSON, |chunk| {
        sums.extend_from_slice(chunk);
        Ok(())
    })
    .map_err(|error| format!("Could not download {}: {error}", release.checksums.name))?;
    let expected = release::expected_sha256(&String::from_utf8_lossy(&sums), &release.archive.name)?;

    let archive = work.join(&release.archive.name);
    let mut file = std::fs::File::create(&archive).map_err(|error| format!("Could not save the update: {error}"))?;
    let mut hasher = Sha256::new();
    let size = http::get(&release.archive.url, "application/octet-stream", MAX_ARCHIVE, |chunk| {
        hasher.update(chunk);
        file.write_all(chunk).map_err(|error| format!("Could not save the update: {error}"))
    })
    .map_err(|error| format!("Could not download {}: {error}", release.archive.name))?;
    file.sync_all().map_err(|error| format!("Could not save the update: {error}"))?;
    drop(file);
    if size != release.archive.size {
        return Err(format!("The download of {} is incomplete.", release.archive.name));
    }
    if hasher.finalize().as_slice() != expected {
        return Err(format!("{} does not match its published SHA-256 hash.", release.archive.name));
    }

    let names = install::extract(&archive, &new)?;
    let _ = std::fs::remove_file(&archive);
    for name in &names {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".dll") {
            trust::verify_publisher(&new.join(name)).map_err(|error| format!("The update was rejected: {error}."))?;
        }
    }
    Ok(Staged { version: release.version, work: work.to_path_buf(), new, old: work.join("old"), names })
}

/// Removes earlier updates' files; ones still in use stay until next time.
fn remove_old_updates(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

/// Handles the old executable's restart command (`FINISH_FLAG <pid> <exe>
/// <background|open>`): waits for the updated process to exit, then starts
/// the new executable. `None` for any other command line.
pub(crate) fn finish_update_command(args: &[String]) -> Option<i32> {
    if args.first().map(String::as_str) != Some(FINISH_FLAG) {
        return None;
    }
    let [_, pid, exe, mode] = args else { return Some(2) };
    let Ok(pid) = pid.parse::<u32>() else { return Some(2) };
    wait_for_exit(pid, Duration::from_secs(60));
    let exe = PathBuf::from(exe);
    let mut command = std::process::Command::new(&exe);
    if mode == "background" {
        command.arg("--background");
    }
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    match command.spawn() {
        Ok(_) => Some(0),
        Err(error) => {
            jiffshot_workflow::log(&format!("Could not start the updated Jiffshot: {error}"));
            Some(1)
        }
    }
}

fn wait_for_exit(pid: u32, timeout: Duration) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    // SAFETY: the handle is checked and closed; waiting has no other effect.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return;
        }
        WaitForSingleObject(process, timeout.as_millis() as u32);
        CloseHandle(process);
    }
}

fn toast(title: &str, text: &str, problem: bool) {
    let (title, text) = (title.to_owned(), text.to_owned());
    crate::app::post(move |app| app.toast(&title, &text, problem));
}

fn post(scope: &AppScope, f: impl FnOnce() + Send + 'static) {
    if let Err(error) = scope.post(f) {
        BUSY.store(false, Ordering::Release);
        jiffshot_workflow::log(&format!("Portable update: could not return to the UI thread: {error}"));
    }
}

/// Starts the daily automatic check and announces a just-finished update.
/// On the UI thread, once the tray is up.
pub(crate) fn start(scope: AppScope) {
    let Some(dir) = folder() else { return };
    announce_finished_update(&dir.join(STAGING));
    let waiter = scope.clone();
    let spawned = scope.spawn(async move {
        let mut delay = FIRST_CHECK;
        let mut last_check: Option<Instant> = None;
        loop {
            match waiter.delay(delay) {
                Ok(wait) => {
                    if wait.await.is_err() {
                        return;
                    }
                }
                Err(error) => {
                    jiffshot_workflow::log(&format!("Could not schedule an update check: {error}"));
                    return;
                }
            }
            delay = TICK;
            if last_check.is_none() {
                if let Some(dir) = folder() {
                    let root = dir.join(STAGING);
                    std::thread::spawn(move || remove_old_updates(&root));
                }
            }
            let automatic = crate::app::with(|app| app.settings.updates.automatic).unwrap_or(false);
            if !automatic || last_check.is_some_and(|at| at.elapsed() < CHECK_EVERY) {
                continue;
            }
            if BUSY.swap(true, Ordering::AcqRel) {
                continue;
            }
            last_check = Some(Instant::now());
            let poster = waiter.clone();
            let thread = std::thread::Builder::new().name("jiffshot-update-check".into()).spawn(move || {
                let result = newer_release();
                post(&poster, move || {
                    BUSY.store(false, Ordering::Release);
                    match result {
                        Ok(Some(release)) => announce(release.version),
                        Ok(None) => {}
                        Err(error) => jiffshot_workflow::log(&format!("Automatic update check: {error}")),
                    }
                });
            });
            if let Err(error) = thread {
                BUSY.store(false, Ordering::Release);
                jiffshot_workflow::log(&format!("Could not start an update check: {error}"));
            }
        }
    });
    if let Err(error) = spawned {
        jiffshot_workflow::log(&format!("Could not start automatic update checks: {error}"));
    }
}

fn announce(version: Version) {
    let mut announced = ANNOUNCED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if announced.is_some_and(|seen| seen >= version) {
        return;
    }
    *announced = Some(version);
    let version = version.to_string();
    toast(
        &jiffshot_i18n::tf("update.available", &[("version", &version)]),
        jiffshot_i18n::t("update.available_toast"),
        false,
    );
}

fn announce_finished_update(root: &Path) {
    let marker = root.join(UPDATED_MARKER);
    let Ok(text) = std::fs::read_to_string(&marker) else { return };
    let _ = std::fs::remove_file(&marker);
    if Version::parse(text.trim()) == Some(Version::current()) {
        let version = Version::current().to_string();
        jiffshot_workflow::log(&format!("Jiffshot was updated to {version}."));
        toast(
            jiffshot_i18n::t("update.done_title"),
            &jiffshot_i18n::tf("update.done", &[("version", &version)]),
            false,
        );
    }
}

/// "Check for updates…": checks now and offers a newer release. On the UI
/// thread.
pub(crate) fn check_now(scope: &AppScope) {
    if !is_portable() {
        return;
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        toast(jiffshot_i18n::t("update.title"), jiffshot_i18n::t("update.busy"), false);
        return;
    }
    let poster = scope.clone();
    let offer_scope = scope.clone();
    let thread = std::thread::Builder::new().name("jiffshot-update-check".into()).spawn(move || {
        let result = newer_release();
        post(&poster, move || {
            BUSY.store(false, Ordering::Release);
            match result {
                Ok(Some(release)) => offer(&offer_scope, release),
                Ok(None) => toast(
                    jiffshot_i18n::t("update.up_to_date"),
                    &jiffshot_i18n::tf("update.up_to_date_detail", &[("version", &Version::current().to_string())]),
                    false,
                ),
                Err(error) => {
                    jiffshot_workflow::log(&format!("Update check: {error}"));
                    toast(jiffshot_i18n::t("update.check_failed"), &error, true);
                }
            }
        });
    });
    if let Err(error) = thread {
        BUSY.store(false, Ordering::Release);
        toast(jiffshot_i18n::t("update.check_failed"), &error.to_string(), true);
    }
}

/// Asks, over the editor, whether to install `release`.
fn offer(scope: &AppScope, release: Release) {
    crate::app::with(|app| app.show_editor());
    let Some(owner) = scope.main_window() else {
        toast(&jiffshot_i18n::tf("update.available", &[("version", &release.version.to_string())]), jiffshot_i18n::t("update.available_toast"), false);
        return;
    };
    let installer = scope.clone();
    let notes = release.notes_url();
    let shown = crate::ui::dialogs::update_available(
        scope,
        &owner,
        &Version::current().to_string(),
        &release.version.to_string(),
        &notes,
        move |accepted| {
            if accepted {
                install(&installer, release);
            }
        },
    );
    if let Err(error) = shown {
        toast(jiffshot_i18n::t("update.install_failed"), &error.to_string(), true);
    }
}

/// Downloads and verifies `release`, then swaps it in and restarts.
fn install(scope: &AppScope, release: Release) {
    if BUSY.swap(true, Ordering::AcqRel) {
        toast(jiffshot_i18n::t("update.title"), jiffshot_i18n::t("update.busy"), false);
        return;
    }
    let version = release.version.to_string();
    toast(jiffshot_i18n::t("update.title"), &jiffshot_i18n::tf("update.downloading", &[("version", &version)]), false);
    let poster = scope.clone();
    let thread = std::thread::Builder::new().name("jiffshot-update-download".into()).spawn(move || {
        let staged = stage(&release);
        let ui = poster.clone();
        post(&poster, move || match staged {
            Ok(staged) => hand_off(&ui, staged),
            Err(error) => fail(error, false),
        });
    });
    if let Err(error) = thread {
        fail(error.to_string(), false);
    }
}

fn fail(error: String, handed_off: bool) {
    if handed_off {
        jiffshot_workflow::cancel_update_handoff();
    }
    BUSY.store(false, Ordering::Release);
    jiffshot_workflow::log(&format!("Portable update failed: {error}"));
    toast(jiffshot_i18n::t("update.install_failed"), &error, true);
}

/// Waits for the capture side to be idle (and holds new captures off), then
/// applies `staged` on the UI thread.
fn hand_off(scope: &AppScope, staged: Staged) {
    let staged = std::sync::Arc::new(Mutex::new(Some(staged)));
    let take = |slot: &Mutex<Option<Staged>>| slot.lock().ok().and_then(|mut s| s.take());
    let (ready, busy) = (staged.clone(), staged.clone());
    let (ready_scope, busy_scope) = (scope.clone(), scope.clone());
    let requested = jiffshot_workflow::request_update_handoff_or(
        move || {
            let returned = ready_scope.post(move || {
                if let Some(staged) = take(&ready) {
                    apply(staged);
                }
            });
            if let Err(error) = returned {
                jiffshot_workflow::cancel_update_handoff();
                BUSY.store(false, Ordering::Release);
                jiffshot_workflow::log(&format!("Portable update: could not return to the UI thread: {error}"));
            }
        },
        move || {
            post(&busy_scope, move || {
                if let Some(staged) = take(&busy) {
                    let _ = std::fs::remove_dir_all(&staged.work);
                }
                fail(jiffshot_i18n::t("update.not_idle").to_owned(), false);
            })
        },
    );
    if !requested {
        // No capture engine to hold off: apply right away.
        if let Some(staged) = take(&staged) {
            apply_now(staged, false);
        }
    }
}

fn apply(staged: Staged) {
    apply_now(staged, true);
}

/// Saves the editor's work, swaps the files and exits into the new version.
fn apply_now(staged: Staged, handed_off: bool) {
    let Some(dir) = folder() else {
        return fail("this copy of Jiffshot is not the portable build".into(), handed_off);
    };
    match crate::app::with(|app| app.prepare_for_portable_update()) {
        Some(Ok(())) => {}
        Some(Err(error)) => {
            let _ = std::fs::remove_dir_all(&staged.work);
            return fail(error, handed_off);
        }
        None => return fail("the app is not available".into(), handed_off),
    }
    let background = crate::app::with(|app| app.is_editor_hidden()).unwrap_or(true);
    if let Err(error) = install::replace(dir, &staged.new, &staged.old, &staged.names) {
        let _ = std::fs::remove_dir_all(&staged.work);
        return fail(error, handed_off);
    }
    let version = staged.version.to_string();
    let _ = std::fs::write(dir.join(STAGING).join(UPDATED_MARKER), &version);
    jiffshot_workflow::log(&format!("Installed portable update {version}; restarting."));

    // The replaced executable (still this version) restarts into the new
    // one once this process has exited.
    let restart = std::process::Command::new(staged.old.join(install::MAIN_EXE))
        .arg(FINISH_FLAG)
        .arg(std::process::id().to_string())
        .arg(dir.join(install::MAIN_EXE))
        .arg(if background { "background" } else { "open" })
        .current_dir(dir)
        .spawn();
    if let Err(error) = restart {
        jiffshot_workflow::cancel_update_handoff();
        BUSY.store(false, Ordering::Release);
        jiffshot_workflow::log(&format!("Could not schedule the restart after updating: {error}"));
        toast(
            jiffshot_i18n::t("update.done_title"),
            &jiffshot_i18n::tf("update.restart_manually", &[("version", &version)]),
            false,
        );
        return;
    }
    crate::app::with(|app| app.exit());
}
