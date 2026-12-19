//! Checks release metadata and links to GitHub without installing an update.

use rustolonia::AppScope;
use serde::Deserialize;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LATEST_RELEASE: &str = "https://api.github.com/repos/Devolutions/jiffshot/releases/latest";
const RELEASES: &str = "https://github.com/Devolutions/jiffshot/releases";
const FIRST_CHECK: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(60 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_JSON: u64 = 1024 * 1024;
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut next = || {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    let parsed = [next()?, next()?, next()?];
    parts.next().is_none().then_some(parsed)
}

fn newer_release(json: &[u8], current: [u32; 3]) -> Result<Option<String>, String> {
    let release: Release = serde_json::from_slice(json)
        .map_err(|error| format!("GitHub returned an unexpected release description: {error}"))?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let number = release
        .tag_name
        .strip_prefix('v')
        .and_then(version)
        .ok_or_else(|| {
            format!(
                "GitHub returned an invalid release tag: {:?}",
                release.tag_name
            )
        })?;
    Ok((number > current).then_some(release.tag_name))
}

fn fetch() -> Result<Option<String>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .user_agent(concat!("Jiffshot/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let response = agent
        .get(LATEST_RELEASE)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| error.to_string())?;
    if response.status() != 200 {
        return Err(format!(
            "GitHub returned HTTP {}",
            response.status().as_u16()
        ));
    }
    let mut json = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_JSON + 1)
        .read_to_end(&mut json)
        .map_err(|error| error.to_string())?;
    if json.len() as u64 > MAX_JSON {
        return Err("GitHub's release response exceeded the size limit".into());
    }
    newer_release(
        &json,
        version(env!("CARGO_PKG_VERSION")).expect("the package version is X.Y.Z"),
    )
}

/// Packaged Windows copies receive updates from App Installer instead.
#[cfg(windows)]
pub(crate) fn enabled() -> bool {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER};
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        let mut length = 0;
        // SAFETY: size query with a valid length pointer and null buffer.
        match unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) } {
            APPMODEL_ERROR_NO_PACKAGE => true,
            ERROR_INSUFFICIENT_BUFFER => false,
            error => {
                eprintln!("Could not determine whether App Installer handles updates: {error}");
                false
            }
        }
    })
}

#[cfg(not(windows))]
pub(crate) fn enabled() -> bool {
    true
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn check_due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now < last || now - last >= CHECK_EVERY.as_secs())
}

pub(crate) fn start(scope: &AppScope) {
    if !enabled() || std::env::var_os("JIFFSHOT_UITEST").is_some() {
        return;
    }
    let timer = scope.clone();
    if let Err(error) = scope.spawn(async move {
        let mut interval = FIRST_CHECK;
        loop {
            match timer.delay(interval) {
                Ok(wait) => {
                    if wait.await.is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("Could not schedule an update check: {error}");
                    break;
                }
            }
            interval = TICK;
            if crate::app::with(|app| {
                app.settings.updates.automatic && check_due(app.settings.updates.last_check, now())
            }) == Some(true)
            {
                check(&timer, false);
            }
        }
    }) {
        eprintln!("Could not start automatic update checks: {error}");
    }
}

pub(crate) fn check_now(scope: &AppScope) {
    if enabled() {
        check(scope, true);
    }
}

fn check(scope: &AppScope, manual: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        if manual {
            toast(
                jiffshot_i18n::t("update.title"),
                jiffshot_i18n::t("update.busy"),
                false,
            );
        }
        return;
    }
    crate::app::with(|app| {
        app.settings.updates.last_check = Some(now());
        if let Err(error) = app.settings.try_save() {
            eprintln!("Could not save the update check time: {error}");
        }
    });
    let ui = scope.clone();
    let thread = std::thread::Builder::new()
        .name("jiffshot-update-check".into())
        .spawn(move || {
            let result = fetch();
            let dialog = ui.clone();
            if let Err(error) = ui.post(move || {
                BUSY.store(false, Ordering::Release);
                match result {
                    Ok(Some(tag)) if manual => offer(&dialog, &tag),
                    Ok(Some(tag)) => {
                        if crate::app::with(|app| app.settings.updates.automatic) == Some(true) {
                            announce(&tag);
                        }
                    }
                    Ok(None) if manual => toast(
                        jiffshot_i18n::t("update.up_to_date"),
                        &jiffshot_i18n::tf(
                            "update.up_to_date_detail",
                            &[("version", env!("CARGO_PKG_VERSION"))],
                        ),
                        false,
                    ),
                    Ok(None) => {}
                    Err(error) => check_failed(&error, manual),
                }
            }) {
                BUSY.store(false, Ordering::Release);
                eprintln!("Could not return the update check result to the UI: {error}");
            }
        });
    if let Err(error) = thread {
        BUSY.store(false, Ordering::Release);
        check_failed(&error.to_string(), manual);
    }
}

fn toast(title: &str, detail: &str, problem: bool) {
    crate::app::with(|app| app.toast(title, detail, problem));
}

fn announce(tag: &str) {
    let path = format!(
        "{} > {}",
        jiffshot_i18n::t("menu.help").replace('_', ""),
        jiffshot_i18n::t("menu.help.check_updates").replace('_', ""),
    );
    toast(&available_title(tag), &path, false);
}

fn available_title(tag: &str) -> String {
    jiffshot_i18n::tf("update.available", &[("version", &tag[1..])])
}

fn offer(scope: &AppScope, tag: &str) {
    crate::app::with(|app| app.show_editor());
    let Some(owner) = scope.main_window() else {
        announce(tag);
        return;
    };
    let url = format!("{RELEASES}/tag/{tag}");
    if let Err(error) = crate::ui::dialogs::update_available(
        scope,
        &owner,
        env!("CARGO_PKG_VERSION"),
        &tag[1..],
        &url,
    ) {
        eprintln!("Could not display the update dialog: {error}");
        announce(tag);
    }
}

fn check_failed(error: &str, manual: bool) {
    eprintln!("Update check failed: {error}");
    if manual {
        toast(jiffshot_i18n::t("update.check_failed"), error, true);
    }
}

pub(crate) fn apply_preference(app: &mut crate::app::App, automatic: Option<bool>) {
    let Some(automatic) = automatic else { return };
    if automatic != app.settings.updates.automatic {
        app.settings.updates.automatic = automatic;
        if let Err(error) = app.settings.try_save() {
            let message = format!("Could not save the update preference: {error}");
            eprintln!("{message}");
            app.set_status(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool, prerelease: bool) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag, "draft": draft, "prerelease": prerelease,
        }))
        .expect("serialize release fixture")
    }

    #[test]
    fn newer_stable_release_needs_no_install_assets() {
        assert_eq!(
            newer_release(&release("v1.10.0", false, false), [1, 9, 0]),
            Ok(Some("v1.10.0".to_owned())),
        );
        for tag in ["v1.8.9", "v1.9.0"] {
            assert_eq!(
                newer_release(&release(tag, false, false), [1, 9, 0]),
                Ok(None)
            );
        }
    }

    #[test]
    fn draft_prerelease_and_invalid_tags_cannot_produce_a_release_link() {
        for (draft, prerelease) in [(true, false), (false, true)] {
            assert_eq!(
                newer_release(&release("v2.0.0", draft, prerelease), [1, 9, 0]),
                Ok(None)
            );
        }
        for tag in ["v2.0", "v2.0.0/elsewhere", "v2.0.0-beta", "v2.0.0.1"] {
            assert!(
                newer_release(&release(tag, false, false), [1, 9, 0]).is_err(),
                "{tag}"
            );
        }
    }
}
