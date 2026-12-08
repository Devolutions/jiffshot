//! Times the steps a capture waits on, from saving it to the editor and the
//! library showing it, with the public APIs those steps use.
//!
//! ```text
//! cargo run --release -p jiffshot-capture --example latency_bench -- [IMAGE.png] [ROUNDS]
//! ```
//!
//! Without an image it grabs the whole desktop once. Pass the same PNG to
//! compare two builds. Everything it writes goes to a temporary folder.

#[cfg(not(windows))]
fn main() {
    eprintln!("latency_bench runs on Windows");
}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    bench::run()
}

#[cfg(windows)]
mod bench {
    use jiffshot_capture::library::{CaptureKind, CaptureMeta, Library};
    use jiffshot_capture::{clipboard, config, Frame, Rect};
    use jiffshot_doc::{io, raster};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// Library entries for the refresh timings (the editor lists 2,000).
    const ENTRIES: usize = 2000;

    fn time<T>(name: &str, rounds: usize, mut f: impl FnMut() -> T) -> Duration {
        // One warm-up round: first-use allocations and file caches.
        drop(f());
        let mut samples: Vec<Duration> = (0..rounds)
            .map(|_| {
                let started = Instant::now();
                drop(std::hint::black_box(f()));
                started.elapsed()
            })
            .collect();
        samples.sort();
        let median = samples[samples.len() / 2];
        println!(
            "{name:<44} median {:>8.2} ms   min {:>8.2} ms",
            median.as_secs_f64() * 1000.0,
            samples[0].as_secs_f64() * 1000.0
        );
        median
    }

    fn meta(frame: &Frame) -> CaptureMeta {
        CaptureMeta {
            kind: CaptureKind::Region,
            rect: Rect::new(0, 0, frame.width as i32, frame.height as i32),
            width: frame.width,
            height: frame.height,
            captured_at: jiffshot_capture::library::timestamp(),
            window_title: Some("Benchmark window".into()),
            process: Some("bench.exe".into()),
            cursor_included: false,
            url: None,
            tags: Vec::new(),
            pinned: false,
        }
    }

    /// A library of `ENTRIES` small captures across 24 month folders.
    fn synthetic_library(root: &Path) -> std::io::Result<()> {
        let tiny = Frame::new(4, 4);
        let png = tiny.encode_png_vec()?;
        let json = serde_json::to_vec_pretty(&meta(&tiny)).map_err(std::io::Error::other)?;
        for i in 0..ENTRIES {
            let folder = root.join(format!("2025-{:02}", i % 24 + 1));
            std::fs::create_dir_all(&folder)?;
            let stem = folder.join(format!("Capture {i:05}"));
            std::fs::write(stem.with_extension("png"), &png)?;
            std::fs::write(stem.with_extension("json"), &json)?;
        }
        Ok(())
    }

    /// The image twice as wide and tall (a 4K-class screen from a smaller one).
    fn tiled(frame: &Frame) -> Frame {
        let mut out = Frame::new(frame.width * 2, frame.height * 2);
        for y in 0..out.height as usize {
            let source = &frame.pixels[(y % frame.height as usize) * frame.stride()..][..frame.stride()];
            let row = &mut out.pixels[y * 2 * frame.stride()..][..2 * frame.stride()];
            row[..frame.stride()].copy_from_slice(source);
            row[frame.stride()..].copy_from_slice(source);
        }
        out
    }

    pub fn run() -> std::io::Result<()> {
        jiffshot_capture::screen::enable_per_monitor_dpi();
        let mut args = std::env::args().skip(1);
        let image = args.next().filter(|a| !a.is_empty() && a != "-");
        let rounds: usize = args.next().and_then(|r| r.parse().ok()).unwrap_or(9);
        let mut frame = match &image {
            Some(path) if Path::new(path).exists() => Frame::load_png(Path::new(path))?,
            _ => {
                let grab =
                    jiffshot_capture::screen::grab(jiffshot_capture::screen::virtual_screen())?;
                // A missing image path keeps this grab for the next build.
                if let Some(path) = &image {
                    grab.save_png(Path::new(path))?;
                }
                grab
            }
        };
        if std::env::var_os("LATENCY_BENCH_TILE").is_some() {
            frame = tiled(&frame);
        }
        let scratch = tempfile::tempdir()?;
        // Settings and caches stay out of the user's own.
        std::env::set_var("JIFFSHOT_CONFIG_DIR", scratch.path().join("config"));
        std::env::set_var("JIFFSHOT_LOCAL_DIR", scratch.path().join("local"));
        std::fs::create_dir_all(scratch.path().join("config"))?;
        std::fs::write(
            scratch.path().join("config").join(config::FILE),
            br#"{"theme":"Dark","capture":{"open_in_editor":true},"editor":{"recent":[]}}"#,
        )?;
        println!(
            "image {} x {} ({}), {rounds} rounds",
            frame.width,
            frame.height,
            image.as_deref().unwrap_or("desktop grab")
        );

        // Capture → saved.
        time("encode the capture PNG", rounds, || frame.encode_png_vec().unwrap());
        let saves = scratch.path().join("saves");
        let library = Library::new(saves.clone());
        let meta = meta(&frame);
        let mut saved: Vec<PathBuf> = Vec::new();
        time("save to the library (PNG + sidecar)", rounds, || {
            saved.push(library.save(&frame, &meta).unwrap());
        });
        let path = saved.pop().expect("a saved capture");

        // Saved → clipboard.
        time("prepare the clipboard (DIB + PNG)", rounds, || {
            clipboard::payload(&frame).unwrap()
        });

        time("prepare the clipboard after a save", rounds, || {
            clipboard::payload_reusing_png(&frame).unwrap()
        });

        // Saved → editor.
        time("decode the saved capture (editor open)", rounds, || {
            io::load_image(&path).unwrap()
        });

        // What the capture side hands over instead (the copy is the
        // worst case: the real hand-off moves the image).
        let decoded = io::load_image(&path).unwrap();
        time("open the capture handed off in memory", rounds, || {
            io::hand_off_image(&path, decoded.clone());
            io::open(&path).unwrap()
        });

        time("  of which copying the image", rounds, || decoded.clone());

        // Switching away from an edited capture saves its edits.
        let doc = jiffshot_doc::Document::new(io::load_image(&path).unwrap());
        time("save the capture's edits (.jsd)", rounds, || {
            io::document_bytes(&doc).unwrap()
        });

        time("render the edited capture's thumbnail", rounds, || {
            let image = doc.flatten();
            let h = 120.min(image.height());
            let w = ((image.width() as f32 * h as f32 / image.height() as f32).round() as u32)
                .clamp(1, 400);
            let small = raster::resample(&image, w, h).unwrap();
            io::encode(&small, io::Format::Png, 0).unwrap()
        });

        // Capture effects (Settings → Capture → Effects, or the editor's
        // Effects menu) on the whole image.
        let image = io::load_image(&path).unwrap();
        for name in ["Shadow", "Torn bottom", "Wave edge", "Perspective", "Blur image"] {
            let effect = jiffshot_doc::effects::by_name(name, jiffshot_doc::Rgba::BLACK).unwrap();
            time(&format!("apply the {name} effect"), rounds.min(5), || {
                let mut doc = jiffshot_doc::Document::new(image.clone());
                jiffshot_doc::effects::apply(&mut doc, effect.clone())
            });
        }

        // Saved → library tile.
        let thumbnail = |path: &Path| {
            let image = io::load_image(path).unwrap();
            let h = 120.min(image.height());
            let w = ((image.width() as f32 * h as f32 / image.height() as f32).round() as u32)
                .clamp(1, 400);
            let small = raster::resample(&image, w, h).unwrap();
            io::encode(&small, io::Format::Png, 0).unwrap()
        };
        time("make the capture's thumbnail", rounds, || thumbnail(&path));
        // A library opened with eight thumbnails missing (as after a
        // cleared cache), made one at a time and four at a time.
        let missing: Vec<PathBuf> = saved.iter().take(8).cloned().collect();
        time("make 8 thumbnails, one at a time", rounds.min(5), || {
            missing.iter().map(|p| thumbnail(p)).collect::<Vec<_>>()
        });
        time("make 8 thumbnails, four at a time", rounds.min(5), || {
            let next = std::sync::atomic::AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        while let Some(p) =
                            missing.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                        {
                            thumbnail(p);
                        }
                    });
                }
            });
        });

        // Custom stamps, decoded each time the editor shows.
        let stamps = scratch.path().join("stamps");
        std::fs::create_dir_all(&stamps)?;
        let stamp = frame.crop(Rect::new(0, 0, 512, 512)).expect("a 512 px corner");
        for i in 0..12 {
            stamp.save_png(&stamps.join(format!("stamp {i}.png")))?;
        }
        time("decode 12 custom stamps (512 px)", rounds, || {
            std::fs::read_dir(&stamps)
                .unwrap()
                .flatten()
                .map(|e| io::load_image(&e.path()).unwrap())
                .collect::<Vec<_>>()
        });

        // Library refresh.
        let root = scratch.path().join("library");
        synthetic_library(&root)?;
        let big = Library::new(root);
        let recent = big.recent(ENTRIES);
        assert_eq!(recent.len(), ENTRIES);
        time("list 2,000 library entries", rounds, || big.recent(ENTRIES));
        time("read 2,000 sidecars and dates", rounds, || {
            recent
                .iter()
                .map(|p| {
                    let meta = jiffshot_capture::library::read_meta(p);
                    let modified = std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    (meta, modified)
                })
                .count()
        });

        time("read 2,000 sidecars (library view)", rounds, || {
            let listed = big.recent_with_times(ENTRIES);
            let paths: Vec<PathBuf> = listed.iter().map(|(p, _)| p.clone()).collect();
            jiffshot_capture::library::read_metas(&paths).len()
        });

        // Settings reads on every capture and editor action.
        time("read the library folder setting x100", rounds, || {
            (0..100).map(|_| config::library_root()).collect::<Vec<_>>()
        });
        let editor = serde_json::json!({ "recent": [], "library_view": { "search": "abc" } });
        time("save the editor settings", rounds, || {
            config::set_section("editor", editor.clone())
        });
        Ok(())
    }
}
