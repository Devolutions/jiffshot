//! Pixel-level helpers on premultiplied RGBA pixmaps: copies, coverage
//! blending, blur, pixelation, and the transparency checkerboard.

use crate::color::Rgba;
use crate::geom::IRect;
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Finds the content inside near-solid edges matching the top-left pixel.
pub fn trim_bounds(image: &Pixmap) -> Option<IRect> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let pixels = image.pixels();
    let edge = pixels.first()?.demultiply();
    let same = |x: usize, y: usize| {
        let color = pixels[y * width + x].demultiply();
        let close = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 8;
        close(color.red(), edge.red())
            && close(color.green(), edge.green())
            && close(color.blue(), edge.blue())
            && close(color.alpha(), edge.alpha())
    };
    let row = |y: usize| (0..width).all(|x| same(x, y));
    let column = |x: usize, top: usize, bottom: usize| (top..bottom).all(|y| same(x, y));
    let top = (0..height).find(|&y| !row(y))?;
    let bottom = (0..height).rev().find(|&y| !row(y))? + 1;
    let left = (0..width).find(|&x| !column(x, top, bottom))?;
    let right = (0..width).rev().find(|&x| !column(x, top, bottom))? + 1;
    let bounds = IRect::new(
        left as i32,
        top as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    );
    (bounds != IRect::of_size(image.width(), image.height())).then_some(bounds)
}

/// Copies `area` of `src` to (`dx`, `dy`) in `dst`, clipped to both.
pub fn copy_area(src: &Pixmap, area: IRect, dst: &mut Pixmap, dx: i32, dy: i32) {
    let Some(a) = area.intersect(&IRect::of_size(src.width(), src.height())) else {
        return;
    };
    let (dx, dy) = (
        i64::from(dx) + i64::from(a.x) - i64::from(area.x),
        i64::from(dy) + i64::from(a.y) - i64::from(area.y),
    );
    let (left, top) = (dx.max(0), dy.max(0));
    let (right, bottom) = (
        (dx + i64::from(a.w)).min(i64::from(dst.width())),
        (dy + i64::from(a.h)).min(i64::from(dst.height())),
    );
    if right <= left || bottom <= top {
        return;
    }
    let (sx, sy) = (
        i64::from(a.x) + left - dx,
        i64::from(a.y) + top - dy,
    );
    let (left, top, sx, sy) = (left as usize, top as usize, sx as usize, sy as usize);
    let (width, height) = ((right - left as i64) as usize, (bottom - top as i64) as usize);
    let (ss, ds) = (src.width() as usize * 4, dst.width() as usize * 4);
    let row_bytes = width * 4;
    let src = src.data();
    let dst = dst.data_mut();
    for row in 0..height {
        let s = (sy + row) * ss + sx * 4;
        let t = (top + row) * ds + left * 4;
        dst[t..t + row_bytes].copy_from_slice(&src[s..s + row_bytes]);
    }
}

/// A new pixmap holding `area` of `src` (transparent outside it).
pub fn extract(src: &Pixmap, area: IRect) -> Option<Pixmap> {
    let mut out = Pixmap::new(area.w.max(1) as u32, area.h.max(1) as u32)?;
    copy_area(src, area, &mut out, 0, 0);
    Some(out)
}

/// Blends `color` at `coverage` (0..=1) over pixel (`x`, `y`).
#[inline]
pub fn blend(pixmap: &mut Pixmap, x: i32, y: i32, color: Rgba, coverage: f32) {
    if x < 0
        || y < 0
        || x >= pixmap.width() as i32
        || y >= pixmap.height() as i32
        || coverage <= 0.0
    {
        return;
    }
    let a = color.a as f32 / 255.0 * coverage.min(1.0);
    let i = (y as usize * pixmap.width() as usize + x as usize) * 4;
    let d = &mut pixmap.data_mut()[i..i + 4];
    let inv = 1.0 - a;
    d[0] = (color.r as f32 * a + d[0] as f32 * inv).round().min(255.0) as u8;
    d[1] = (color.g as f32 * a + d[1] as f32 * inv).round().min(255.0) as u8;
    d[2] = (color.b as f32 * a + d[2] as f32 * inv).round().min(255.0) as u8;
    d[3] = (255.0 * a + d[3] as f32 * inv).round().min(255.0) as u8;
}

/// Three box-blur passes (close to a Gaussian of sigma ~ `radius` / 1.7)
/// over `area`, using only pixels inside it (edges are clamped).
pub fn blur_area(pixmap: &mut Pixmap, area: IRect, radius: u32) {
    let Some(a) = area.intersect(&IRect::of_size(pixmap.width(), pixmap.height())) else {
        return;
    };
    if radius == 0 {
        return;
    }
    if a == IRect::of_size(pixmap.width(), pixmap.height()) {
        // The whole image blurs in place, without a copy out and back.
        let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
        blur_plane::<4>(pixmap.data_mut(), w, h, radius);
        return;
    }
    let mut buf = extract(pixmap, a).expect("non-empty area");
    let (w, h) = (buf.width() as usize, buf.height() as usize);
    blur_plane::<4>(buf.data_mut(), w, h, radius);
    copy_area(&buf, IRect::new(0, 0, a.w, a.h), pixmap, a.x, a.y);
}

/// [`blur_area`] on one byte per pixel, such as a shadow's alpha.
pub fn blur_alpha(mask: &mut [u8], width: usize, height: usize, radius: u32) {
    blur_plane::<1>(mask, width, height, radius);
}

/// The three horizontal and vertical box passes of [`blur_area`] over `w`
/// × `h` pixels of `C` interleaved bytes, on several threads for large
/// images. Each pass rounds every window's mean as the single-threaded
/// running sum did, so the result does not depend on the thread count.
fn blur_plane<const C: usize>(data: &mut [u8], w: usize, h: usize, radius: u32) {
    if radius == 0 || w == 0 || h == 0 {
        return;
    }
    debug_assert_eq!(data.len(), w * h * C);
    let mut tmp = vec![0u8; data.len()];
    // u32 holds 255 × the widest window up to this radius.
    if radius <= 1 << 20 {
        let means = Means::<u32>::new(radius);
        for _ in 0..3 {
            box_rows::<u32, C>(data, &mut tmp, w, radius as usize, &means);
            box_columns::<u32, C>(&tmp, data, w, h, radius as usize, &means);
        }
    } else {
        let means = Means::<u64>::new(radius);
        for _ in 0..3 {
            box_rows::<u64, C>(data, &mut tmp, w, radius as usize, &means);
            box_columns::<u64, C>(&tmp, data, w, h, radius as usize, &means);
        }
    }
}

/// The running sums' integer type.
trait Sum:
    Copy
    + Default
    + Send
    + Sync
    + From<u8>
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<Output = Self>
    + std::ops::Div<Output = Self>
{
    fn of(n: u64) -> Self;
    fn index(self) -> usize;
}

impl Sum for u32 {
    fn of(n: u64) -> Self {
        n as u32
    }
    fn index(self) -> usize {
        self as usize
    }
}

impl Sum for u64 {
    fn of(n: u64) -> Self {
        n
    }
    fn index(self) -> usize {
        self as usize
    }
}

/// A window sum's rounded mean, looked up when the table is small (a
/// division per channel was most of the blur's time).
struct Means<T> {
    window: T,
    half: T,
    table: Vec<u8>,
}

impl<T: Sum> Means<T> {
    fn new(radius: u32) -> Self {
        let window = 2 * u64::from(radius) + 1;
        let half = window / 2;
        let table = if window <= 4096 {
            (0..=255 * window)
                .map(|sum| ((sum + half) / window) as u8)
                .collect()
        } else {
            Vec::new()
        };
        Means {
            window: T::of(window),
            half: T::of(half),
            table,
        }
    }

    #[inline]
    fn of(&self, sum: T) -> u8 {
        match self.table.get(sum.index()) {
            Some(mean) => *mean,
            None => ((sum + self.half) / self.window).index() as u8,
        }
    }
}

/// How many row bands a pass over `bytes` uses.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn band_count(rows: usize, bytes: usize) -> usize {
    static THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if bytes < 1 << 18 {
        return 1;
    }
    let threads =
        *THREADS.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(8)));
    threads.min(rows).max(1)
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn band_count(_rows: usize, _bytes: usize) -> usize {
    1
}

/// Runs `f(first_row, band)` over bands of `dst`'s rows of `row_len`
/// items, on several threads when `dst` is large.
pub(crate) fn for_bands<T: Send>(
    dst: &mut [T],
    row_len: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    let rows = dst.len() / row_len.max(1);
    let bands = band_count(rows, std::mem::size_of_val(dst));
    if bands <= 1 {
        f(0, dst);
        return;
    }
    let per_band = rows.div_ceil(bands);
    std::thread::scope(|scope| {
        for (i, band) in dst.chunks_mut(per_band * row_len).enumerate() {
            let f = &f;
            scope.spawn(move || f(i * per_band, band));
        }
    });
}

/// The edge-clamped window around `at` on a line ending at `last`: how
/// many copies of the first and of the last value it holds, then the
/// indices inside the line.
fn window_at(at: usize, last: usize, radius: usize) -> (u64, u64, std::ops::RangeInclusive<usize>) {
    let below = radius.saturating_sub(at) as u64;
    let above = at.saturating_add(radius).saturating_sub(last) as u64;
    let inside = at.saturating_sub(radius)..=at.saturating_add(radius).min(last);
    (below, above, inside)
}

/// One horizontal box pass from `src` to `dst`.
fn box_rows<T: Sum, const C: usize>(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    radius: usize,
    means: &Means<T>,
) {
    let row_len = w * C;
    let last = w - 1;
    for_bands(dst, row_len, |first, band| {
        for (k, out) in band.chunks_exact_mut(row_len).enumerate() {
            let row = &src[(first + k) * row_len..][..row_len];
            let mut sum = [T::default(); C];
            let (below, above, inside) = window_at(0, last, radius);
            for c in 0..C {
                sum[c] = T::of(below) * T::from(row[c]) + T::of(above) * T::from(row[last * C + c]);
            }
            for i in inside {
                for c in 0..C {
                    sum[c] = sum[c] + T::from(row[i * C + c]);
                }
            }
            for i in 0..w {
                let leaving = i.saturating_sub(radius) * C;
                let entering = i.saturating_add(radius).saturating_add(1).min(last) * C;
                for c in 0..C {
                    out[i * C + c] = means.of(sum[c]);
                    sum[c] = sum[c] + T::from(row[entering + c]) - T::from(row[leaving + c]);
                }
            }
        }
    });
}

/// One vertical box pass from `src` to `dst`, a row at a time: each band
/// keeps a running sum per column.
fn box_columns<T: Sum, const C: usize>(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    radius: usize,
    means: &Means<T>,
) {
    let row_len = w * C;
    let last = h - 1;
    let row = |y: usize| &src[y * row_len..][..row_len];
    for_bands(dst, row_len, |first, band| {
        let (below, above, inside) = window_at(first, last, radius);
        let mut sums: Vec<T> = row(0)
            .iter()
            .zip(row(last))
            .map(|(t, b)| T::of(below) * T::from(*t) + T::of(above) * T::from(*b))
            .collect();
        for y in inside {
            for (s, v) in sums.iter_mut().zip(row(y)) {
                *s = *s + T::from(*v);
            }
        }
        for (k, out) in band.chunks_exact_mut(row_len).enumerate() {
            let y = first + k;
            let entering = row(y.saturating_add(radius).saturating_add(1).min(last));
            let leaving = row(y.saturating_sub(radius));
            for (((o, s), e), l) in out
                .iter_mut()
                .zip(sums.iter_mut())
                .zip(entering)
                .zip(leaving)
            {
                *o = means.of(*s);
                *s = *s + T::from(*e) - T::from(*l);
            }
        }
    });
}

/// Replaces each `block`-sized cell of `area` with its average color.
pub fn pixelate_area(pixmap: &mut Pixmap, area: IRect, block: u32) {
    let Some(a) = area.intersect(&IRect::of_size(pixmap.width(), pixmap.height())) else {
        return;
    };
    let block = block.max(2).min(i32::MAX as u32) as i32;
    let stride = pixmap.width() as usize * 4;
    let data = pixmap.data_mut();
    let mut y = a.y;
    while y < a.bottom() {
        let bh = block.min(a.bottom() - y);
        let mut x = a.x;
        while x < a.right() {
            let bw = block.min(a.right() - x);
            let mut sum = [0u64; 4];
            for row in y..y + bh {
                for col in x..x + bw {
                    let i = row as usize * stride + col as usize * 4;
                    for c in 0..4 {
                        sum[c] += u64::from(data[i + c]);
                    }
                }
            }
            let n = (bw as u64) * (bh as u64);
            let avg = sum.map(|s| ((s + n / 2) / n) as u8);
            for row in y..y + bh {
                for col in x..x + bw {
                    let i = row as usize * stride + col as usize * 4;
                    data[i..i + 4].copy_from_slice(&avg);
                }
            }
            x = x.saturating_add(bw);
        }
        y = y.saturating_add(bh);
    }
}

/// Composites the pixels of `area` over a light/dark checkerboard, so
/// transparency is visible on screen. `origin` keeps the pattern aligned to
/// document coordinates when `pixmap` is a piece of the document.
pub fn checkerboard_under(pixmap: &mut Pixmap, area: IRect, origin: (i32, i32)) {
    let Some(a) = area.intersect(&IRect::of_size(pixmap.width(), pixmap.height())) else {
        return;
    };
    let stride = pixmap.width() as usize * 4;
    let data = pixmap.data_mut();
    for y in a.y..a.bottom() {
        for x in a.x..a.right() {
            let i = y as usize * stride + x as usize * 4;
            let alpha = data[i + 3];
            if alpha == 255 {
                continue;
            }
            let light = (((i64::from(x) + i64::from(origin.0)) >> 3)
                + ((i64::from(y) + i64::from(origin.1)) >> 3))
                & 1
                == 0;
            let bg = if light { 0xFF } else { 0xCC } as f32;
            let inv = 1.0 - alpha as f32 / 255.0;
            for c in 0..3 {
                data[i + c] = (data[i + c] as f32 + bg * inv).round().min(255.0) as u8;
            }
            data[i + 3] = 255;
        }
    }
}

/// Multiplies every pixel's alpha (and premultiplied color) by `opacity`.
pub fn fade(pixmap: &mut Pixmap, opacity: f32) {
    let o = opacity.clamp(0.0, 1.0);
    for b in pixmap.data_mut() {
        *b = (*b as f32 * o).round() as u8;
    }
}

/// Straight color of a pixel, or transparent outside the pixmap.
pub fn pixel(pixmap: &Pixmap, x: i32, y: i32) -> Rgba {
    if x < 0 || y < 0 || x >= pixmap.width() as i32 || y >= pixmap.height() as i32 {
        return Rgba::TRANSPARENT;
    }
    let p = pixmap.pixels()[y as usize * pixmap.width() as usize + x as usize];
    Rgba::from_premultiplied(p)
}

pub fn set_pixel(pixmap: &mut Pixmap, x: i32, y: i32, color: Rgba) {
    if x < 0 || y < 0 || x >= pixmap.width() as i32 || y >= pixmap.height() as i32 {
        return;
    }
    let w = pixmap.width() as usize;
    pixmap.pixels_mut()[y as usize * w + x as usize] = color.premultiplied();
}

/// A pixmap filled with one color.
pub fn solid(width: u32, height: u32, color: Rgba) -> Option<Pixmap> {
    let mut p = Pixmap::new(width.max(1), height.max(1))?;
    let c: PremultipliedColorU8 = color.premultiplied();
    p.pixels_mut().fill(c);
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_bounds_respects_near_solid_edges_and_noop_images() {
        let mut image = solid(8, 8, Rgba::WHITE).expect("image should be valid");
        assert_eq!(trim_bounds(&image), None, "a solid image has no content");
        for y in 2..6 {
            for x in 3..7 {
                set_pixel(&mut image, x, y, Rgba::RED);
            }
        }
        set_pixel(&mut image, 1, 0, Rgba::rgb(247, 255, 255));
        assert_eq!(
            trim_bounds(&image),
            Some(IRect::new(3, 2, 4, 4)),
            "a channel difference of eight still belongs to the edge"
        );
        set_pixel(&mut image, 1, 0, Rgba::rgb(246, 255, 255));
        assert_eq!(
            trim_bounds(&image),
            Some(IRect::new(1, 0, 6, 6)),
            "a channel difference of nine belongs to the content"
        );
        set_pixel(&mut image, 7, 7, Rgba::RED);
        assert_eq!(
            trim_bounds(&image),
            Some(IRect::new(1, 0, 7, 8)),
            "the content can touch three edges"
        );
        set_pixel(&mut image, 0, 3, Rgba::RED);
        assert_eq!(trim_bounds(&image), None, "all edges contain content");
    }

    #[test]
    fn copy_clips_on_every_side() {
        let src = solid(4, 4, Rgba::RED).unwrap();
        let mut dst = solid(4, 4, Rgba::WHITE).unwrap();
        copy_area(&src, IRect::new(-2, -2, 4, 4), &mut dst, 3, 3);
        assert_eq!(pixel(&dst, 3, 3), Rgba::WHITE);
        let mut dst = solid(4, 4, Rgba::WHITE).unwrap();
        copy_area(&src, IRect::new(0, 0, 4, 4), &mut dst, 2, 2);
        assert_eq!(pixel(&dst, 3, 3), Rgba::RED);
        assert_eq!(pixel(&dst, 1, 1), Rgba::WHITE);
    }

    #[test]
    fn copy_area_handles_destination_coordinates_outside_i32() {
        let src = solid(2, 2, Rgba::RED).unwrap();
        let mut dst = solid(2, 2, Rgba::WHITE).unwrap();
        copy_area(
            &src,
            IRect::new(-1, 0, 2, 2),
            &mut dst,
            i32::MAX,
            0,
        );
        assert!(dst.pixels().iter().all(|pixel| *pixel == Rgba::WHITE.premultiplied()));
    }

    #[test]
    fn blur_and_pixelate_average() {
        let mut p = solid(20, 1, Rgba::BLACK).unwrap();
        for x in 10..20 {
            set_pixel(&mut p, x, 0, Rgba::WHITE);
        }
        blur_area(&mut p, IRect::new(0, 0, 20, 1), 3);
        let mid = pixel(&p, 10, 0);
        assert!(mid.r > 60 && mid.r < 200, "{mid:?}");
        let mut q = solid(4, 4, Rgba::BLACK).unwrap();
        set_pixel(&mut q, 0, 0, Rgba::WHITE);
        pixelate_area(&mut q, IRect::new(0, 0, 4, 4), 2);
        assert_eq!(pixel(&q, 1, 1).r, 64);
        assert_eq!(pixel(&q, 3, 3).r, 0);
    }

    /// The single-threaded running-sum blur this module used before.
    fn reference_blur(pixmap: &mut Pixmap, area: IRect, radius: u32) {
        fn pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: u32, horizontal: bool) {
            let (n, lines) = if horizontal { (w, h) } else { (h, w) };
            let at = |line: usize, i: usize| {
                if horizontal {
                    (line * w + i) * 4
                } else {
                    (i * w + line) * 4
                }
            };
            let radius = u64::from(radius);
            let window = 2 * radius + 1;
            for line in 0..lines {
                let (first, last) = (at(line, 0), at(line, n - 1));
                let mut sum = [0u64; 4];
                for c in 0..4 {
                    sum[c] = u64::from(src[first + c]) * (radius + 1);
                    sum[c] += u64::from(src[last + c]) * radius.saturating_sub((n - 1) as u64);
                }
                for i in 1..=radius.min((n - 1) as u64) as usize {
                    for c in 0..4 {
                        sum[c] += u64::from(src[at(line, i) + c]);
                    }
                }
                for i in 0..n {
                    let p = at(line, i);
                    for c in 0..4 {
                        dst[p + c] = ((sum[c] + window / 2) / window) as u8;
                    }
                    let out = at(line, (i as u64).saturating_sub(radius) as usize);
                    let inn = at(line, (i as u64 + radius + 1).min((n - 1) as u64) as usize);
                    for c in 0..4 {
                        sum[c] = sum[c] + u64::from(src[inn + c]) - u64::from(src[out + c]);
                    }
                }
            }
        }
        let a = area
            .intersect(&IRect::of_size(pixmap.width(), pixmap.height()))
            .unwrap();
        let mut buf = extract(pixmap, a).unwrap();
        let (w, h) = (buf.width() as usize, buf.height() as usize);
        let mut tmp = vec![0u8; w * h * 4];
        for _ in 0..3 {
            pass(buf.data(), &mut tmp, w, h, radius, true);
            pass(&tmp, buf.data_mut(), w, h, radius, false);
        }
        copy_area(&buf, IRect::new(0, 0, a.w, a.h), pixmap, a.x, a.y);
    }

    fn noise(width: u32, height: u32, seed: u32) -> Pixmap {
        let mut image = Pixmap::new(width, height).unwrap();
        let mut state = seed.wrapping_mul(2_654_435_761) | 1;
        for pixel in image.pixels_mut() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, a] = state.to_le_bytes();
            *pixel = Rgba::new(r, g, b, a).premultiplied();
        }
        image
    }

    #[test]
    fn blur_matches_the_single_threaded_reference() {
        // The 400 × 300 image is large enough to blur in bands.
        for (width, height, area, radius) in [
            (400, 300, IRect::of_size(400, 300), 8),
            (400, 300, IRect::of_size(400, 300), 1),
            (400, 300, IRect::new(37, 21, 250, 190), 12),
            (400, 300, IRect::of_size(400, 300), 2100),
            (7, 5, IRect::of_size(7, 5), 3),
            (7, 5, IRect::new(-3, 2, 6, 9), 40),
            (1, 9, IRect::of_size(1, 9), 2),
        ] {
            let mut ours = noise(width, height, radius + width);
            let mut theirs = ours.clone();
            blur_area(&mut ours, area, radius);
            reference_blur(&mut theirs, area, radius);
            assert!(
                ours.data() == theirs.data(),
                "{width} x {height}, {area:?}, radius {radius}"
            );
        }
    }

    #[test]
    fn alpha_blur_matches_the_alpha_of_a_black_blur() {
        let mut image = noise(400, 300, 5);
        let mut mask: Vec<u8> = image.pixels().iter().map(|p| p.alpha()).collect();
        for p in image.pixels_mut() {
            *p = PremultipliedColorU8::from_rgba(0, 0, 0, p.alpha()).unwrap();
        }
        reference_blur(&mut image, IRect::of_size(400, 300), 8);
        blur_alpha(&mut mask, 400, 300, 8);
        let alphas: Vec<u8> = image.pixels().iter().map(|p| p.alpha()).collect();
        assert!(alphas == mask);
    }

    #[test]
    fn blur_preserves_large_radius_weights_without_unbounded_work() {
        let mut image = solid(2, 1, Rgba::BLACK).unwrap();
        set_pixel(&mut image, 1, 0, Rgba::WHITE);
        blur_area(&mut image, IRect::of_size(2, 1), u32::MAX);
        assert_eq!(pixel(&image, 0, 0), Rgba::rgb(127, 127, 127));
        assert_eq!(pixel(&image, 1, 0), Rgba::rgb(128, 128, 128));
    }

    #[test]
    fn pixelate_handles_maximum_block_size() {
        let mut image = solid(2, 2, Rgba::WHITE).unwrap();
        set_pixel(&mut image, 0, 0, Rgba::BLACK);
        pixelate_area(&mut image, IRect::of_size(2, 2), u32::MAX);
        assert_eq!(pixel(&image, 0, 0), pixel(&image, 1, 1));
        assert_eq!(pixel(&image, 0, 0), Rgba::rgb(191, 191, 191));
    }

    #[test]
    fn pixelate_averages_large_opaque_block_without_sum_overflow() {
        let side = 4_105;
        let mut image = solid(side, side, Rgba::WHITE).unwrap();
        pixelate_area(&mut image, IRect::of_size(side, side), side);
        assert_eq!(pixel(&image, 0, 0), Rgba::WHITE);
        assert_eq!(pixel(&image, side as i32 - 1, side as i32 - 1), Rgba::WHITE);
    }

    #[test]
    fn checkerboard_handles_extreme_document_origins() {
        let mut image = solid(2, 2, Rgba::TRANSPARENT).unwrap();
        checkerboard_under(&mut image, IRect::of_size(2, 2), (i32::MAX, i32::MAX));
        assert_eq!(pixel(&image, 0, 0), Rgba::WHITE);
        assert_eq!(pixel(&image, 1, 0), Rgba::rgb(0xCC, 0xCC, 0xCC));
        assert_eq!(pixel(&image, 1, 1), Rgba::WHITE);
    }

    #[test]
    fn flood_fill_replaces_nearby_colors_when_the_seed_already_matches_fill() {
        let mut image = solid(3, 1, Rgba::WHITE).unwrap();
        set_pixel(&mut image, 0, 0, Rgba::BLACK);
        set_pixel(&mut image, 1, 0, Rgba::rgb(5, 5, 5));
        assert_eq!(
            flood_fill(&mut image, 0, 0, Rgba::BLACK, 8),
            Some(IRect::new(0, 0, 2, 1))
        );
        assert_eq!(pixel(&image, 1, 0), Rgba::BLACK);
    }

    #[test]
    fn global_fill_reports_no_change_when_all_matching_pixels_already_match() {
        let mut image = solid(2, 1, Rgba::BLACK).unwrap();
        assert!(!replace_color(&mut image, 0, 0, Rgba::BLACK, 0));
    }
}

/// Scanline flood fill of the region connected to (`x`, `y`) whose colors
/// are within `tolerance` (per channel) of the seed. Returns the filled
/// area.
pub fn flood_fill(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    color: Rgba,
    tolerance: u8,
) -> Option<IRect> {
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let seed = pixmap.pixels()[(y * w + x) as usize];
    let fill = color.premultiplied();
    let close = |p: PremultipliedColorU8| {
        let t = tolerance as i32;
        (p.red() as i32 - seed.red() as i32).abs() <= t
            && (p.green() as i32 - seed.green() as i32).abs() <= t
            && (p.blue() as i32 - seed.blue() as i32).abs() <= t
            && (p.alpha() as i32 - seed.alpha() as i32).abs() <= t
    };
    let mut done = vec![false; (w * h) as usize];
    let mut stack = vec![(x, y)];
    let (mut x0, mut y0, mut x1, mut y1) = (x, y, x, y);
    let mut changed = false;
    let pixels = pixmap.pixels_mut();
    while let Some((sx, sy)) = stack.pop() {
        let row = sy * w;
        let mut l = sx;
        while l > 0 && !done[(row + l - 1) as usize] && close(pixels[(row + l - 1) as usize]) {
            l -= 1;
        }
        let mut r = sx;
        while r + 1 < w && !done[(row + r + 1) as usize] && close(pixels[(row + r + 1) as usize]) {
            r += 1;
        }
        if done[(row + sx) as usize] || !close(pixels[(row + sx) as usize]) {
            continue;
        }
        for i in l..=r {
            done[(row + i) as usize] = true;
            if pixels[(row + i) as usize] != fill {
                pixels[(row + i) as usize] = fill;
                changed = true;
            }
        }
        (x0, x1, y0, y1) = (x0.min(l), x1.max(r), y0.min(sy), y1.max(sy));
        for ny in [sy - 1, sy + 1] {
            if ny < 0 || ny >= h {
                continue;
            }
            let mut i = l;
            while i <= r {
                let at = (ny * w + i) as usize;
                if !done[at] && close(pixels[at]) {
                    stack.push((i, ny));
                    while i <= r
                        && !done[(ny * w + i) as usize]
                        && close(pixels[(ny * w + i) as usize])
                    {
                        i += 1;
                    }
                }
                i += 1;
            }
        }
    }
    changed.then_some(IRect::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// The area connected to (`x`, `y`) whose colors are within `tolerance` of
/// it, as a mask over its bounding rectangle (magic wand).
pub fn flood_mask(pixmap: &Pixmap, x: i32, y: i32, tolerance: u8) -> Option<(IRect, Vec<bool>)> {
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let px = pixmap.pixels();
    let seed = px[(y * w + x) as usize];
    let t = tolerance as i32;
    let close = |p: PremultipliedColorU8| {
        (p.red() as i32 - seed.red() as i32).abs() <= t
            && (p.green() as i32 - seed.green() as i32).abs() <= t
            && (p.blue() as i32 - seed.blue() as i32).abs() <= t
            && (p.alpha() as i32 - seed.alpha() as i32).abs() <= t
    };
    let mut done = vec![false; (w * h) as usize];
    let mut stack = vec![(x, y)];
    done[(y * w + x) as usize] = true;
    let (mut x0, mut y0, mut x1, mut y1) = (x, y, x, y);
    while let Some((cx, cy)) = stack.pop() {
        (x0, x1, y0, y1) = (x0.min(cx), x1.max(cx), y0.min(cy), y1.max(cy));
        for (nx, ny) in [(cx - 1, cy), (cx + 1, cy), (cx, cy - 1), (cx, cy + 1)] {
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let i = (ny * w + nx) as usize;
            if !done[i] && close(px[i]) {
                done[i] = true;
                stack.push((nx, ny));
            }
        }
    }
    let area = IRect::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1);
    let mask = (area.y..area.bottom())
        .flat_map(|yy| (area.x..area.right()).map(move |xx| (xx, yy)))
        .map(|(xx, yy)| done[(yy * w + xx) as usize])
        .collect();
    Some((area, mask))
}

/// Every pixel within `tolerance` of the color at (`x`, `y`), anywhere in
/// the image, as a mask over its bounding rectangle (global magic wand).
pub fn color_mask(pixmap: &Pixmap, x: i32, y: i32, tolerance: u8) -> Option<(IRect, Vec<bool>)> {
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let px = pixmap.pixels();
    let seed = px[(y * w + x) as usize];
    let t = tolerance as i32;
    let close = |p: &PremultipliedColorU8| {
        (p.red() as i32 - seed.red() as i32).abs() <= t
            && (p.green() as i32 - seed.green() as i32).abs() <= t
            && (p.blue() as i32 - seed.blue() as i32).abs() <= t
            && (p.alpha() as i32 - seed.alpha() as i32).abs() <= t
    };
    let all: Vec<bool> = px.iter().map(close).collect();
    let mut b = (w, h, -1, -1);
    for (i, on) in all.iter().enumerate() {
        if *on {
            let (xx, yy) = (i as i32 % w, i as i32 / w);
            b = (b.0.min(xx), b.1.min(yy), b.2.max(xx), b.3.max(yy));
        }
    }
    let area = IRect::new(b.0, b.1, b.2 - b.0 + 1, b.3 - b.1 + 1);
    let mask = (area.y..area.bottom())
        .flat_map(|yy| (area.x..area.right()).map(move |xx| (xx, yy)))
        .map(|(xx, yy)| all[(yy * w + xx) as usize])
        .collect();
    Some((area, mask))
}

/// Replaces every pixel within `tolerance` of the color at (`x`, `y`) with
/// `color` (global fill). Returns whether anything changed.
pub fn replace_color(pixmap: &mut Pixmap, x: i32, y: i32, color: Rgba, tolerance: u8) -> bool {
    let Some((area, mask)) = color_mask(pixmap, x, y, tolerance) else {
        return false;
    };
    let fill = color.premultiplied();
    let w = pixmap.width() as i32;
    let px = pixmap.pixels_mut();
    let mut changed = false;
    for (i, on) in mask.iter().enumerate() {
        if *on {
            let (xx, yy) = (area.x + i as i32 % area.w, area.y + i as i32 / area.w);
            let pixel = &mut px[(yy * w + xx) as usize];
            if *pixel != fill {
                *pixel = fill;
                changed = true;
            }
        }
    }
    changed
}

/// Resamples `src` to `width` x `height` with bicubic filtering.
pub fn resample(src: &Pixmap, width: u32, height: u32) -> Option<Pixmap> {
    if width == 0 || height == 0 {
        return None;
    }
    let mut out = Pixmap::new(width, height)?;
    let t = tiny_skia::Transform::from_scale(
        width as f32 / src.width() as f32,
        height as f32 / src.height() as f32,
    );
    let paint = tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bicubic,
        ..Default::default()
    };
    out.draw_pixmap(0, 0, src.as_ref(), &paint, t, None);
    Some(out)
}
