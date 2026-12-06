//! Authenticode checks for downloaded binaries: the file must carry a valid,
//! trusted, unrevoked signature whose signing certificate names the expected
//! publisher, and the main executable must carry the release's version.

use std::ffi::c_void;
use std::path::Path;
use windows_sys::core::PCSTR;
use windows_sys::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::{
    CertGetNameStringW, CERT_CONTEXT, CERT_NAME_ATTR_TYPE, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows_sys::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

/// The subject of Jiffshot's release signing certificates. Releases are
/// signed through Microsoft's identity-verified code signing, whose short-lived
/// certificates change every few days, so the identity is checked rather than
/// a certificate thumbprint.
const PUBLISHER: Subject = Subject {
    common_name: "Devolutions Inc",
    organization: "Devolutions Inc",
    country: "CA",
};

/// The identity fields of a signing certificate's subject.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Subject<S = &'static str> {
    pub common_name: S,
    pub organization: S,
    pub country: S,
}

impl Subject<String> {
    fn is(&self, expected: &Subject) -> bool {
        self.common_name == expected.common_name
            && self.organization == expected.organization
            && self.country == expected.country
    }
}

/// The subject of the certificate that signed `path`, once Windows has
/// verified the signature, its chain, and that no certificate in the chain is
/// revoked.
pub(crate) fn signer(path: &Path) -> Result<Subject<String>, String> {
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
    // The update was just downloaded, so the revocation servers are
    // reachable too; a revoked or unverifiable certificate fails the check.
    data.fdwRevocationChecks = WTD_REVOKE_WHOLECHAIN;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous = WINTRUST_DATA_0 { pFile: &mut file };
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let window = INVALID_HANDLE_VALUE as HWND;
    // SAFETY: `data` and `file` (and the path they point to) outlive both
    // calls; the second call releases the state the first one allocated.
    let status = unsafe { WinVerifyTrust(window, &mut action, (&mut data as *mut WINTRUST_DATA).cast::<c_void>()) };
    let subject = if status == 0 {
        // SAFETY: the verification succeeded, so the state data holds the
        // provider data with at least one signer and its chain.
        unsafe { signer_subject(data.hWVTStateData) }
    } else {
        Err(format!("{} is not validly signed (0x{:08X})", file_name(path), status as u32))
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above; closes the verification state.
    unsafe { WinVerifyTrust(window, &mut action, (&mut data as *mut WINTRUST_DATA).cast::<c_void>()) };
    subject
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// # Safety
/// `state` must be the state data of a successful WinVerifyTrust call that
/// has not been closed yet.
unsafe fn signer_subject(state: windows_sys::Win32::Foundation::HANDLE) -> Result<Subject<String>, String> {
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
    // SAFETY: `cert` is the verified signer's certificate, alive until the
    // state is closed.
    unsafe {
        Ok(Subject {
            common_name: name_string(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, std::ptr::null()),
            organization: name_string(cert, CERT_NAME_ATTR_TYPE, c"2.5.4.10".as_ptr().cast()),
            country: name_string(cert, CERT_NAME_ATTR_TYPE, c"2.5.4.6".as_ptr().cast()),
        })
    }
}

/// # Safety
/// `cert` must be a valid certificate context; `oid`, when not null, a
/// NUL-terminated OID string.
unsafe fn name_string(cert: *const CERT_CONTEXT, kind: u32, oid: PCSTR) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { CertGetNameStringW(cert, kind, 0, oid.cast(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if length <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..length as usize - 1])
}

/// Fails unless `path` is validly signed by Devolutions.
pub(crate) fn verify_publisher(path: &Path) -> Result<(), String> {
    let subject = signer(path)?;
    if subject.is(&PUBLISHER) {
        Ok(())
    } else {
        Err(format!(
            "{} is signed by {:?} ({:?}, {:?}), not {:?}",
            file_name(path),
            subject.common_name,
            subject.organization,
            subject.country,
            PUBLISHER.common_name
        ))
    }
}

/// The first three fields of `path`'s file version (`major.minor.build`).
pub(crate) fn file_version(path: &Path) -> Result<[u16; 3], String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    let unreadable = || format!("{} has no readable version", file_name(path));
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the path is NUL-terminated; the size query's handle is unused.
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return Err(unreadable());
    }
    let mut block = vec![0u8; size as usize];
    // SAFETY: `block` has the size the query returned.
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return Err(unreadable());
    }
    let root = [u16::from(b'\\'), 0];
    let mut info: *mut c_void = std::ptr::null_mut();
    let mut length = 0u32;
    // SAFETY: `block` holds the version resource; the returned pointer is
    // into it and is only read while it lives.
    let found = unsafe { VerQueryValueW(block.as_ptr().cast(), root.as_ptr(), &mut info, &mut length) };
    if found == 0 || info.is_null() || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() {
        return Err(unreadable());
    }
    // SAFETY: checked above that `info` points at a whole VS_FIXEDFILEINFO.
    let fixed = unsafe { std::ptr::read_unaligned(info.cast::<VS_FIXEDFILEINFO>()) };
    if fixed.dwSignature != 0xFEEF_04BD {
        return Err(unreadable());
    }
    Ok([
        (fixed.dwFileVersionMS >> 16) as u16,
        (fixed.dwFileVersionMS & 0xFFFF) as u16,
        (fixed.dwFileVersionLS >> 16) as u16,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_files_are_rejected() {
        let path = std::env::temp_dir().join(format!("jiffshot-unsigned-{}.exe", std::process::id()));
        std::fs::write(&path, b"MZ not really a program").unwrap();
        let result = verify_publisher(&path);
        let version = file_version(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.unwrap_err().contains("not validly signed"));
        assert!(version.unwrap_err().contains("no readable version"));
    }

    #[test]
    fn system_binaries_are_signed_by_someone_else() {
        let kernel32 = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32").join("kernel32.dll");
        // Catalog-signed system files carry no embedded signature; either
        // way they must not pass as Devolutions'.
        assert!(verify_publisher(&kernel32).is_err());
        let [major, ..] = file_version(&kernel32).unwrap();
        assert!(major >= 6);
    }

    #[test]
    fn subjects_must_match_every_field() {
        let subject = |cn: &str, o: &str, c: &str| Subject {
            common_name: cn.to_owned(),
            organization: o.to_owned(),
            country: c.to_owned(),
        };
        assert!(subject("Devolutions Inc", "Devolutions Inc", "CA").is(&PUBLISHER));
        assert!(!subject("Devolutions Inc", "Someone Else", "CA").is(&PUBLISHER));
        assert!(!subject("Devolutions Inc", "Devolutions Inc", "US").is(&PUBLISHER));
        assert!(!subject("Devolutions", "Devolutions Inc", "CA").is(&PUBLISHER));
    }

    /// Set JIFFSHOT_SIGNED_EXE to a released jiffshot.exe to check a real
    /// signature, including the online revocation check.
    #[test]
    fn released_binaries_pass_when_given() {
        let Some(path) = std::env::var_os("JIFFSHOT_SIGNED_EXE") else { return };
        let path = Path::new(&path);
        verify_publisher(path).unwrap();
        assert!(file_version(path).is_ok());
    }
}
