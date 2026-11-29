# Jiffshot Web

Jiffshot's image editor running in the browser. The document engine
(`jiffshot-doc`: annotation objects, rendering, undo, effects, `.jsd` files) is
compiled to WebAssembly unchanged; `www/` is a small page around it with no
build step or JavaScript dependencies. Everything runs locally: images never
leave the page.

## What it does

- **Get an image**: open a file (PNG, JPEG, BMP, GIF, WebP or a `.jsd`
  document), drop one on the page, paste one from the clipboard, capture a
  screen, window or tab (the browser's screen-sharing picker), or start from a
  blank canvas.
- **Annotate** with the desktop tools: Select, Move, Arrow, Line, Shape (with
  polygons), Text, Callout, Step, Pen, Highlight, Blur/Pixelate/Redact,
  Magnify, Spotlight, Stamp, Fill, Crop, Cut Out, Selection, Magic Wand,
  Eraser and Eyedropper, with their variants, colors, widths, caps, dashes,
  fonts, opacity and shadows. Objects stay editable: select, move, resize,
  rotate, reorder, duplicate, delete.
- **Edit the image**: rotate, flip, resize the canvas from its edges, expand
  it to fit, flatten, and the full Effects list (borders, shadows, torn and
  wavy edges, perspective, page curl, color adjustments and more).
- **Undo and redo** every step.
- **Save** as PNG, JPEG, WebP or PDF, copy to the clipboard, or save the
  editable `.jsd` document, which the desktop app opens too.

Zoom with Ctrl+wheel or the zoom buttons; pan with the wheel, the middle
button or Space+drag. Shortcuts: Ctrl+Z/Ctrl+Y, Ctrl+A, Ctrl+D, Ctrl+C,
Ctrl+O, Ctrl+S, Delete, arrow keys (Shift for 10 px), Enter to finish a
polygon, Escape to deselect.

## What it leaves out

Anything that needs the desktop: global hotkeys, the capture overlay and
window detection, scrolling, step and scheduled capture, screen recording and
the video editor, the library, OCR and the tools built on it (Smart Move, Text
Replace, Grab Text), templates, sharing targets and system fonts. Text uses
the bundled DejaVu Sans (regular and bold) whatever family a document names.

## Building

You need the `wasm32-unknown-unknown` target and the `wasm-bindgen` CLI at the
same version as the `wasm-bindgen` crate in `Cargo.lock`:

```powershell
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

Then build into `www/pkg` and serve `www` (the page loads its module and
fonts with `fetch`, so it does not work from `file://`):

```powershell
pwsh crates/jiffshot-web/build.ps1 -Serve
```

`-Serve` uses Python's `http.server` on <http://localhost:8080>; any static
file server works. `-Debug` builds without optimizations. When Binaryen's
`wasm-opt` is on `PATH`, the release module is optimized further. CI uploads
the built `www` folder as the `jiffshot-web` artifact.

The editor's logic is tested natively with the rest of the workspace:

```powershell
cargo test -p jiffshot-web
```

## How it fits together

`src/lib.rs` exports a `WebEditor` class over `jiffshot_doc::Editor`, the same
calls the desktop canvas makes (`app/src/canvas.rs`): pointer events in
document pixels return the damaged display rectangle and flags, the page
copies that rectangle (straight-alpha RGBA) into an offscreen canvas, and
draws it zoomed with the selection overlay on top. Tool, style and selection
state cross as JSON for the properties panel.

The browser has no font directory and no `SystemTime`, so `jiffshot-doc`
takes fonts from the host (`text::register_font`) and reads the clock from
JavaScript on `wasm32-unknown-unknown`.

The DejaVu fonts in `www/fonts` are under their own license
(`www/fonts/LICENSE-DejaVu.txt`).
