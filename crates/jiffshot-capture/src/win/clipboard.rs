//! Puts a capture on the clipboard as a 24-bit DIB (understood everywhere)
//! and as PNG (kept lossless by Office, browsers and chat apps), and reads
//! images, files and text back for pasting.

use crate::{wide, Frame};
use std::io;
use std::path::PathBuf;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;

/// Something on the clipboard the editor can paste.
pub enum Pasted {
    /// Straight-alpha RGBA, top-down.
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Files(Vec<PathBuf>),
    Text(String),
}

fn dib_bytes(frame: &Frame) -> Vec<u8> {
    let row = (frame.width as usize * 3 + 3) & !3;
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: frame.width as i32,
        // Bottom-up: some consumers mishandle top-down clipboard DIBs.
        biHeight: frame.height as i32,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB,
        biSizeImage: (row * frame.height as usize) as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let header_len = std::mem::size_of::<BITMAPINFOHEADER>();
    let mut bytes = vec![0u8; header_len + row * frame.height as usize];
    // SAFETY: BITMAPINFOHEADER is plain old data and `bytes` is large enough.
    unsafe { std::ptr::write_unaligned(bytes.as_mut_ptr() as *mut BITMAPINFOHEADER, header) };
    // Bottom-up: DIB row `i` is frame row `height - 1 - i`. Bands of rows
    // are converted across cores; a 4K capture is 37 MB to repack.
    let height = frame.height as usize;
    let width = frame.width as usize;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let per = height.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (band, rows) in bytes[header_len..].chunks_mut(per * row).enumerate() {
            scope.spawn(move || {
                for (i, dst) in rows.chunks_exact_mut(row).enumerate() {
                    let y = height - 1 - (band * per + i);
                    let src = &frame.pixels[y * frame.stride()..(y + 1) * frame.stride()];
                    for (d, s) in dst[..width * 3].chunks_exact_mut(3).zip(src.chunks_exact(4)) {
                        d[0] = s[0];
                        d[1] = s[1];
                        d[2] = s[2];
                    }
                }
            });
        }
    });
    bytes
}

/// Decodes a packed DIB (header, optional masks, pixels) of 24 or 32 bits
/// into top-down straight RGBA.
pub fn decode_dib(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.len() < 40 {
        return None;
    }
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let header_size = u32_at(0) as usize;
    let width = u32_at(4) as i32;
    let height = u32_at(8) as i32;
    let bits = u16::from_le_bytes([bytes[14], bytes[15]]);
    let compression = u32_at(16);
    if header_size < 40
        || header_size > bytes.len()
        || width <= 0
        || height == 0
        || !(bits == 24 || bits == 32)
        || !matches!(compression, 0 | 3 | 6)
    {
        return None;
    }
    // BITMAPINFOHEADER bitfields append their masks; larger headers include them.
    let masks = if header_size == 40 {
        match compression {
            3 => 12,
            6 => 16,
            _ => 0,
        }
    } else {
        0
    };
    let Some(offset) = header_size.checked_add(masks) else {
        return None;
    };
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let Some(row) = w
        .checked_mul(bits as usize / 8)
        .and_then(|row| row.checked_add(3))
        .map(|row| row & !3)
    else {
        return None;
    };
    let Some(data_len) = row.checked_mul(h) else {
        return None;
    };
    let Some(data_end) = offset.checked_add(data_len) else {
        return None;
    };
    if bytes.len() < data_end {
        return None;
    }
    let Some(output_len) = w.checked_mul(h).and_then(|pixels| pixels.checked_mul(4)) else {
        return None;
    };
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(output_len).ok()?;
    rgba.resize(output_len, 0);
    let mut any_alpha = false;
    for y in 0..h {
        let src_y = if height > 0 { h - 1 - y } else { y };
        let src = &bytes[offset + src_y * row..];
        for x in 0..w {
            let (b, g, r, a) = if bits == 32 {
                let p = &src[x * 4..x * 4 + 4];
                (p[0], p[1], p[2], p[3])
            } else {
                let p = &src[x * 3..x * 3 + 3];
                (p[0], p[1], p[2], 255)
            };
            any_alpha |= a != 0;
            rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    if bits == 32 && !any_alpha {
        // Most producers leave the fourth byte zero: the image is opaque.
        rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    Some((w as u32, h as u32, rgba))
}

fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
        png::ColorType::GrayscaleAlpha => buf
            .chunks_exact(2)
            .take(w * h)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return None,
    };
    Some((info.width, info.height, rgba))
}

fn global(bytes: &[u8]) -> io::Result<HANDLE> {
    // SAFETY: the block is allocated with the needed size and unlocked
    // before ownership passes to the clipboard.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let target = GlobalLock(handle) as *mut u8;
        if target.is_null() {
            GlobalFree(handle);
            return Err(io::Error::last_os_error());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        GlobalUnlock(handle);
        Ok(handle)
    }
}

/// Copies the bytes of a clipboard HGLOBAL.
unsafe fn global_bytes(handle: HANDLE) -> Option<Vec<u8>> {
    if handle.is_null() {
        return None;
    }
    let p = GlobalLock(handle) as *const u8;
    if p.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(p, GlobalSize(handle)).to_vec();
    GlobalUnlock(handle);
    Some(bytes)
}

/// Opens the clipboard, retrying briefly while another app holds it.
fn open(owner: isize) -> io::Result<()> {
    for _ in 0..10 {
        // SAFETY: plain Win32 call; the caller closes the clipboard.
        if unsafe { OpenClipboard(owner as HWND) } != 0 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(io::Error::last_os_error())
}

/// Replaces the clipboard contents with `(format, bytes)` pairs.
fn put(owner: isize, items: &[(u32, &[u8])]) -> io::Result<()> {
    open(owner)?;
    // SAFETY: the clipboard is open on this thread; each HGLOBAL is freed
    // if the clipboard does not take ownership of it.
    unsafe {
        let result = (|| {
            EmptyClipboard();
            for &(format, bytes) in items {
                let handle = global(bytes)?;
                if SetClipboardData(format, handle).is_null() {
                    let error = io::Error::last_os_error();
                    GlobalFree(handle);
                    return Err(error);
                }
            }
            Ok(())
        })();
        CloseClipboard();
        result
    }
}

/// Replaces the clipboard contents with `frame`. `owner` must be a window of
/// this process; the clipboard rejects data without an owner.
pub fn copy(frame: &Frame, owner: isize) -> io::Result<()> {
    copy_with_png(frame, None, owner)
}

/// Like [`copy`], with the frame's PNG bytes when they are already encoded
/// (a capture just saved to the library).
pub fn copy_with_png(frame: &Frame, png: Option<&[u8]>, owner: isize) -> io::Result<()> {
    let (dib, encoded) = payload_with_png(frame, png)?;
    let png = png.unwrap_or(&encoded);
    // SAFETY: plain Win32 call with a NUL-terminated name.
    let png_format = unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) };
    put(owner, &[(CF_DIB, &dib), (png_format, png)])
}

/// The DIB and PNG bytes [`copy`] puts on the clipboard (for timing).
#[doc(hidden)]
pub fn payload(frame: &Frame) -> io::Result<(Vec<u8>, Vec<u8>)> {
    payload_with_png(frame, None)
}

/// What [`copy_with_png`] still makes when the PNG is given (for timing).
#[doc(hidden)]
pub fn payload_reusing_png(frame: &Frame) -> io::Result<Vec<u8>> {
    payload_with_png(frame, Some(&[])).map(|(dib, _)| dib)
}

/// The DIB, and the PNG unless it is given (then the second value is
/// empty). The two are made side by side: the PNG takes several times
/// longer than the DIB.
fn payload_with_png(frame: &Frame, png: Option<&[u8]>) -> io::Result<(Vec<u8>, Vec<u8>)> {
    frame.validate()?;
    if png.is_some() {
        return Ok((dib_bytes(frame), Vec::new()));
    }
    std::thread::scope(|scope| {
        let dib = scope.spawn(|| dib_bytes(frame));
        let png = frame.encode_png_vec()?;
        let dib = dib
            .join()
            .map_err(|_| io::Error::other("could not convert the image for the clipboard"))?;
        Ok((dib, png))
    })
}

fn utf16_bytes(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
    for unit in text.encode_utf16().chain(Some(0)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// Replaces the clipboard contents with text.
pub fn copy_text(text: &str, owner: isize) -> io::Result<()> {
    let units = utf16_bytes(text);
    put(owner, &[(CF_UNICODETEXT, &units)])
}

/// Replaces the clipboard contents with text that Windows clipboard history,
/// cloud clipboard sync and clipboard monitors are asked to skip (for
/// secrets).
pub fn copy_private_text(text: &str, owner: isize) -> io::Result<()> {
    static FORMATS: std::sync::OnceLock<[u32; 3]> = std::sync::OnceLock::new();
    let formats = FORMATS.get_or_init(|| {
        // SAFETY: plain Win32 calls with NUL-terminated names.
        let reg = |name: &str| unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
        [
            reg("ExcludeClipboardContentFromMonitorProcessing"),
            reg("CanIncludeInClipboardHistory"),
            reg("CanUploadToCloudClipboard"),
        ]
    });
    let units = utf16_bytes(text);
    let zero = 0u32.to_le_bytes();
    let mut items: Vec<(u32, &[u8])> = Vec::with_capacity(4);
    items.push((CF_UNICODETEXT, &units));
    for &fmt in formats {
        if fmt != 0 {
            items.push((fmt, &zero));
        }
    }
    put(owner, &items)
}

/// The `CF_HDROP` payload for `files`: a `DROPFILES` header followed by a
/// double-NUL-terminated list of wide paths.
fn hdrop_bytes(files: &[PathBuf]) -> Vec<u8> {
    use windows_sys::Win32::UI::Shell::DROPFILES;
    let header = std::mem::size_of::<DROPFILES>();
    let mut bytes = vec![0u8; header];
    let drop = DROPFILES {
        pFiles: header as u32,
        pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
        fNC: 0,
        fWide: 1,
    };
    // SAFETY: DROPFILES is plain old data and `bytes` is large enough.
    unsafe { std::ptr::write_unaligned(bytes.as_mut_ptr() as *mut DROPFILES, drop) };
    for f in files {
        bytes.extend(crate::wide_path(f).into_iter().flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    bytes
}

/// Replaces the clipboard contents with files, as Explorer's Copy does, so
/// they paste into Explorer, chat apps and mail.
pub fn copy_files(files: &[PathBuf], owner: isize) -> io::Result<()> {
    let hdrop = hdrop_bytes(files);
    // DROPEFFECT_COPY: pasting in Explorer copies rather than moves.
    let effect = 1u32.to_le_bytes();
    // SAFETY: plain Win32 call with a NUL-terminated name.
    let effect_format = unsafe { RegisterClipboardFormatW(wide("Preferred DropEffect").as_ptr()) };
    put(owner, &[(CF_HDROP, &hdrop), (effect_format, &effect)])
}

/// Reads what the editor can paste, preferring images, then files, then
/// text. `owner` is any window of this process.
pub fn read(owner: isize) -> io::Result<Option<Pasted>> {
    open(owner)?;
    // SAFETY: the clipboard is open on this thread; the handles it returns
    // belong to it and are only read while it stays open.
    let result = unsafe {
        let png_format = RegisterClipboardFormatW(wide("PNG").as_ptr());
        let mut image = None;
        if IsClipboardFormatAvailable(png_format) != 0 {
            image = global_bytes(GetClipboardData(png_format)).and_then(|b| decode_png(&b));
        }
        for format in [CF_DIBV5, CF_DIB] {
            if image.is_none() && IsClipboardFormatAvailable(format) != 0 {
                image = global_bytes(GetClipboardData(format)).and_then(|b| decode_dib(&b));
            }
        }
        if let Some((width, height, rgba)) = image {
            Some(Pasted::Image {
                width,
                height,
                rgba,
            })
        } else if IsClipboardFormatAvailable(CF_HDROP) != 0 {
            let drop = GetClipboardData(CF_HDROP) as HDROP;
            let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
            let files = (0..count)
                .map(|i| {
                    let len = DragQueryFileW(drop, i, std::ptr::null_mut(), 0) as usize;
                    let mut buf = vec![0u16; len + 1];
                    DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                    crate::path_from_wide(&buf)
                })
                .collect();
            Some(Pasted::Files(files))
        } else if IsClipboardFormatAvailable(CF_UNICODETEXT) != 0 {
            global_bytes(GetClipboardData(CF_UNICODETEXT)).map(|b| {
                let units: Vec<u16> = b
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                Pasted::Text(crate::from_wide(&units))
            })
        } else {
            None
        }
    };
    // SAFETY: opened above, on this thread.
    unsafe { CloseClipboard() };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dib_is_bottom_up_bgr_with_padded_rows() {
        let mut frame = Frame::new(3, 2);
        frame.pixels[..4].copy_from_slice(&[1, 2, 3, 0]); // top-left
        frame.pixels[12..16].copy_from_slice(&[4, 5, 6, 0]); // bottom-left
        let bytes = dib_bytes(&frame);
        let header = std::mem::size_of::<BITMAPINFOHEADER>();
        assert_eq!(bytes.len(), header + 12 * 2);
        assert_eq!(&bytes[header..header + 3], &[4, 5, 6]);
        assert_eq!(&bytes[header + 12..header + 15], &[1, 2, 3]);
        let (w, h, rgba) = decode_dib(&bytes).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(&rgba[..4], &[3, 2, 1, 255], "top-left back as RGBA");
        assert_eq!(&rgba[12..16], &[6, 5, 4, 255]);
    }

    #[test]
    fn dib_rejects_invalid_headers_compressions_and_dimensions() {
        let make_dib = |header_size: u32, width: i32, height: i32, bits: u16, compression: u32| {
            let mut bytes = vec![0; 40];
            bytes[0..4].copy_from_slice(&header_size.to_le_bytes());
            bytes[4..8].copy_from_slice(&width.to_le_bytes());
            bytes[8..12].copy_from_slice(&height.to_le_bytes());
            bytes[14..16].copy_from_slice(&bits.to_le_bytes());
            bytes[16..20].copy_from_slice(&compression.to_le_bytes());
            bytes
        };
        assert!(decode_dib(&make_dib(0, 1, 1, 32, 0)).is_none());
        assert!(decode_dib(&make_dib(41, 1, 1, 32, 0)).is_none());
        assert!(decode_dib(&make_dib(40, 1, 1, 32, 4)).is_none());
        assert!(decode_dib(&make_dib(40, i32::MAX, i32::MAX, 32, 0)).is_none());
    }

    #[test]
    fn hdrop_is_a_wide_double_nul_terminated_list() {
        use windows_sys::Win32::UI::Shell::DROPFILES;
        let bytes = hdrop_bytes(&[PathBuf::from(r"C:\a.png"), PathBuf::from(r"D:\b c.mp4")]);
        let header = std::mem::size_of::<DROPFILES>();
        let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        assert_eq!(u32_at(0) as usize, header, "pFiles");
        assert_eq!(u32_at(header - 4), 1, "fWide");
        let units: Vec<u16> = bytes[header..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "C:\\a.png\0D:\\b c.mp4\0\0");
    }
}
