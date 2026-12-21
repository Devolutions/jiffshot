//! Screen pixels from displays in HDR mode.
//!
//! With HDR on, the desktop is composed in linear scRGB, where 1.0 is 80
//! nits and SDR white sits at the user's "SDR content brightness". GDI
//! reads windows that present wide-gamut or HDR content (a browser showing
//! a P3 photo, say) without scaling that back, so those windows come out far
//! too bright and clipped. Windows.Graphics.Capture returns the composed
//! display in its 16-bit float form instead; dividing by SDR white and
//! encoding to sRGB gives the colours the user sees. HDR highlights brighter
//! than SDR white are clipped to white.
//!
//! (Desktop Duplication would also return float pixels, but a new
//! duplication only delivers an image once the desktop next changes.)

use crate::{from_wide, Rect};
use std::io;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY,
    DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput6,
};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};

/// scRGB 1.0, in nits.
const SCRGB_WHITE_NITS: f32 = 80.0;

/// A display in HDR mode.
struct HdrOutput {
    adapter: IDXGIAdapter1,
    adapter_luid: LUID,
    monitor: HMONITOR,
    /// Desktop coordinates.
    rect: Rect,
    rotation: DXGI_MODE_ROTATION,
    sdr_white_nits: f32,
}

fn io_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error)
}

/// The displays that are in HDR mode and overlap `area`.
fn hdr_outputs(area: Rect) -> Vec<HdrOutput> {
    let mut found = Vec::new();
    // SAFETY: COM calls on interfaces owned by this function.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return found;
    };
    for a in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else {
            break;
        };
        let Ok(adapter_desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        for o in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else {
                break;
            };
            let Ok(output) = output.cast::<IDXGIOutput6>() else {
                continue;
            };
            let Ok(desc) = (unsafe { output.GetDesc1() }) else {
                continue;
            };
            let d = desc.DesktopCoordinates;
            let rect = Rect::from_ltrb(d.left, d.top, d.right, d.bottom);
            if !desc.AttachedToDesktop.as_bool()
                || desc.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                || rect.intersect(area).is_none()
            {
                continue;
            }
            if let Some(sdr_white_nits) = sdr_white_nits(&from_wide(&desc.DeviceName)) {
                found.push(HdrOutput {
                    adapter: adapter.clone(),
                    adapter_luid: adapter_desc.AdapterLuid,
                    monitor: desc.Monitor,
                    rect,
                    rotation: desc.Rotation,
                    sdr_white_nits,
                });
            }
        }
    }
    found
}

/// The "SDR content brightness" of the display whose GDI name is `device`
/// (such as `\\.\DISPLAY1`), in nits.
fn sdr_white_nits(device: &str) -> Option<f32> {
    // SAFETY: the buffers are sized as GetDisplayConfigBufferSizes asks; every
    // request packet carries its own size.
    unsafe {
        let (mut path_count, mut mode_count) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) != 0
        {
            return None;
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); path_count as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); mode_count as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            std::ptr::null_mut(),
        ) != 0
        {
            return None;
        }
        paths.truncate(path_count as usize);
        paths.iter().find_map(|path| {
            let mut source: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
            source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) != 0
                || !from_wide(&source.viewGdiDeviceName).eq_ignore_ascii_case(device)
            {
                return None;
            }
            let mut white: DISPLAYCONFIG_SDR_WHITE_LEVEL = std::mem::zeroed();
            white.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: std::mem::size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut white.header) != 0 || white.SDRWhiteLevel == 0 {
                return None;
            }
            // SDRWhiteLevel is in thousandths of scRGB 1.0.
            Some(white.SDRWhiteLevel as f32 / 1000.0 * SCRGB_WHITE_NITS)
        })
    }
}

/// The value of an IEEE half-precision float.
fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((bits >> 10) & 0x1f) as i32;
    let mantissa = (bits & 0x3ff) as f32;
    match exponent {
        0 => sign * mantissa * 2f32.powi(-24),
        0x1f if mantissa == 0.0 => sign * f32::INFINITY,
        0x1f => f32::NAN,
        _ => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(exponent - 15),
    }
}

fn srgb_encode(linear: f32) -> f32 {
    if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// Maps every scRGB half-float channel value to its 8-bit sRGB value for a
/// display whose SDR white is `sdr_white_nits`.
fn scrgb_to_srgb_table(sdr_white_nits: f32) -> Box<[u8]> {
    let scale = SCRGB_WHITE_NITS / sdr_white_nits;
    (0..=u16::MAX)
        .map(|bits| {
            let linear = half_to_f32(bits) * scale;
            // NaN and negative values (out-of-gamut colours) become 0.
            let linear = if linear > 0.0 { linear.min(1.0) } else { 0.0 };
            (srgb_encode(linear) * 255.0).round() as u8
        })
        .collect()
}

/// Where the desktop pixel (`x`, `y`) of a display of `width` x `height`
/// desktop pixels lies in its unrotated image.
fn image_point(
    rotation: DXGI_MODE_ROTATION,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
) -> (i32, i32) {
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => (y, width - 1 - x),
        DXGI_MODE_ROTATION_ROTATE180 => (width - 1 - x, height - 1 - y),
        DXGI_MODE_ROTATION_ROTATE270 => (height - 1 - y, x),
        _ => (x, y),
    }
}

/// The size of the unrotated image of a display of `width` x `height`
/// desktop pixels.
fn image_size(rotation: DXGI_MODE_ROTATION, width: i32, height: i32) -> (i32, i32) {
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270 => (height, width),
        _ => (width, height),
    }
}

/// Lets WinRT calls run on threads that never initialized COM.
fn ensure_mta() {
    static MTA: OnceLock<()> = OnceLock::new();
    MTA.get_or_init(|| {
        // SAFETY: keeps a process-wide MTA alive; the cookie is never
        // released.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

/// A Direct3D device for one adapter, reused across captures: creating one
/// takes tens of milliseconds.
#[derive(Clone)]
struct Gpu {
    luid: (u32, i32),
    device: ID3D11Device,
    /// The immediate context, made safe to share by multithread protection.
    context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    interop: IGraphicsCaptureItemInterop,
    /// Capture items made for monitors, by monitor handle.
    items: Vec<(isize, GraphicsCaptureItem)>,
}

// SAFETY: the device is free-threaded, its immediate context is protected by
// ID3D11Multithread, and the WinRT objects are agile.
unsafe impl Send for Gpu {}

static GPUS: Mutex<Vec<Gpu>> = Mutex::new(Vec::new());

impl Gpu {
    fn create(output: &HdrOutput) -> io::Result<Gpu> {
        let (mut device, mut context) = (None, None);
        // SAFETY: plain COM object creation; the out-parameters are owned
        // `Option`s.
        unsafe {
            D3D11CreateDevice(
                &output.adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(io_error)?;
        }
        let device: ID3D11Device = device.ok_or_else(|| io::Error::other("no Direct3D device"))?;
        let context: ID3D11DeviceContext =
            context.ok_or_else(|| io::Error::other("no Direct3D context"))?;
        let multithread: ID3D11Multithread = context.cast().map_err(io_error)?;
        // SAFETY: a live context; the returned previous setting is irrelevant.
        let _ = unsafe { multithread.SetMultithreadProtected(true) };
        let dxgi: IDXGIDevice = device.cast().map_err(io_error)?;
        // SAFETY: wraps a live DXGI device.
        let winrt_device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|device| device.cast())
            .map_err(io_error)?;
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(io_error)?;
        Ok(Gpu {
            luid: (output.adapter_luid.LowPart, output.adapter_luid.HighPart),
            device,
            context,
            winrt_device,
            interop,
            items: Vec::new(),
        })
    }

    /// The device for `output`'s adapter, made on first use.
    fn for_output(output: &HdrOutput) -> io::Result<Gpu> {
        let luid = (output.adapter_luid.LowPart, output.adapter_luid.HighPart);
        let mut gpus = GPUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(gpu) = gpus.iter().find(|gpu| gpu.luid == luid) {
            return Ok(gpu.clone());
        }
        let gpu = Gpu::create(output)?;
        gpus.push(gpu.clone());
        Ok(gpu)
    }

    /// The capture item for `monitor`, made on first use.
    fn item(&self, monitor: HMONITOR) -> io::Result<GraphicsCaptureItem> {
        let key = monitor.0 as isize;
        let mut gpus = GPUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let cached = gpus.iter_mut().find(|gpu| gpu.luid == self.luid);
        if let Some(item) = cached
            .as_ref()
            .and_then(|gpu| gpu.items.iter().find(|(m, _)| *m == key))
        {
            return Ok(item.1.clone());
        }
        // SAFETY: the monitor handle comes from DXGI and is only read.
        let item: GraphicsCaptureItem =
            unsafe { self.interop.CreateForMonitor(monitor) }.map_err(io_error)?;
        if let Some(gpu) = cached {
            gpu.items.push((key, item.clone()));
        }
        Ok(item)
    }

    /// Forgets every cached device and item, after a failure that may come
    /// from a lost device or a display that went away.
    fn forget_all() {
        GPUS.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }
}

/// Windows.Graphics.Capture of one HDR display, holding its latest image.
struct MonitorCapture {
    rect: Rect,
    rotation: DXGI_MODE_ROTATION,
    sdr_white_nits: f32,
    table: Box<[u8]>,
    gpu: Gpu,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// CPU-readable copy of the latest image and its format.
    image: Option<(ID3D11Texture2D, DXGI_FORMAT)>,
}

impl MonitorCapture {
    fn new(output: &HdrOutput) -> io::Result<MonitorCapture> {
        MonitorCapture::start(output).or_else(|_| {
            // A cached device or item may be stale: start over once.
            Gpu::forget_all();
            MonitorCapture::start(output)
        })
    }

    fn start(output: &HdrOutput) -> io::Result<MonitorCapture> {
        ensure_mta();
        let gpu = Gpu::for_output(output)?;
        let item = gpu.item(output.monitor)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &gpu.winrt_device,
            DirectXPixelFormat::R16G16B16A16Float,
            2,
            item.Size().map_err(io_error)?,
        )
        .map_err(io_error)?;
        let session = pool.CreateCaptureSession(&item).map_err(io_error)?;
        // Both are optional: older Windows versions lack them.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture().map_err(io_error)?;
        Ok(MonitorCapture {
            rect: output.rect,
            rotation: output.rotation,
            sdr_white_nits: output.sdr_white_nits,
            table: scrgb_to_srgb_table(output.sdr_white_nits),
            gpu,
            pool,
            session,
            image: None,
        })
    }

    /// Takes the newest image, waiting up to `timeout_ms` for the first
    /// one. Returns whether the image changed: an unchanged display
    /// delivers no new frame and keeps the last image.
    fn refresh(&mut self, timeout_ms: u32) -> io::Result<bool> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let mut latest: Option<Direct3D11CaptureFrame> = None;
        loop {
            // No frame waiting is reported as an error (a null frame).
            while let Ok(frame) = self.pool.TryGetNextFrame() {
                if let Some(older) = latest.replace(frame) {
                    let _ = older.Close();
                }
            }
            if latest.is_some() || self.image.is_some() {
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the display delivered no image",
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let Some(frame) = latest else {
            return Ok(false);
        };
        let copied = self.copy_frame(&frame);
        let _ = frame.Close();
        copied.map(|()| true)
    }

    fn copy_frame(&mut self, frame: &Direct3D11CaptureFrame) -> io::Result<()> {
        // SAFETY: the surface belongs to `frame`, alive for this call.
        let texture: ID3D11Texture2D = unsafe {
            frame
                .Surface()
                .and_then(|surface| surface.cast::<IDirect3DDxgiInterfaceAccess>())
                .and_then(|access| access.GetInterface())
        }
        .map_err(io_error)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: a live texture.
        unsafe { texture.GetDesc(&mut desc) };
        let reusable = self.image.as_ref().filter(|(staging, _)| {
            let mut current = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: an owned texture.
            unsafe { staging.GetDesc(&mut current) };
            (current.Width, current.Height, current.Format)
                == (desc.Width, desc.Height, desc.Format)
        });
        let staging = match reusable {
            Some((staging, _)) => staging.clone(),
            None => {
                let staging_desc = D3D11_TEXTURE2D_DESC {
                    MipLevels: 1,
                    ArraySize: 1,
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                    ..desc
                };
                let mut staging = None;
                // SAFETY: a valid description and an owned out-parameter.
                unsafe {
                    self.gpu
                        .device
                        .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                        .map_err(io_error)?;
                }
                staging.ok_or_else(|| io::Error::other("no staging texture"))?
            }
        };
        // SAFETY: both textures have the same size and format.
        unsafe { self.gpu.context.CopyResource(&staging, &texture) };
        self.image = Some((staging, desc.Format));
        Ok(())
    }

    /// Writes the part of the latest image that overlaps `target` into
    /// `pixels`, the top-down BGRX bitmap of `target`.
    fn copy_into(&self, target: Rect, pixels: &mut [u8]) -> io::Result<()> {
        let Some((staging, format)) = &self.image else {
            return Err(io::Error::other("no image yet"));
        };
        let Some(overlap) = target.intersect(self.rect) else {
            return Ok(());
        };
        let (width, height) = (self.rect.width, self.rect.height);
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: an owned texture.
        unsafe { staging.GetDesc(&mut desc) };
        // The image is either as shown or in the panel's unrotated form.
        let size = (desc.Width as i32, desc.Height as i32);
        let rotation = if size == (width, height) {
            DXGI_MODE_ROTATION_IDENTITY
        } else if size == image_size(self.rotation, width, height) {
            self.rotation
        } else {
            return Err(io::Error::other(format!(
                "captured image is {}x{}, display is {width}x{height}",
                desc.Width, desc.Height
            )));
        };
        let half_float = match *format {
            DXGI_FORMAT_R16G16B16A16_FLOAT => true,
            DXGI_FORMAT_B8G8R8A8_UNORM => false,
            other => {
                return Err(io::Error::other(format!(
                    "captured image format {}",
                    other.0
                )))
            }
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: a staging texture with CPU read access; unmapped below.
        unsafe {
            self.gpu
                .context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(io_error)?;
        }
        let pitch = mapped.RowPitch as usize;
        // SAFETY: the mapping covers RowPitch bytes for each of the image's
        // rows until Unmap.
        let image = unsafe {
            std::slice::from_raw_parts(mapped.pData as *const u8, pitch * desc.Height as usize)
        };
        // The threads below get plain data only: the COM objects stay here.
        let (table, origin) = (&*self.table, self.rect);
        let convert = |y: i32, row: &mut [u8]| {
            for x in overlap.x..overlap.x + overlap.width {
                let (u, v) = image_point(rotation, width, height, x - origin.x, y - origin.y);
                let out = &mut row[(x - target.x) as usize * 4..][..3];
                if half_float {
                    let at = &image[v as usize * pitch + u as usize * 8..][..6];
                    let channel =
                        |i: usize| table[u16::from_le_bytes([at[i * 2], at[i * 2 + 1]]) as usize];
                    out.copy_from_slice(&[channel(2), channel(1), channel(0)]);
                } else {
                    out.copy_from_slice(&image[v as usize * pitch + u as usize * 4..][..3]);
                }
            }
        };
        let stride = target.width as usize * 4;
        let first = (overlap.y - target.y) as usize;
        let rows = &mut pixels[first * stride..(first + overlap.height as usize) * stride];
        // Large areas are converted on several threads.
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(8)
            .min(overlap.height as usize / 64)
            .max(1);
        let band = (overlap.height as usize).div_ceil(threads);
        std::thread::scope(|scope| {
            for (i, chunk) in rows.chunks_mut(band * stride).enumerate() {
                let convert = &convert;
                scope.spawn(move || {
                    for (j, row) in chunk.chunks_mut(stride).enumerate() {
                        convert(overlap.y + (i * band + j) as i32, row);
                    }
                });
            }
        });
        // SAFETY: unmaps the mapping made above.
        unsafe { self.gpu.context.Unmap(staging, 0) };
        Ok(())
    }
}

impl Drop for MonitorCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Captures of the HDR displays that overlap one capture area, kept for
/// repeated grabs (screen recording).
pub struct HdrSession {
    area: Rect,
    captures: Vec<MonitorCapture>,
}

impl HdrSession {
    /// `None` when no part of `area` is on a display in HDR mode.
    pub fn new(area: Rect) -> io::Result<Option<HdrSession>> {
        let outputs = hdr_outputs(area);
        if outputs.is_empty() {
            return Ok(None);
        }
        let captures = outputs
            .iter()
            .map(MonitorCapture::new)
            .collect::<io::Result<_>>()?;
        Ok(Some(HdrSession { area, captures }))
    }

    /// Whether the HDR displays cover the whole area, so it needs no GDI
    /// pixels.
    pub fn covers_area(&self) -> bool {
        let covered: i64 = self
            .captures
            .iter()
            .filter_map(|capture| capture.rect.intersect(self.area))
            .map(|r| r.width as i64 * r.height as i64)
            .sum();
        covered >= self.area.width as i64 * self.area.height as i64
    }

    /// Writes the HDR displays' part of `pixels`, the top-down BGRX bitmap
    /// of the session's area, with their tone-correct image.
    /// `first_timeout_ms` is how long a display may take to deliver its
    /// first image. With `only_changed`, displays whose image has not
    /// changed since the last call are left alone.
    pub fn correct(
        &mut self,
        pixels: &mut [u8],
        first_timeout_ms: u32,
        only_changed: bool,
    ) -> io::Result<()> {
        for capture in &mut self.captures {
            let changed = capture.refresh(first_timeout_ms)?;
            if changed || !only_changed {
                capture.copy_into(self.area, pixels)?;
            }
        }
        Ok(())
    }

    /// The SDR white levels in use, in nits (diagnostics).
    pub fn sdr_white_nits(&self) -> Vec<f32> {
        self.captures.iter().map(|c| c.sdr_white_nits).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats_decode() {
        assert_eq!(half_to_f32(0x0000), 0.0);
        assert_eq!(half_to_f32(0x3c00), 1.0);
        assert_eq!(half_to_f32(0x4000), 2.0);
        assert_eq!(half_to_f32(0x3800), 0.5);
        assert_eq!(half_to_f32(0xbc00), -1.0);
        assert_eq!(half_to_f32(0x0001), 2f32.powi(-24));
        assert!(half_to_f32(0x7e00).is_nan());
    }

    /// The nearest half float to `v`, by search (tests only).
    fn half_of(v: f32) -> u16 {
        (0..0x7c00u16)
            .min_by(|&a, &b| {
                (half_to_f32(a) - v)
                    .abs()
                    .total_cmp(&(half_to_f32(b) - v).abs())
            })
            .unwrap()
    }

    fn srgb_decode(v: u8) -> f32 {
        let c = v as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    #[test]
    fn sdr_colours_survive_the_hdr_composition() {
        // What DWM stores for an 8-bit sRGB value on a display with SDR white
        // at 280 nits, then what the table reads back.
        let white = 280.0;
        let table = scrgb_to_srgb_table(white);
        for v in [0u8, 1, 3, 32, 64, 128, 169, 192, 244, 255] {
            let stored = half_of(srgb_decode(v) * white / SCRGB_WHITE_NITS);
            let back = table[stored as usize];
            assert!(back.abs_diff(v) <= 1, "{v} came back as {back}");
        }
    }

    #[test]
    fn highlights_clip_and_negatives_go_black() {
        let table = scrgb_to_srgb_table(200.0);
        assert_eq!(table[half_of(12.5) as usize], 255);
        assert_eq!(table[0xbc00], 0);
        assert_eq!(table[0x7e00], 0);
    }

    #[test]
    fn rotated_images_map_corners_to_corners() {
        // A 3x2 desktop.
        let (w, h) = (3, 2);
        for rotation in [
            DXGI_MODE_ROTATION_IDENTITY,
            DXGI_MODE_ROTATION_ROTATE90,
            DXGI_MODE_ROTATION_ROTATE180,
            DXGI_MODE_ROTATION_ROTATE270,
        ] {
            let (iw, ih) = image_size(rotation, w, h);
            let mut seen = std::collections::HashSet::new();
            for y in 0..h {
                for x in 0..w {
                    let (u, v) = image_point(rotation, w, h, x, y);
                    assert!(
                        (0..iw).contains(&u) && (0..ih).contains(&v),
                        "{rotation:?} {x},{y}"
                    );
                    seen.insert((u, v));
                }
            }
            assert_eq!(
                seen.len(),
                (w * h) as usize,
                "{rotation:?} is not one-to-one"
            );
        }
        // Rotated 90° clockwise for display: the image's top-left pixel
        // shows at the desktop's top-right.
        assert_eq!(
            image_point(DXGI_MODE_ROTATION_ROTATE90, w, h, w - 1, 0),
            (0, 0)
        );
        assert_eq!(
            image_point(DXGI_MODE_ROTATION_ROTATE270, w, h, 0, h - 1),
            (0, 0)
        );
        assert_eq!(
            image_point(DXGI_MODE_ROTATION_ROTATE180, w, h, w - 1, h - 1),
            (0, 0)
        );
    }
}
