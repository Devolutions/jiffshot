//! Windows taskbar grouping for the Capture window.

use std::io::{self, Write};
use windows::core::{w, PCWSTR};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::SHStrDupW;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_DESTROY, WM_NCDESTROY};

const CAPTURE_APP_ID: PCWSTR = w!("Devolutions.Jiffshot.Capture");
const SUBCLASS_ID: usize = 1;

fn set_identity(hwnd: HWND, separate: bool) -> windows::core::Result<()> {
    let mut value = PROPVARIANT::default();
    if separate {
        // SAFETY: the string is NUL-terminated; SHStrDupW returns a CoTaskMem-owned copy.
        let id = unsafe { SHStrDupW(CAPTURE_APP_ID)? };
        // SAFETY: this variant now owns the string and will free it on drop.
        unsafe {
            (*value.Anonymous.Anonymous).vt = VT_LPWSTR;
            (*value.Anonymous.Anonymous).Anonymous.pwszVal = id;
        }
    }
    // SAFETY: hwnd is a live window belonging to this UI thread, and SetValue copies value.
    unsafe {
        let store: IPropertyStore =
            SHGetPropertyStoreForWindow(windows::Win32::Foundation::HWND(hwnd))?;
        store.SetValue(&PKEY_AppUserModel_ID, &value)
    }
}

pub(crate) fn set_separate(hwnd: isize, separate: bool) -> std::result::Result<(), String> {
    if hwnd == 0 {
        return Err("the Capture window handle is unavailable".into());
    }
    let hwnd = hwnd as HWND;
    if separate {
        // SAFETY: this window is owned by the UI thread, and the callback is static.
        if unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0) } == 0 {
            return Err(format!(
                "could not monitor the Capture window: {}",
                io::Error::last_os_error()
            ));
        }
    }
    set_identity(hwnd, separate).map_err(|error| error.to_string())
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if message == WM_DESTROY {
        if let Err(error) = set_identity(hwnd, false) {
            let _ = writeln!(
                io::stderr().lock(),
                "Could not clear the Capture window taskbar identity: {error}"
            );
        }
    }
    if message == WM_NCDESTROY {
        // SAFETY: this callback was installed with the same window and identifier.
        unsafe { RemoveWindowSubclass(hwnd, Some(subclass), id) };
    }
    // SAFETY: forward the original message to the rest of the subclass chain.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, WS_OVERLAPPEDWINDOW,
    };

    struct Com;

    impl Com {
        fn new() -> Self {
            // SAFETY: this test initializes COM on its own thread and balances it in Drop.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                .ok()
                .expect("initialize the test COM apartment");
            Self
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: this thread successfully initialized COM.
            unsafe { CoUninitialize() };
        }
    }

    struct TestWindow(HWND);

    impl TestWindow {
        fn new() -> Self {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: STATIC is a system class; the terminated name remains valid for the call.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    100,
                    100,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(
                !hwnd.is_null(),
                "create the hidden taskbar fixture: {}",
                io::Error::last_os_error()
            );
            Self(hwnd)
        }

        fn identity(&self) -> Option<String> {
            // SAFETY: the test owns this live window on its COM-initialized thread.
            let store: IPropertyStore =
                unsafe { SHGetPropertyStoreForWindow(windows::Win32::Foundation::HWND(self.0)) }
                    .expect("get the fixture property store");
            // SAFETY: the key is static and the store belongs to the fixture window.
            let value = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }
                .expect("read the taskbar identity");
            if value.is_empty() {
                None
            } else {
                assert_eq!(
                    value.vt(),
                    VT_LPWSTR,
                    "the taskbar identity must use a Unicode string"
                );
                Some(
                    windows::core::BSTR::try_from(&value)
                        .expect("read the identity string")
                        .to_string(),
                )
            }
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: the fixture window was created on this thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn taskbar_identity_changes_live_and_is_cleared_on_destroy() {
        let _com = Com::new();
        let editor = TestWindow::new();
        let capture = TestWindow::new();
        assert_eq!(editor.identity(), None);
        assert_eq!(capture.identity(), None);

        set_separate(capture.0 as isize, true).expect("separate the Capture window");
        assert_eq!(
            capture.identity().as_deref(),
            Some("Devolutions.Jiffshot.Capture")
        );
        assert_eq!(
            editor.identity(),
            None,
            "the editor must keep its original identity"
        );

        set_separate(capture.0 as isize, false).expect("restore taskbar grouping");
        assert_eq!(capture.identity(), None);

        set_separate(capture.0 as isize, true).expect("separate the Capture window again");
        // SAFETY: the pointer-free message is sent only to this test's live window.
        unsafe { SendMessageW(capture.0, WM_DESTROY, 0, 0) };
        assert_eq!(
            capture.identity(),
            None,
            "the window property must be removed before destruction"
        );
    }

    #[test]
    fn taskbar_grouping_rejects_a_missing_window() {
        assert!(set_separate(0, true).is_err());
        assert!(set_separate(0, false).is_err());
    }
}
