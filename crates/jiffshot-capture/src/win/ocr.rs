//! Text recognition with the Windows OCR engine (`Windows.Media.Ocr`), in
//! the user's profile languages. Runs on its own multithreaded-apartment
//! thread, so callers on an STA (the UI thread) can block on it safely.

use super::{Line, Word};
use crate::Rect;
use std::sync::Mutex;
use windows::Foundation::Rect as WinRect;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

/// Recognizes text in a top-down BGRA image. Coordinates in the result are
/// pixels of that image.
pub fn recognize(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<Line>, String> {
    if width == 0 || height == 0 || bgra.len() < (width * height * 4) as usize {
        return Ok(Vec::new());
    }
    let pixels = bgra.to_vec();
    std::thread::spawn(move || run(width, height, pixels))
        .join()
        .map_err(|_| "text recognition crashed".to_owned())?
}

/// Separable symmetric pixel-center bilinear 2x enlargement (weights 3/4 self,
/// 1/4 neighbor along each axis). Preserves stroke symmetry without nearest-
/// neighbor staircasing or asymmetric 0.5-pixel phase shift.
fn upscale_2x(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let nw = w * 2;
    let src = bgra.as_chunks::<4>().0;
    let blend31 = |a: [u8; 4], b: [u8; 4]| -> [u8; 4] {
        [
            ((a[0] as u16 * 3 + b[0] as u16 + 2) >> 2) as u8,
            ((a[1] as u16 * 3 + b[1] as u16 + 2) >> 2) as u8,
            ((a[2] as u16 * 3 + b[2] as u16 + 2) >> 2) as u8,
            255,
        ]
    };
    let expand_row = |y: usize, dst: &mut [[u8; 4]]| {
        let row = &src[y * w..(y + 1) * w];
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let c = row[x];
            dst[x * 2] = blend31(c, row[xm]);
            dst[x * 2 + 1] = blend31(c, row[xp]);
        }
    };
    let mut out = vec![0u8; nw * (h * 2) * 4];
    let out_px = out.as_chunks_mut::<4>().0;
    let mut prev_h = vec![[0u8; 4]; nw];
    let mut curr_h = vec![[0u8; 4]; nw];
    let mut next_h = vec![[0u8; 4]; nw];
    expand_row(0, &mut curr_h);
    prev_h.copy_from_slice(&curr_h);
    for y in 0..h {
        let yp = (y + 1).min(h - 1);
        if yp == y {
            next_h.copy_from_slice(&curr_h);
        } else {
            expand_row(yp, &mut next_h);
        }
        let (dst0, dst1) = out_px[(y * 2) * nw..(y * 2 + 2) * nw].split_at_mut(nw);
        for x in 0..nw {
            let c = curr_h[x];
            dst0[x] = blend31(c, prev_h[x]);
            dst1[x] = blend31(c, next_h[x]);
        }
        std::mem::swap(&mut prev_h, &mut curr_h);
        std::mem::swap(&mut curr_h, &mut next_h);
    }
    out
}

struct TileBounds {
    tx: u32,
    ty: u32,
    tw: u32,
    th: u32,
    clip_left: bool,
    clip_right: bool,
    clip_top: bool,
    clip_bottom: bool,
}

fn recognize_tile(
    engine: &OcrEngine,
    tile_slice: &[u8],
    tile: &TileBounds,
    scale: u32,
) -> Result<Vec<Line>, String> {
    let err = |error: windows::core::Error| error.message().to_string();
    let writer = DataWriter::new().map_err(err)?;
    writer.WriteBytes(tile_slice).map_err(err)?;
    let buffer = writer.DetachBuffer().map_err(err)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        tile.tw as i32,
        tile.th as i32,
    )
    .map_err(err)?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(err)?
        .join()
        .map_err(err)?;
    let map = |r: WinRect| {
        let x0 = ((r.X + tile.tx as f32) / scale as f32).floor() as i32;
        let y0 = ((r.Y + tile.ty as f32) / scale as f32).floor() as i32;
        let x1 = ((r.X + r.Width + tile.tx as f32) / scale as f32).ceil() as i32;
        let y1 = ((r.Y + r.Height + tile.ty as f32) / scale as f32).ceil() as i32;
        Rect::from_ltrb(x0, y0, x1, y1)
    };
    const SEAM_MARGIN: f32 = 4.0;
    let mut out = Vec::new();
    for line in result.Lines().map_err(err)? {
        let mut words = Vec::new();
        let mut dropped_any = false;
        for word in line.Words().map_err(err)? {
            let wr = word.BoundingRect().map_err(err)?;
            // Skip words sliced by an internal tile seam; the adjacent
            // overlapping tile reads them intact.
            let touches_seam = (tile.clip_left && wr.X <= SEAM_MARGIN)
                || (tile.clip_right && wr.X + wr.Width >= tile.tw as f32 - SEAM_MARGIN)
                || (tile.clip_top && wr.Y <= SEAM_MARGIN)
                || (tile.clip_bottom && wr.Y + wr.Height >= tile.th as f32 - SEAM_MARGIN);
            if touches_seam {
                dropped_any = true;
                continue;
            }
            words.push(Word {
                rect: map(wr),
                text: word.Text().map_err(err)?.to_string(),
            });
        }
        let Some(first) = words.first() else { continue };
        let rect = words
            .iter()
            .skip(1)
            .fold(first.rect, |a, w| a.union(w.rect));
        let text = if dropped_any {
            words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            line.Text().map_err(err)?.to_string()
        };
        out.push(Line { rect, text, words });
    }
    Ok(out)
}

fn run(width: u32, height: u32, bgra: Vec<u8>) -> Result<Vec<Line>, String> {
    let e = |error: windows::core::Error| error.message().to_string();
    static RETAINED_MTA: Mutex<bool> = Mutex::new(false);
    {
        let mut retained = RETAINED_MTA.lock().expect("OCR MTA usage lock poisoned");
        if !*retained {
            // SAFETY: keeps the process MTA alive across OCR worker threads so agile
            // WinRT factories cached by `windows` remain backed by loaded COM servers.
            unsafe { CoIncrementMTAUsage() }.map_err(e)?;
            *retained = true;
        }
    }
    // SAFETY: balanced with RoUninitialize on this fresh worker thread below.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(e)?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: paired with the successful RoInitialize above on this thread.
            unsafe { RoUninitialize() };
        }
    }
    let _apartment = Apartment;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
        "no OCR language is installed (Settings › Time & language › Language)".to_owned()
    })?;
    let max = OcrEngine::MaxImageDimension().map_err(e)?;
    // Upscale 2x whenever the enlarged frame fits inside a single OCR pass
    // (derived directly from the engine's reported max dimension, no tiling).
    let k = if width.max(height).saturating_mul(2) <= max {
        2
    } else {
        1
    };
    let (w, h, pixels) = if k > 1 {
        (width * k, height * k, upscale_2x(width, height, &bgra))
    } else {
        (width, height, bgra)
    };
    // Tile tall or wide images (scrolling captures or 2x-upscaled 1080p frames)
    // to the engine's limit, with an overlap strip so words straddling a tile
    // seam are recognized intact in the adjacent tile.
    let mut lines: Vec<Line> = Vec::new();
    let single_tile = w <= max && h <= max;
    let overlap = if single_tile { 0 } else { 160.min(max / 4) };
    let step_w = max.saturating_sub(overlap).max(1);
    let step_h = max.saturating_sub(overlap).max(1);
    let mut tile_buf = Vec::new();
    let mut ty = 0;
    loop {
        let th = max.min(h - ty);
        let clip_top = ty > 0;
        let clip_bottom = ty + th < h;
        let mut tx = 0;
        loop {
            let tw = max.min(w - tx);
            let clip_left = tx > 0;
            let clip_right = tx + tw < w;
            let tile_slice: &[u8] = if single_tile {
                &pixels
            } else {
                tile_buf.clear();
                tile_buf.reserve((tw * th * 4) as usize);
                for row in ty..ty + th {
                    let start = ((row * w + tx) * 4) as usize;
                    tile_buf.extend_from_slice(&pixels[start..start + (tw * 4) as usize]);
                }
                &tile_buf
            };
            let bounds = TileBounds {
                tx,
                ty,
                tw,
                th,
                clip_left,
                clip_right,
                clip_top,
                clip_bottom,
            };
            let tile_lines = recognize_tile(&engine, tile_slice, &bounds, k)?;
            if single_tile {
                lines.extend(tile_lines);
            } else {
                for line in tile_lines {
                    merge_tile_line(&mut lines, line);
                }
            }
            if !clip_right {
                break;
            }
            tx += step_w;
        }
        if !clip_bottom {
            break;
        }
        ty += step_h;
    }
    Ok(lines)
}

/// Inserts `cand` from an overlapping tile, skipping duplicates of already
/// captured lines and replacing shorter subsumed fragments from a seam edge.
fn merge_tile_line(existing: &mut Vec<Line>, cand: Line) {
    let area = (cand.rect.width as i64).max(1) * (cand.rect.height as i64).max(1);
    for prev in existing.iter_mut() {
        let Some(inter) = prev.rect.intersect(cand.rect) else {
            continue;
        };
        let overlap = inter.width as i64 * inter.height as i64;
        let prev_area = (prev.rect.width as i64).max(1) * (prev.rect.height as i64).max(1);
        if overlap * 2 < area.min(prev_area) {
            continue;
        }
        if prev.text.eq_ignore_ascii_case(&cand.text)
            || prev.text.contains(cand.text.as_str())
            || (overlap * 5 >= area * 4 && prev.text.len() >= cand.text.len())
        {
            return;
        }
        if cand.text.contains(prev.text.as_str())
            || (overlap * 5 >= prev_area * 4 && cand.text.len() > prev.text.len())
        {
            *prev = cand;
            return;
        }
    }
    existing.push(cand);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(rect: Rect, text: &str) -> Line {
        Line {
            rect,
            text: text.into(),
            words: Vec::new(),
        }
    }

    #[test]
    fn merge_tile_line_deduplicates_and_prefers_unbroken_line() {
        let mut lines = vec![mk(Rect::new(100, 10, 60, 16), "Save")];
        // Duplicate of same text is ignored.
        merge_tile_line(&mut lines, mk(Rect::new(101, 10, 59, 16), "Save"));
        assert_eq!(lines.len(), 1);
        // Complete line spanning the overlap replaces the shorter fragment.
        merge_tile_line(&mut lines, mk(Rect::new(100, 10, 110, 16), "Save As"));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Save As");
        // Shorter fragment after complete line is ignored.
        merge_tile_line(&mut lines, mk(Rect::new(160, 10, 50, 16), "As"));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Save As");
    }

    #[test]
    fn upscale_2x_is_symmetric_and_preserves_dimensions() {
        // 3x1 BGRA image with a centered dark vertical stroke at x=1 on white.
        let src = [
            255, 255, 255, 255, // x=0
            0, 0, 0, 255, // x=1
            255, 255, 255, 255, // x=2
        ];
        let out = upscale_2x(3, 1, &src);
        assert_eq!(out.len(), 6 * 2 * 4);
        let row = &out[..6 * 4];
        let b = |x: usize| row[x * 4];
        // Left/right mirror symmetry around the stroke center (no phase shift).
        assert_eq!(b(0), b(5));
        assert_eq!(b(1), b(4));
        assert_eq!(b(2), b(3));
        assert!(b(2) < b(1) && b(1) < b(0));
    }
}
