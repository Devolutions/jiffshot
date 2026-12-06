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
/// Left in [`STAGING`] for the next start to announce the update: the
/// version, or [`ROLLED_BACK`] and the version when it failed to start.
const UPDATED_MARKER: &str = "updated.txt";
const ROLLED_BACK: &str = "rolled-back";
/// In an update's folder: the names it installed, for undoing it.
const INSTALLED_LIST: &str = "installed.txt";
/// The old executable's hidden command that restarts into the new one.
const FINISH_FLAG: &str = "--finish-portable-update";

const FIRST_CHECK: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(60 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_JSON: u64 = 1024 * 1024;
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;
/// How long the restart helper waits for the updated process to exit.
const WAIT_FOR_EXIT: Duration = Duration::from_secs(5 * 60);
/// A new version that fails within this long of starting is rolled back.
const STARTUP_GRACE: Duration = Duration::from_secs(20);
/// While a capture or recording is under way, installing waits and retries.
const BUSY_RETRY: Duration = Duration::from_secs(30);
const BUSY_ATTEMPTS: u32 = 20;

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
    let rejected = |error: String| format!("The update was rejected: {error}.");
    for name in &names {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".dll") {
            trust::verify_publisher(&new.join(name)).map_err(rejected)?;
        }
    }
    // A signed older build relabelled as a newer release must not pass.
    let file = trust::file_version(&new.join(install::MAIN_EXE)).map_err(rejected)?;
    if !release.version.matches(file) {
        let [major, minor, build] = file;
        return Err(rejected(format!(
            "its {} is version {major}.{minor}.{build}, not {}",
            install::MAIN_EXE,
            release.version
        )));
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

/// Where the restart helper runs from: `<dir>\.jiffshot-update\<update>\old\
/// jiffshot.exe`, the executable an update replaced.
#[derive(Debug, PartialEq, Eq)]
struct Backup {
    /// The portable folder.
    dir: PathBuf,
    /// The update's folder.
    work: PathBuf,
    /// The replaced files.
    old: PathBuf,
}

impl Backup {
    /// The backup `exe` sits in, or `None` when it is anywhere else.
    fn of(exe: &Path) -> Option<Backup> {
        let old = exe.parent()?;
        let work = old.parent()?;
        let staging = work.parent()?;
        let dir = staging.parent()?;
        let named = |path: &Path, name: &str| path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
        (named(exe, install::MAIN_EXE) && named(old, "old") && named(staging, STAGING)).then(|| Backup {
            dir: dir.to_path_buf(),
            work: work.to_path_buf(),
            old: old.to_path_buf(),
        })
    }
}

/// Handles the old executable's restart command (`FINISH_FLAG <pid>
/// <background|open>`): waits for the updated process to exit, then starts
/// the portable folder's jiffshot.exe, and puts the old files back if it
/// fails right away. Only runs from an update's backup folder, and starts
/// nothing but that folder's own executable. `None` for any other command
/// line.
pub(crate) fn finish_update_command(args: &[String]) -> Option<i32> {
    if args.first().map(String::as_str) != Some(FINISH_FLAG) {
        return None;
    }
    let [_, pid, mode] = args else { return Some(2) };
    let Ok(pid) = pid.parse::<u32>() else { return Some(2) };
    let Some(backup) = std::env::current_exe().ok().as_deref().and_then(Backup::of) else {
        jiffshot_workflow::log("Ignored a restart request from outside an update's backup folder.");
        return Some(2);
    };
    if !wait_for_exit(pid, WAIT_FOR_EXIT) {
        // Starting now would race the old process; the next start runs the
        // new version anyway.
        jiffshot_workflow::log("Jiffshot did not exit after updating; start it again to finish.");
        return Some(1);
    }
    let background = mode == "background";
    let exe = backup.dir.join(install::MAIN_EXE);
    let child = match start_jiffshot(&exe, background) {
        Ok(child) => child,
        Err(error) => {
            jiffshot_workflow::log(&format!("Could not start the updated Jiffshot: {error}"));
            return roll_back(&backup, background, &error.to_string());
        }
    };
    match early_exit(child, STARTUP_GRACE) {
        Some(code) if code != 0 => roll_back(&backup, background, &format!("it exited with code 0x{code:08X}")),
        _ => Some(0),
    }
}

fn start_jiffshot(exe: &Path, background: bool) -> std::io::Result<std::process::Child> {
    let mut command = std::process::Command::new(exe);
    if background {
        command.arg("--background");
    }
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command.spawn()
}

/// The exit code of `child` if it exits within `grace`.
fn early_exit(mut child: std::process::Child, grace: Duration) -> Option<u32> {
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().unwrap_or(-1) as u32),
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(_) => return None,
        }
    }
    None
}

/// Puts the replaced files back after the new version failed to start, and
/// starts the restored version, which announces the rollback.
fn roll_back(backup: &Backup, background: bool, why: &str) -> Option<i32> {
    let marker = backup.dir.join(STAGING).join(UPDATED_MARKER);
    let version = std::fs::read_to_string(&marker).unwrap_or_default().trim().to_owned();
    let names: Vec<String> = std::fs::read_to_string(backup.work.join(INSTALLED_LIST))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    jiffshot_workflow::log(&format!("Jiffshot {version} failed to start ({why}); restoring the previous version."));
    if names.is_empty() {
        jiffshot_workflow::log("The update's file list is missing; the previous version stays in the backup folder.");
        return Some(1);
    }
    if let Err(error) = install::restore(&backup.dir, &backup.old, &backup.work.join("failed"), &names) {
        jiffshot_workflow::log(&format!("Could not fully restore the previous version: {error}"));
        return Some(1);
    }
    let _ = std::fs::write(&marker, format!("{ROLLED_BACK} {version}"));
    match start_jiffshot(&backup.dir.join(install::MAIN_EXE), background) {
        Ok(_) => Some(1),
        Err(error) => {
            jiffshot_workflow::log(&format!("Could not start the restored Jiffshot: {error}"));
            Some(1)
        }
    }
}

/// Waits up to `timeout` for process `pid` to exit; true once it has (or
/// when it is already gone).
fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    // SAFETY: the handle is checked and closed; waiting has no other effect.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return true;
        }
        let waited = WaitForSingleObject(process, timeout.as_millis() as u32);
        CloseHandle(process);
        waited == WAIT_OBJECT_0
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
        let mut first = true;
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
            if std::mem::take(&mut first) {
                if let Some(dir) = folder() {
                    let root = dir.join(STAGING);
                    std::thread::spawn(move || remove_old_updates(&root));
                }
            }
            let due = crate::app::with(|app| {
                let updates = &app.settings.updates;
                updates.automatic && check_due(updates.last_check, unix_now())
            });
            if due != Some(true) || BUSY.swap(true, Ordering::AcqRel) {
                continue;
            }
            record_check();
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

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Whether an automatic check is due, given when the last one started. A
/// clock set back past the last check counts as due.
fn check_due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|at| now < at || now - at >= CHECK_EVERY.as_secs())
}

/// Saves that a check starts now, so restarts wait a day before the next.
fn record_check() {
    crate::app::with(|app| {
        app.settings.updates.last_check = Some(unix_now());
        if let Err(error) = app.settings.try_save() {
            jiffshot_workflow::log(&format!("Could not save the update check time: {error}"));
        }
    });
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
    if let Some(failed) = text.trim().strip_prefix(ROLLED_BACK) {
        let failed = failed.trim();
        jiffshot_workflow::log(&format!("Jiffshot {failed} failed to start; {} was restored.", Version::current()));
        toast(
            jiffshot_i18n::t("update.install_failed"),
            &jiffshot_i18n::tf("update.rolled_back", &[("version", failed)]),
            true,
        );
    } else if Version::parse(text.trim()) == Some(Version::current()) {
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
    record_check();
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
            Ok(staged) => hand_off(&ui, staged, 0),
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
/// applies `staged` on the UI thread. `attempt` counts the earlier tries
/// that found a capture under way.
fn hand_off(scope: &AppScope, staged: Staged, attempt: u32) {
    let staged = std::sync::Arc::new(Mutex::new(Some(staged)));
    let take = |slot: &Mutex<Option<Staged>>| slot.lock().ok().and_then(|mut s| s.take());
    let (ready, busy) = (staged.clone(), staged.clone());
    let (ready_scope, busy_scope) = (scope.clone(), scope.clone());
    let retry_scope = scope.clone();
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
                    retry_hand_off(&retry_scope, staged, attempt);
                }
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

/// A capture or recording is under way: tries the hand-off again shortly,
/// and gives up after [`BUSY_ATTEMPTS`] tries.
fn retry_hand_off(scope: &AppScope, staged: Staged, attempt: u32) {
    let give_up = |staged: Staged, error: String| {
        let _ = std::fs::remove_dir_all(&staged.work);
        fail(error, false);
    };
    if attempt + 1 >= BUSY_ATTEMPTS {
        return give_up(staged, jiffshot_i18n::t("update.not_idle").to_owned());
    }
    if attempt == 0 {
        toast(jiffshot_i18n::t("update.title"), jiffshot_i18n::t("update.waiting"), false);
    }
    let wait = match scope.delay(BUSY_RETRY) {
        Ok(wait) => wait,
        Err(error) => return give_up(staged, error.to_string()),
    };
    let again = scope.clone();
    let slot = std::sync::Arc::new(Mutex::new(Some(staged)));
    let pending = slot.clone();
    let spawned = scope.spawn(async move {
        let Some(staged) = pending.lock().ok().and_then(|mut s| s.take()) else { return };
        if wait.await.is_ok() {
            hand_off(&again, staged, attempt + 1);
        } else {
            // The app is closing: drop the download quietly.
            let _ = std::fs::remove_dir_all(&staged.work);
            BUSY.store(false, Ordering::Release);
        }
    });
    if let Err(error) = spawned {
        if let Some(staged) = slot.lock().ok().and_then(|mut s| s.take()) {
            give_up(staged, error.to_string());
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
    // The restart helper undoes the update from this list if the new
    // version fails to start.
    if let Err(error) = std::fs::write(staged.work.join(INSTALLED_LIST), staged.names.join("\n")) {
        let _ = std::fs::remove_dir_all(&staged.work);
        return fail(format!("Could not save the update's file list: {error}"), handed_off);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_restart_helper_only_runs_from_an_update_backup() {
        let exe = Path::new(r"D:\Tools\Jiffshot\.jiffshot-update\0.12.0-1700000000000\old\jiffshot.exe");
        assert_eq!(
            Backup::of(exe),
            Some(Backup {
                dir: PathBuf::from(r"D:\Tools\Jiffshot"),
                work: PathBuf::from(r"D:\Tools\Jiffshot\.jiffshot-update\0.12.0-1700000000000"),
                old: PathBuf::from(r"D:\Tools\Jiffshot\.jiffshot-update\0.12.0-1700000000000\old"),
            })
        );
        assert!(Backup::of(Path::new(r"D:\Tools\Jiffshot\.JIFFSHOT-UPDATE\u\OLD\Jiffshot.exe")).is_some());
        for elsewhere in [
            r"D:\Tools\Jiffshot\jiffshot.exe",
            r"D:\Tools\Jiffshot\.jiffshot-update\u\new\jiffshot.exe",
            r"D:\Tools\Jiffshot\.jiffshot-update\u\old\other.exe",
            r"D:\Tools\Jiffshot\elsewhere\u\old\jiffshot.exe",
            r"old\jiffshot.exe",
        ] {
            assert_eq!(Backup::of(Path::new(elsewhere)), None, "{elsewhere}");
        }
    }

    #[test]
    fn automatic_checks_wait_a_day_across_restarts() {
        let day = CHECK_EVERY.as_secs();
        let now = 1_800_000_000;
        assert!(check_due(None, now));
        assert!(!check_due(Some(now - 60), now));
        assert!(!check_due(Some(now - day + 1), now));
        assert!(check_due(Some(now - day), now));
        // A clock set back past the last check does not block checks.
        assert!(check_due(Some(now + 3600), now));
    }
}
