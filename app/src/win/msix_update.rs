use rustolonia::AppScope;
use std::time::Duration;
use windows::core::HSTRING;
use windows::ApplicationModel::{Package, PackageUpdateAvailability};
use windows::Foundation::Uri;
use windows::Management::Deployment::{AddPackageByAppInstallerOptions, PackageManager};

const INITIAL_CHECK: Duration = Duration::from_secs(120);
const CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);

pub(crate) fn start(scope: AppScope) {
    let waiter = scope.clone();
    if let Err(error) = scope.spawn(async move {
        let mut delay = INITIAL_CHECK;
        loop {
            match waiter.delay(delay) {
                Ok(wait) => {
                    if let Err(error) = wait.await {
                        jiffshot_workflow::log(&format!(
                            "Could not wait for an MSIX update check: {error:?}"
                        ));
                        return;
                    }
                }
                Err(error) => {
                    jiffshot_workflow::log(&format!(
                        "Could not schedule an MSIX update check: {error}"
                    ));
                    return;
                }
            }
            delay = CHECK_INTERVAL;
            if let Err(error) = check_for_update(&waiter).await {
                jiffshot_workflow::log(&format!("Could not check for an MSIX update: {error}"));
            }
        }
    }) {
        jiffshot_workflow::log(&format!("Could not start MSIX update checks: {error}"));
    }
}

async fn check_for_update(scope: &AppScope) -> Result<(), String> {
    match crate::app::with(|app| app.is_idle_for_auto_update()) {
        Some(Ok(true)) => {}
        Some(Ok(false)) => return Ok(()),
        Some(Err(error)) => return Err(error),
        None => return Ok(()),
    }

    let manager = PackageManager::new().map_err(|error| error.to_string())?;
    let current = Package::Current().map_err(|error| error.to_string())?;
    let package_name = current
        .Id()
        .and_then(|id| id.FullName())
        .map_err(|error| error.to_string())?;
    let package = manager
        .FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &package_name)
        .map_err(|error| error.to_string())?;
    let availability = package
        .CheckUpdateAvailabilityAsync()
        .map_err(|error| error.to_string())?
        .await
        .map_err(|error| error.to_string())?
        .Availability()
        .map_err(|error| error.to_string())?;

    if availability != PackageUpdateAvailability::Available
        && availability != PackageUpdateAvailability::Required
    {
        return if availability == PackageUpdateAvailability::NoUpdates {
            Ok(())
        } else {
            Err("App Installer did not provide an update status".into())
        };
    }

    let feed = appinstaller_feed()?;
    let dispatch_scope = scope.clone();
    let worker_scope = scope.clone();
    if !jiffshot_workflow::request_update_handoff(move || {
        let worker_feed = feed.clone();
        let spawned = worker_scope.clone();
        let post = dispatch_scope.post(move || {
            match crate::app::with(|app| app.prepare_for_auto_update()) {
                Some(Ok(())) => {}
                Some(Err(error)) => {
                    jiffshot_workflow::log(&format!("Skipping an MSIX update: {error}"));
                    jiffshot_workflow::cancel_update_handoff();
                    return;
                }
                None => {
                    jiffshot_workflow::log(
                        "Skipping an MSIX update because the app state is unavailable.",
                    );
                    jiffshot_workflow::cancel_update_handoff();
                    return;
                }
            }

            if let Err(error) = spawned.clone().spawn(async move {
                if let Err(error) = apply_update(&worker_feed).await {
                    jiffshot_workflow::log(&format!("MSIX update failed: {error}"));
                    unregister_application_restart();
                    jiffshot_workflow::cancel_update_handoff();
                } else {
                    jiffshot_workflow::log(
                        "MSIX update was applied; Windows will restart Jiffshot.",
                    );
                }
            }) {
                jiffshot_workflow::log(&format!("Could not start the MSIX update: {error}"));
                unregister_application_restart();
                jiffshot_workflow::cancel_update_handoff();
            }
        });
        if let Err(error) = post {
            jiffshot_workflow::log(&format!(
                "Could not prepare Jiffshot for its MSIX update: {error}"
            ));
            jiffshot_workflow::cancel_update_handoff();
        }
    }) {
        return Err("the capture engine is not available for an update handoff".into());
    }
    Ok(())
}

async fn apply_update(feed: &str) -> Result<(), String> {
    let manager = PackageManager::new().map_err(|error| error.to_string())?;
    let volume = manager
        .GetDefaultPackageVolume()
        .map_err(|error| error.to_string())?;
    let feed_uri = Uri::CreateUri(&HSTRING::from(feed)).map_err(|error| error.to_string())?;

    register_application_restart()?;
    let deployment = manager
        .AddPackageByAppInstallerFileAsync(
            &feed_uri,
            AddPackageByAppInstallerOptions::ForceTargetAppShutdown,
            &volume,
        )
        .map_err(|error| error.to_string())?
        .await
        .map_err(|error| error.to_string())?;
    let error_code = deployment
        .ExtendedErrorCode()
        .map_err(|error| error.to_string())?;
    if error_code.0 != 0 {
        let error_text = deployment
            .ErrorText()
            .map(|text| text.to_string())
            .unwrap_or_else(|error| error.to_string());
        return Err(format!(
            "deployment returned 0x{:08X}: {error_text}",
            error_code.0 as u32
        ));
    }
    Ok(())
}

fn appinstaller_feed() -> Result<String, String> {
    let architecture = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => return Err(format!("unsupported Windows architecture: {other}")),
    };
    Ok(format!(
        "https://github.com/Devolutions/jiffshot/releases/latest/download/Devolutions.Jiffshot-windows-{architecture}.appinstaller"
    ))
}

fn register_application_restart() -> Result<(), String> {
    use windows_sys::Win32::System::Recovery::{
        RegisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG,
    };

    let command_line: Vec<u16> = "--background\0".encode_utf16().collect();
    // SAFETY: the command line is UTF-16 and NUL-terminated for the duration of the call.
    let result = unsafe {
        RegisterApplicationRestart(command_line.as_ptr(), RESTART_NO_CRASH | RESTART_NO_HANG)
    };
    if result == 0 {
        Ok(())
    } else {
        Err(format!(
            "RegisterApplicationRestart failed with 0x{:08X}",
            result as u32
        ))
    }
}

fn unregister_application_restart() {
    use windows_sys::Win32::System::Recovery::UnregisterApplicationRestart;

    if let Err(error) = unregister_application_restart_with(|| {
        // SAFETY: this API takes no arguments and unregisters the current process.
        unsafe { UnregisterApplicationRestart() }
    }) {
        jiffshot_workflow::log(&format!("Could not unregister the MSIX restart: {error}"));
    }
}

fn unregister_application_restart_with(unregister: impl FnOnce() -> i32) -> Result<(), String> {
    let result = unregister();
    if result == 0 {
        Ok(())
    } else {
        Err(format!("0x{:08X}", result as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_cleanup_calls_the_unregister_api() {
        let mut called = false;
        assert_eq!(
            unregister_application_restart_with(|| {
                called = true;
                0
            }),
            Ok(())
        );
        assert!(called);
    }

    #[test]
    fn restart_cleanup_reports_unregister_failures() {
        assert_eq!(
            unregister_application_restart_with(|| 0x8000_4005u32 as i32),
            Err("0x80004005".to_owned())
        );
    }
}
