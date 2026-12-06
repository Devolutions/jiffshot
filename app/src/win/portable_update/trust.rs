//! Authenticode checks for downloaded binaries: the file must carry a valid,
//! trusted signature whose signing certificate names the expected publisher.

use std::ffi::c_void;
use std::path::Path;
use windows_sys::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows_sys::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

/// The signer's name in Jiffshot's release signatures.
pub(crate) const PUBLISHER: &str = "Devolutions Inc";

/// The simple display name of the certificate that signed `path`, once
/// Windows has verified the signature and its chain.
pub(crate) fn signer(path: &Path) -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    // SAFETY: WINTRUST_DATA is a plain C struct; zero is valid for every
    // field not set below.
    let mut data: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous = WINTRUST_DATA_0 { pFile: &mut file };
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let window = INVALID_HANDLE_VALUE as HWND;
    // SAFETY: `data` and `file` (and the path they point to) outlive both
    // calls; the second call releases the state the first one allocated.
    let status = unsafe { WinVerifyTrust(window, &mut action, (&mut data as *mut WINTRUST_DATA).cast::<c_void>()) };
    let name = if status == 0 {
        // SAFETY: the verification succeeded, so the state data holds the
        // provider data with at least one signer and its chain.
        unsafe { signer_name(data.hWVTStateData) }
    } else {
        Err(format!(
            "{} is not validly signed (0x{:08X})",
            path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
            status as u32
        ))
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above; closes the verification state.
    unsafe { WinVerifyTrust(window, &mut action, (&mut data as *mut WINTRUST_DATA).cast::<c_void>()) };
    name
}

/// # Safety
/// `state` must be the state data of a successful WinVerifyTrust call that
/// has not been closed yet.
unsafe fn signer_name(state: windows_sys::Win32::Foundation::HANDLE) -> Result<String, String> {
    let missing = || "the signature has no signing certificate".to_owned();
    let provider = unsafe { WTHelperProvDataFromStateData(state) };
    if provider.is_null() {
        return Err(missing());
    }
    let signer = unsafe { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
    if signer.is_null() || unsafe { (*signer).csCertChain } == 0 || unsafe { (*signer).pasCertChain }.is_null() {
        return Err(missing());
    }
    let cert = unsafe { (*(*signer).pasCertChain).pCert };
    if cert.is_null() {
        return Err(missing());
    }
    let mut buffer = [0u16; 256];
    let length = unsafe {
        CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, std::ptr::null(), buffer.as_mut_ptr(), buffer.len() as u32)
    };
    if length <= 1 {
        return Err(missing());
    }
    Ok(String::from_utf16_lossy(&buffer[..length as usize - 1]))
}

/// Fails unless `path` is validly signed by [`PUBLISHER`].
pub(crate) fn verify_publisher(path: &Path) -> Result<(), String> {
    let name = signer(path)?;
    if name == PUBLISHER {
        Ok(())
    } else {
        Err(format!(
            "{} is signed by {name:?}, not {PUBLISHER:?}",
            path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_files_are_rejected() {
        let path = std::env::temp_dir().join(format!("jiffshot-unsigned-{}.exe", std::process::id()));
        std::fs::write(&path, b"MZ not really a program").unwrap();
        let result = verify_publisher(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.unwrap_err().contains("not validly signed"));
    }

    #[test]
    fn system_binaries_are_signed_by_someone_else() {
        let notepad = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32").join("kernel32.dll");
        // Catalog-signed system files carry no embedded signature; either
        // way they must not pass as Devolutions'.
        assert!(verify_publisher(&notepad).is_err());
    }
}
