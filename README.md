<p align="center">
  <img src="assets/jiffshot.svg" width="96" height="96" alt="Jiffshot logo" />
</p>

<h1 align="center">Jiffshot</h1>

<p align="center">
  <strong>Fast screen capture, recording, and image &amp; video editing for Windows, macOS, and Linux.</strong>
</p>

<p align="center">
  <a href="https://github.com/Devolutions/jiffshot/releases/latest"><strong>Download Latest Release</strong></a>
  ·
  <a href="https://github.com/Devolutions/jiffshot/releases">All Releases</a>
  ·
  <a href="#features">Features</a>
  ·
  <a href="#keyboard-shortcuts">Shortcuts</a>
  ·
  <a href="#command-line-usage">CLI</a>
  ·
  <a href="#building-from-source">Build from Source</a>
</p>

---

**Jiffshot** is a native screen capture tool, screen recorder, and non-destructive image and video editor for Windows 10/11 and Linux. The Linux build supports opening, annotating, and exporting images and `.jsd` documents, portal-based monitor/window and desktop-selected screenshots, screen text capture, delayed, interval and daily scheduled captures, manual scrolling and panoramic capture, MP4 screen recording with pause/resume, restart/cancel and optional system sound, microphone audio and webcam overlay, video trim/middle-cut/combining/frame import/GIF and silent MP4 export, Tesseract-backed OCR, and opt-in tray operation and portal-based shortcuts. The full Windows video editor, additional global hotkeys, and some desktop integrations remain unavailable on Linux.

An experimental macOS port targets macOS 13 or later on Apple Silicon and Intel. Feature parity is still being verified; in particular, mixed-scale displays, advanced capture, media, sharing, and application shutdown are not yet fully validated. See [macOS builds](#macos-builds) for source builds and permissions.

<p align="center">
  <img src="docs/images/editor.png" alt="Jiffshot Editor annotating a screenshot" width="900" />
</p>

## Download & Installation

Prebuilt, Authenticode-signed packages for **Windows 10 and Windows 11** (`x64` and `ARM64`) are available on the [**GitHub Releases**](https://github.com/Devolutions/jiffshot/releases) page:

👉 **[Download Jiffshot from GitHub Releases](https://github.com/Devolutions/jiffshot/releases/latest)**

| Package | Architecture | Description |
|---|---|---|
| **`Devolutions.Jiffshot-windows-x64-<version>.msi`** | Windows x64 (Intel / AMD) | Standard Windows Installer. Installs to `C:\Program Files\Devolutions\Jiffshot`, adds a Start Menu shortcut, and associates `.jsd` Jiffshot Document files. |
| **`Devolutions.Jiffshot-windows-arm64-<version>.msi`** | Windows ARM64 | Standard Windows Installer for Windows on ARM devices; the installer reports an error on unsupported platforms. |
| **`Devolutions.Jiffshot-windows-x64-<version>.msix`** | Windows x64 (Intel / AMD) | Signed MSIX package. Install it to add Jiffshot to Windows; uninstall it from Installed apps. |
| **`Devolutions.Jiffshot-windows-arm64-<version>.msix`** | Windows ARM64 | Signed MSIX package for Windows on ARM devices. |
| **`Devolutions.Jiffshot-windows-x64.appinstaller`** | Windows x64 (Intel / AMD) | App Installer file for the x64 MSIX. Opening it installs the latest release and enrolls Jiffshot in automatic updates. |
| **`Devolutions.Jiffshot-windows-arm64.appinstaller`** | Windows ARM64 | App Installer file for the ARM64 MSIX, with automatic updates. |
| **`Devolutions.Jiffshot-windows-x64-<version>.zip`** | Windows x64 (Intel / AMD) | Portable archive—unzip anywhere and run `jiffshot.exe`; startup is registered per user by default. |
| **`Devolutions.Jiffshot-windows-arm64-<version>.zip`** | Windows ARM64 | Portable archive for Windows on ARM devices. |
| **`Devolutions.Jiffshot-macos-arm64-<version>.dmg`** | macOS Apple Silicon | Disk image for Macs with Apple Silicon. |
| **`Devolutions.Jiffshot-macos-x86_64-<version>.dmg`** | macOS Intel | Disk image for Intel-based Macs. |

**Automatic MSIX updates:** each MSIX embeds an App Installer feed that points at the latest GitHub release ([x64](https://github.com/Devolutions/jiffshot/releases/latest/download/Devolutions.Jiffshot-windows-x64.appinstaller), [ARM64](https://github.com/Devolutions/jiffshot/releases/latest/download/Devolutions.Jiffshot-windows-arm64.appinstaller)). Windows checks it silently on launch and periodically in the background, without blocking startup; a downloaded update may apply the next time Jiffshot starts. Jiffshot also checks for an available update while running and lets Windows apply it only when the editor is hidden, no app window is visible, and capture or video work is idle; Windows then restarts Jiffshot in the tray. Updates follow stable GitHub releases only. An MSIX installed directly self-enrolls on Windows 11; on Windows 10, which ignores the embedded feed, open the `.appinstaller` file instead. Windows settings, organization policy, and network availability affect when updates apply. The MSI does not update automatically.

**Portable ZIP updates:** the portable build updates itself from GitHub Releases, without App Installer or the Microsoft Store. With **Preferences > Updates > Check for updates automatically** on (the default), it looks for a newer stable release once a day and announces it with a notification; **Check for updates…** in the tray menu and the editor's **Help** menu checks right away. Choosing **Update and restart** downloads the architecture's portable ZIP and `SHA256SUMS.txt`, rejects the ZIP unless its SHA-256 matches and every executable in it carries a valid Authenticode signature from *Devolutions Inc*, waits until no capture or recording is running, saves the editor's work, then swaps the files in the portable folder and restarts Jiffshot. The replaced files are kept in a `.jiffshot-update` folder beside `jiffshot.exe` until the next start removes them. The portable folder must be writable; the MSI and MSIX installs never use this updater.

The macOS builds target macOS 13 or later and are experimental; feature parity and behavior across supported Macs are still being verified. Open the matching DMG and drag **Jiffshot** to **Applications**. Jiffshot requests permissions only when a feature needs them, not at startup. If access is denied, a guidance window explains why it is needed and offers **Open System Settings** for the relevant privacy pane. The DMGs are published after Developer ID signing and notarization; older releases may not include them. See [macOS builds](#macos-builds) for details and current limitations.

Alternatively, install Jiffshot on macOS with Homebrew:

```sh
brew install --cask devolutions/tap/jiffshot
```

Linux x64 and ARM64 release builds are configured to produce a portable `.tar.gz`
and Ubuntu 24.04 `.deb`, plus a separately built native Fedora 43 `.rpm` for each
architecture. See
[Building and Installing Linux Packages](#building-and-installing-linux-packages)
for their dependencies and current limitations. The Linux GUI requires X11 or
XWayland; a Wayland-only session without XWayland is not supported by the
current Rustolonia host.

> **Note for Windows "N" editions:** Video recording uses Windows Media Foundation, which is omitted from Windows "N" SKUs by default. Install Microsoft's *Media Feature Pack* in Windows Optional Features to enable MP4 recording and playback.

## Quick Start (Windows)

### Linux

1. **Launch Jiffshot:** Open Jiffshot from the application menu or run `jiffshot`.
2. **Take a capture:** Choose **Capture screen or window…** or **Desktop screenshot chooser…**, then select a source in the desktop portal. A working XDG portal and PipeWire session are required.
3. **Annotate & export:** Captures open in the editor, are saved under `Pictures/Jiffshot` by default, and are copied to the clipboard when available. Use **Export…** for a flattened image or save an editable `.jsd` document.
4. **Record or use shortcuts:** Start and stop recording with **Record screen… (start/stop)**. Optionally enable a global capture shortcut through the desktop portal. Closing the window exits unless tray operation is enabled and a tray host is available.

### Windows

1. **Launch Jiffshot:** Start **Devolutions Jiffshot** from the Start Menu (or run `jiffshot.exe` from the portable folder). Jiffshot places its icon in the Windows notification area (system tray).
2. **Take a capture:** Press **Print Screen** (`PrtScn`), or left-click the tray icon to open the **Capture Window** and choose a capture mode.
   - **Capture a window or UI element:** Move the pointer over any window and click. Roll the **mouse wheel** up or down while hovering to step between the top-level window and individual child UI controls.
   - **Capture a region:** Click and drag a rectangle. Hold `Shift` for a square, `Ctrl` for `16:9`, or `Ctrl+Shift` for `4:3`.
   - **Include an open context menu:** Open the menu, press the capture hotkey without clicking Jiffshot, then drag around it. The desktop is frozen before the selection overlay takes focus. If the shortcut itself dismisses the menu, use **Print Screen** or start a delayed capture before opening it.
   - **Capture a full monitor or desktop:** Press `F` for the current screen or `A` for all screens.
3. **Annotate & share:** By default, captures are saved to `Pictures\Jiffshot`, copied to the clipboard, and opened in the **Jiffshot Editor** where you can add arrows, callouts, numbered steps, blur, or effects, then copy (`Ctrl+Shift+C`), export (`Ctrl+E`), or share directly to other apps.
4. **Stay ready in the tray:** Closing the editor window keeps Jiffshot running quietly in the notification area so your hotkeys stay active. To quit completely, right-click the tray icon and choose **Exit**.

Signed MSI (`C:\Program Files\Devolutions\Jiffshot`) and MSIX installations run
with Windows `uiAccess="true"`, allowing global capture shortcuts and the
selection overlay to work while an administrator-level window is active
(excluding the UAC secure desktop or DRM-protected surfaces) without running
Jiffshot as administrator. Portable ZIP and unsigned local builds run without
`uiAccess` so they can launch from any folder; if a shortcut does not fire while
an administrator window has focus in a portable build, install the MSI or MSIX
package, or start a delayed capture from the Capture Window before focusing the
administrator window. In **Preferences > Hotkeys**, the first note shows the
current capture shortcut, including any fallback if the configured key is
unavailable.

If **Print Screen** opens Windows Snipping Tool instead, choose another capture
shortcut in **Preferences > Hotkeys**, or turn off **Use the Print screen key to
open screen capture** in Windows keyboard settings.

On the first full launch for each Windows user, Jiffshot enables startup at
sign-in by default, including once for existing users of older versions. It
starts in the tray without opening any windows or the Capture Widget; opening
Jiffshot restores the widget if it was previously enabled and shows any
startup warnings. Turn off **Run when Windows starts** in the tray menu or
Capture preferences to opt out. Windows can also disable or restrict startup
in **Settings > Apps > Startup** or Task Manager; a Windows-disabled MSIX
startup task must be re-enabled there. For portable and MSI installations,
the Jiffshot switch shows its registration, not whether Windows has
independently disabled it. Before uninstalling an MSI or moving or removing a
portable copy, turn the switch off for each Windows user who registered it.

The editor's **Capture** button opens the Capture window and minimizes the editor
so it is out of the way, without closing the current document.

On Windows, macOS, and Linux, screenshots and recordings automatically hide
Jiffshot's visible windows, including the editor and preferences. Windows that
were visible are restored afterward, including after cancellation or failure;
hidden and minimized windows stay that way. No preference needs to be enabled.
Capture hides suppress native window fade animations on Windows and macOS and
wait for the compositor before taking the screenshot, including when the Capture
window was just dismissed. Buffered screenshot streams discard pre-settle frames.
The `JIFFSHOT_UITEST_CAPTURE_VISIBILITY=1` UI self-test checks hiding and
restoration, including nested captures, failures, and capture-worker dispatch.
On macOS, also set `JIFFSHOT_UITEST_CAPTURE_VISIBILITY_SCREEN=1` to verify actual
screenshot pixels against a visible test window; this requires Screen Recording permission.

On Windows, the editor comes back exactly as it was after a capture or when
reopened from the tray: maximized, snapped to half the screen or a corner, or at
its own size and position; it is never maximized unless it was. The
`JIFFSHOT_UITEST_EDITOR_PLACEMENT=1` UI self-test checks this, snapping the
editor with Win+Left and Win+Right (it needs an interactive desktop).

New screenshots appear in **Recent Captures** even when **Preview in Editor** is
disabled. With that option off on Windows and macOS, an editor that is already
showing selects each new screenshot and keeps the open image's edits (if they
cannot be saved, the open image stays and the status line says so). A hidden
editor stays hidden, and scheduled or time-lapse screenshots only update Recent
Captures. Enable **Preview in Editor** to open the editor on every new screenshot.

---

## Features

The detailed feature list below describes the Windows application. The Linux build currently supports the subset described in [Building from Source](#building-from-source). On Linux, interactive launches, including capture and text-grab modes, use the same editor window as Windows and macOS (GStreamer media backend); it includes the Capture window (Image/Record tabs, cursor, delay and audio options over the desktop portal) and the opt-in tray; preferences and shortcuts are available; selecting a capture shows a frozen-screenshot overlay (dim, crosshair, magnifier, size label, F1 help; drag a region, click or F for the whole screen, freehand, multi-area, fixed-size and repeat-last modes) like Windows and macOS. Wayland cannot read the screen or place windows, so the overlay selects on a portal screenshot taken first (the desktop may flicker briefly or ask permission once), covers the screenshot's whole desktop in one fullscreen window, and cannot highlight individual windows. Set `JIFFSHOT_CLASSIC_UI=1` to use the earlier Linux-specific UI; background-only mode also uses it.

### Platform Availability

| Feature | Windows | macOS | Linux |
|---|---|---|---|
| Region / monitor capture | Yes | Yes | Yes (portal; frozen-screenshot overlay) |
| Window and UI-element detection | Yes | Yes | No (Wayland cannot enumerate windows) |
| Scrolling capture | Automatic | Automatic | Manual only |
| Window detection in the capture overlay | Yes | Yes | X11 sessions only (Wayland cannot list windows) |
| Panoramic capture | Yes | Yes | Yes |
| Open Menus | Yes | Yes | Yes (delayed capture, 5 s) |
| Step Capture | Yes | Yes | No |
| Delay, interval and daily scheduled capture | Yes | Yes | Yes |
| Screen recording (MP4, audio, webcam) | Yes | Yes | Yes (pause/resume, restart, cancel) |
| Live recording toolbar, pointer effects, Screen Draw | Yes | Yes | Partial: pause, resume, restart, cancel, stop and show/hide webcam buttons plus pause shortcut in the main window; pointer halo and click ring on X11 sessions (opt-in); **Screen draw** captures the screen and opens it with the pen selected (a snapshot, not a live overlay); no floating toolbar |
| Video trim, cut, combine, GIF export (with screen-recording, high-motion and small-file presets on Linux) | Yes | Yes | Yes, plus silent slideshows from images (no narration) |
| OCR / Grab Text | Windows OCR | Yes | Tesseract |
| Global hotkeys | Print Screen, presets | `Cmd+Shift+1/2/7` | One portal-based shortcut |
| Tray | Yes | Yes | Opt-in; needs a tray host |
| Sharing | Clipboard, file, email, Office, Paint, external program, printer | Clipboard, file, email, printer | Clipboard, file, open-with, email, printer, folder, external program |
| Drag out / drag into template zones | Yes | Drag out | Drop files into template zones; no drag out |
| `jiffshot-cli` | Full | Full | `status`, `screenshot`, `ocr`, `open`, `library`, `record`, manual `steps`, `video` |

### Flexible Screen Capture

<p align="center">
  <img src="docs/images/capture-window.png" alt="Jiffshot Capture Window" width="560" />
</p>

- **One Capture Window:** An icon switch above the round red action button picks **Select**, **Image**, or **Video**, and the button shows the matching icon. Choose a mode, then use the separate red button to select an area and choose what to create, capture an image, or record video. Each mode shows its relevant options and Send to destinations; video hides image Effects. Use **⋯** for timing, preview, and additional options. Picking Region, Window or Fullscreen in Select or Image sets both image and video; image-only modes like Scrolling keep video on its last area. Press **Enter** to run the selected mode or **Ctrl+1/2/3** to switch modes. Your last mode is remembered. Use **Edit ▸ Reset image and video options** to restore both sets of capture options. The Capture Widget and tray workflows remain available.
- **Floating Capture Widget (Windows/macOS):** Hover over the strip at the top of the screen for Image, Video, Scrolling, and Grab Text. The right-most **More** button opens a vertical menu with **Hide Capture Widget**, Open Capture Window, Open Editor, and Preferences. Hiding it is remembered after restarting Jiffshot; restore it with **Show the Capture Widget** in the tray menu.
- **Smart Selection Overlay:** Captures from an instant frozen desktop snapshot so transient UI states never move while you aim. Includes a live pixel magnifier with coordinates and `#RRGGBB` color readout, dimension labels, and on-screen help (`F1`).
- **Specialized Capture Modes:**
  - **Scrolling Capture:** Automatically scrolls and stitches vertical, horizontal, or two-axis scrolling windows and web pages.
  - **Panoramic Capture:** Pan across a scrollable area at your own pace and stitch it live.
  - **Freehand, Multi-Area & Fixed Size:** Lasso an arbitrary shape (transparent outside), select multiple distinct rectangles in one shot, or stamp a fixed-pixel rectangle. Set the fixed size and an optional exact position in the Region options (the gear beside **Area**); on Windows, **Select region on screen…** takes them from a rectangle you drag.
  - **Open Menus:** Delayed capture mode designed to grab open context menus and dropdowns.
  - **Grab Text (Windows OCR):** Select an area on screen to copy recognized text and open the text result window, without replacing the editor image or saving a capture. macOS also retains the text result window.
  - **Step Capture:** Record a numbered click-by-click guide automatically—every click captures a screenshot and places a sequential step badge at the cursor.
- **Timers, Schedules & Presets:** Delay captures by seconds, run an automatic **time-lapse** (skipping identical frames), schedule a daily capture at a set time (`HH:MM`), or save custom **Presets** with their own global hotkeys. On Windows and macOS, a delayed capture shows an on-screen countdown; press **Esc** to cancel it. Interval captures use the last area or the screen under the pointer; scheduled captures use the saved area or the screen under the pointer. They bypass the chooser and ignore the preview, clipboard, and cursor switches; the selected image share destination still applies. In Select or Image mode, the red button starts or stops automatic captures; Video mode remains independently available. The window shows active intervals and schedules and lets you stop or cancel them after changing timer modes. Changing the interval updates a running time-lapse.
- **Post-Capture Sharing:** Send captures automatically to the clipboard, the editor, a file, email, Microsoft Word, PowerPoint, Excel, OneNote, Paint, any configured external program, or a printer.

<p align="center">
  <img src="docs/images/capture-overlay.png" alt="Jiffshot Selection Overlay with window detection and magnifier" width="820" />
</p>

### Non-Destructive Image Editor & Annotations

- **Vector Annotation Tools:**
  - **Arrows & Lines:** Straight or curved paths with customizable arrowheads/caps, dashed/dotted strokes, drop shadows, and opacity.
  - **Shapes & Callouts:** Rectangles, rounded boxes, ellipses, and multi-point polygons; speech/thought callouts with one or multiple draggable tails and gradient fills.
  - **Text & Step Badges:** Rich text boxes with outlines, fills, alignment, and formatting; auto-incrementing numbered, lettered, or Roman-numeral step markers.
  - **Pen, Highlighter & Stamps:** Freehand drawing, multiply-blend highlighters, built-in icon stamps, flood fill, eraser, magic wand background removal, and eyedropper.
  - **Blur, Magnify & Spotlight:** Pixelate, Gaussian-blur, or solid-redact sensitive regions; add circular/rectangular zoom loupes; dim or blur the background outside one or more spotlight areas.
- **Movable Cursor Object:** Optionally captures the mouse pointer as a separate layer you can move, resize, or delete in the editor. If that layer cannot be saved, the image remains in the library and Jiffshot reports the problem instead of opening an incomplete edit automatically.
- **Quick Styles, Layout & Themes:** Save custom tool styles, switch Quick Style palettes, customize the toolbar order, drag the **Properties** panel's left edge to resize it (or double-click to reset), and switch between **Dark**, **Light**, and **System** themes across every Jiffshot window (plus **Omarchy** on Linux, following the active Omarchy desktop theme palette and XDG Settings portal color-scheme/accent-color). On Windows, Jiffshot's own Dark surfaces use Devolutions' DarkBlue palette.

### Smart Editing Tools

<p align="center">
  <img src="docs/images/editor-smart-tools.png" alt="Jiffshot Smart Tools: Text Replace, Smart Move, Fill, and Spotlight" width="900" />
</p>

- **Text Replace:** Drag over existing text in a bitmap screenshot to recognize it via OCR, cleanly fill the background behind it, and replace it with an editable text object in place.
- **Smart Move:** Drag around a button, card, or UI element to lift it off its background (automatically filling the hole left behind) so you can reposition it anywhere.
- **Smart Redact:** Scan the screenshot with one click to automatically detect and cover sensitive patterns such as email addresses and phone numbers with removable redaction boxes.
- **Simplify UI:** Convert dense UI text across a screenshot into clean, color-matched placeholder bars for simplified documentation graphics.
- **Cut Out & Auto-Trim:** Cut Out defaults to a rectangular image selection: drag to lift a region, then move it or use Copy/Cut. Choose Horizontal or Vertical to remove a full-width or full-height band and join the remaining halves (with a straight seam or torn edge). Auto-trim removes solid-colored margins in one click.
- **Canvas Handles:** With nothing selected and the Select, Arrow, Shape, or Line tool active, drag any edge or corner inward to crop or outward to add canvas in the selected color. Existing image transparency and annotation positions are preserved.

### Effects, Templates & Image Combining

<p align="center">
  <img src="docs/images/editor-templates-effects.png" alt="Jiffshot Templates and Effects Panel" width="900" />
</p>

- **Whole-Image Effects:** Apply Borders, Torn / Wave / Sawtooth / Faded edges, Drop Shadows, 3D Perspective & Tilt, Page Curl, Reflection, Rounded Corners, Sharpen, Blur, Monochrome, Grayscale, Sepia, Invert, Vignette, Brightness/Contrast, Hue Shift, and Capture Info watermarks.
- **Multi-Section Templates:** Build side-by-side comparisons and multi-step guides with drop zones, automatic section numbers, captions, themes (Light, Dark, Ocean, Warm), and custom footers. Drag images directly from the Recent Captures tray or File Explorer into any drop zone.
- **Combine Images:** Arrange multiple captures horizontally, vertically, or in a grid as separate image objects on a transparent canvas. Combine activates **Move** so you can immediately drag each picture independently. Save as `.jsd` to keep the objects editable; exporting an image flattens them.

### Screen Recording & Built-In Video / GIF Editor

<p align="center">
  <img src="docs/images/recording-toolbar.png" alt="Jiffshot Floating Recording Toolbar" width="680" />
</p>

- **Area, Window & Fullscreen Recording:** Record MP4 video at 15, 24, 30, or 60 FPS. Press `G` while selecting to snap to standard `1920×1080`, `1280×720`, `640×480`, or `320×240` guides, or `1`–`4` to place a rectangle of one of those sizes. For another size, turn on **Fixed region** in the Video Region options (the gear beside **Area**) and set its width and height, from 16 to 8192 pixels; the overlay then offers a rectangle of that size to place. On Windows, **Set position** records that rectangle at a saved X and Y without the overlay, and **Select region on screen…** takes the size (and, with Set position, the position) from a rectangle you drag. The video region is kept separately from the image one.
- **System Audio, Microphone & Webcam:** Record system audio ("what the computer plays"), your microphone (with an optional between-words noise gate), or both mixed together. Add a live circular or rectangular **webcam picture-in-picture** overlay in any corner. On Windows, you see yourself on screen while recording, exactly where and how the webcam will appear in the video, so you can check your framing; this preview is click-through and left out of the recording.
- **Pointer Effects & Live Screen Draw:** Highlight the cursor with a halo, show animated click rings, and draw live arrows, boxes, highlights, and freehand marks directly over the screen while recording (with configurable auto-fade).
- **Live Recording Toolbar:** Pause, resume, restart, minimize, or cancel the recording, and toggle cursor effects, webcam, microphone, system sound, and Screen Draw on the fly—all from a floating toolbar that stays invisible to the recording itself.
- **Video Editing & Animated GIF Export:** Trim the start and end, cut out unwanted middle sections, step frame-by-frame, extract any frame as a still image, save a silent copy, combine videos, record narrated slideshows from still images, or export optimized **Animated GIFs** with presets (*Screen recording*, *High motion*, *Small file*), looping, cross-fade, and dithering.
- **Select, Cut & Preview:** In the video editor, drag across the timeline to select an unwanted section, adjust its handles, then choose **Cut selection** or press **Delete**. Handles move independently of decoding; the frame preview updates when you release them. Repeat to remove multiple sections; orange markers show where the remaining clips join. **Play** previews the edited video, including its audio, without those sections. Scrub in the narrow strip above the selection track for a live background-decoded preview, or use **Mark start / Mark end** for precise selections. **Undo / Redo** restores and reapplies cuts. **Save video** (`Ctrl+S`, or `Cmd+S` on macOS) automatically creates an edited MP4 in the library, leaving the original untouched; later saves update that edited copy. **Save As** chooses another destination, and **Video ▸ Save selection as** exports just the selection. Unsaved cuts are kept in memory: save or undo them before opening another item or quitting.

<p align="center">
  <img src="docs/images/video-editor.png" alt="Jiffshot Video Editor and GIF Export" width="900" />
</p>

### Capture Library & Unified Preferences

<p align="center">
  <img src="docs/images/library.png" alt="Jiffshot Capture Library" width="900" />
</p>

- **Searchable Capture Library:** Every capture is stored in `Pictures\Jiffshot` (grouped into `YYYY-MM` folders) alongside a metadata sidecar recording the window title, application process, browser URL, dimensions, timestamp, tags, and pin status.
- **Compare captures:** Click a thumbnail once to open it in the editor. While a thumbnail in Recent Captures has focus, press Left or Right to open the adjacent capture in the displayed order.
- **Instant Filtering & Organization:** Filter by *Images*, *Videos*, *Pinned*, *Today*, *Last 7 days*, *Tagged*, specific applications (`App: ...`), websites (`Site: ...`), or tags (`Tag: ...`). Pin important items to the front, tag or rename captures in place, and select multiple items to combine them into a single image or slideshow. Renaming moves companions along with the capture and refuses to replace existing files; if a partial rename cannot be rolled back, the error identifies the files needing recovery.
- **Incremental Library Refresh:** Unchanged tiles and thumbnails are retained when a capture arrives or the editor reopens. List changes are published together, and a new capture is opened before refreshing the library.
- **Copy & Drag Out:** Right-click any capture in the Library or the Recent Captures tray and choose **Copy** to put the image (with its edits) on the clipboard; videos and multiple picked captures are copied as files. Ctrl+click captures to show the selection bar for batch Copy, Delete, Combine, or Clear. Ctrl+click a selected capture again to unselect it, or right-click any capture and choose **Clear selection** to unselect them all. Selected captures are numbered in pick order; Copy, Combine, and dragging a selected capture use that order. In Library view, Ctrl+C copies picked captures, Delete moves them to the system trash, Ctrl+A picks visible captures when search isn't focused, and Esc clears the selection. Drag captures from the tray or Library straight into other applications such as Explorer, Outlook, Teams, or a browser. On macOS, see the platform notes below.
- **Editable `.jsd` Documents & Multi-Format Export:** Edits to library captures are saved automatically as non-destructive `.jsd` companion files, so annotations stay movable and editable whenever you reopen a capture. To bound memory use when opening files, an image is limited to 160 MiB and 33.2 megapixels; `.jsd` archives are limited to 256 MiB and 33.2 megapixels total across the background and embedded images. Export flat files to **PNG**, **JPEG**, **PDF**, **BMP**, **GIF**, and **WebP**.
- **One Preferences Dialog:** Configure Capture behavior, Editor layout and theme, Library location, Share destinations, and global Hotkeys from a single grouped-card window (`Ctrl+,`).
- **Windows taskbar:** Capture and Editor share one taskbar icon by default. Enable **Preferences ▸ Editor ▸ Show Capture and Editor separately in the taskbar** to give each window its own icon.

<p align="center">
  <img src="docs/images/preferences.png" alt="Jiffshot Preferences Dialog" width="600" />
</p>

---

## Keyboard Shortcuts

### Global Hotkeys

| Windows | macOS | Action |
|---|---|---|
| `Print Screen` (`PrtScn`) | `Cmd+Shift+2` | Start an interactive capture; falls back to another shortcut if the configured key is unavailable |
| `Ctrl+Print Screen` | `Cmd+Shift+1` | Capture the full screen immediately |
| `Shift+Print Screen` | `Cmd+Shift+7` | Repeat the last region capture |
| Custom | Custom | Run a saved Capture Preset (**Preferences ▸ Hotkeys**) |

On macOS, Jiffshot leaves Apple's `Cmd+Shift+3`, `Cmd+Shift+4`, and `Cmd+Shift+5` shortcuts available.

### Selection Overlay Controls

| Input / Key | Action |
|---|---|
| **Left Click** | Capture the highlighted window or UI element under the cursor |
| **Mouse Wheel** | Walk up and down between parent windows and child UI elements |
| **Click + Drag** | Select a custom rectangular region |
| `Shift` / `Ctrl` / `Ctrl+Shift` (while dragging; use `Cmd` instead of `Ctrl` on macOS) | Lock aspect ratio to **1:1 square**, **16:9**, or **4:3** |
| **Arrow Keys** (`Shift+Arrows`) | Nudge the pointer by `1 px` (`10 px` with `Shift`) for pixel-exact edges |
| `Shift+Enter` | Start or finish a rectangular selection at the pointer using the keyboard |
| `Enter` / `Space` | Confirm the current selection |
| `F` | Capture the monitor under the cursor |
| `A` | Capture the entire multi-monitor desktop |
| `M` | Show or hide the pixel magnifier |
| `G` | Show or hide standard video resolution guides (`1080p`, `720p`, `480p`, `240p`) |
| `Backspace` | Remove the last rectangle (in Multi-Area capture mode) |
| `F1` | Show or hide the on-screen keyboard help |
| `Esc` | Cancel capture |

### Recording & Screen Draw Shortcuts

| Shortcut | Action |
|---|---|
| `Shift+F9` | Pause or resume recording |
| `Shift+F10` | Stop and save recording |
| `Shift+F8` | Toggle live **Screen Draw** mode while recording |
| `P` / `A` / `L` / `S` / `E` / `H` (in Screen Draw) | Select **Pen**, **Arrow**, **Line**, **Rectangle**, **Ellipse**, or **Highlighter** |
| `1` … `6` (in Screen Draw) | Choose drawing color |
| `Ctrl+Z` / `C` (in Screen Draw) | Undo last mark / clear all Screen Draw marks |
| `Esc` | Exit Screen Draw, or cancel the recording |

### Editor Shortcuts

On macOS, use `Cmd` in place of `Ctrl` in the following editor shortcuts.
To create an image from the clipboard, choose **New from clipboard** on the
**File** menu (`Ctrl+Shift+V`); the classic Linux editor offers it on the toolbar.
Clipboard image data opens as a new, unsaved document; copied image files open
from their original paths.
Save the current document as a `.jsd` first if its edits cannot be autosaved.

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+N` | New screen capture |
| `Ctrl+N` / `Ctrl+Shift+V` | New blank image / New image from clipboard |
| `Ctrl+O` | Open file (`.png`, `.jpg`, `.bmp`, `.gif`, `.webp`, `.mp4`, `.jsd`) |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save as (`.jsd` document) |
| `Ctrl+E` | Export flattened image (`PNG`, `JPEG`, `PDF`, `BMP`, `GIF`, `WebP`) |
| `Ctrl+Shift+C` | Copy flattened image to clipboard |
| `Ctrl+P` / `Ctrl+W` | Print / Close current capture |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste selected objects or image regions |
| `Delete` | Delete the selection; on the macOS canvas, `Backspace` and `Cmd+Backspace` also work |
| `Ctrl+A` / `Ctrl+D` / `Ctrl+Shift+I` | Select the whole image (in any tool) / Deselect / Invert selection (with nothing selected, selects every annotation) |
| `Ctrl+Shift+G` / `Ctrl+Shift+U` | Group / Ungroup selected objects |
| `Ctrl+Shift+F` / `Ctrl+Shift+B` | Bring forward / Send backward |
| `Ctrl+T` / `Ctrl+Shift+T` | Flatten selected objects / Flatten all objects into background |
| `Ctrl+1` … `Ctrl+9` | Switch between the first nine toolbar tools |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+Alt+0` | Zoom in / Zoom out / Actual size (`100%`) / Fit to window |
| `Ctrl+G` | Toggle pixel grid (when zoomed in) |
| `Ctrl+L` | Toggle full Library view |
| `Ctrl+,` | Open Preferences |
| `F1` | Show Keyboard Shortcuts dialog |

With **Select Region**, drag on the image to select a rectangular region. Use **Move**
to click or drag annotations; drag empty space to select objects in a marquee.
Shift-click toggles an annotation, and Shift-drag adds annotations to the selection.
Dragging a corner of a pasted or dropped picture (or a group holding one) keeps its
proportions; hold Shift to stretch it freely. For other annotations, Shift keeps the
proportions instead. Side handles always stretch.
The region remains unchanged until it is moved or deleted; choose its background
fill in the properties panel. **Lift Selection** offers ellipse and freehand regions.
`Ctrl+C` copies the visible, composited pixels in a region; **Copy background
only** omits annotations. Annotations remain separate and editable. Cutting a
region that overlaps annotations is blocked to protect them; select annotations
with **Move** to edit or delete them. To cut across annotations, explicitly
flatten them first with **Flatten all**. Cut removes a safe region only after
copying succeeds, and Undo restores it. `Ctrl+A` selects the whole image in any tool, so
`Ctrl+C` then copies it flattened with its annotations. Pan with the middle or right mouse
button; Alt-drag pans with other tools. With nothing selected, **Move**, Arrow,
Line, and Shape show canvas resize handles at every edge and corner. **Select Region**
leaves the image edges free for drawing a region.
Drawing tools adjust only currently selected annotations of the same type; use
**Move** to select another object. Switching to **Arrow** starts a new arrow,
even over an existing arrow, another annotation, or an image region.
In the classic Linux editor, enable **Editor properties and effects** to choose
the selection background or use **Copy background only**. For **Color**, enter
a Fill value and apply the style.

---

## Command-Line Usage

`jiffshot.exe` supports command-line arguments for launching specific capture modes, opening files, or scripting captures from a terminal. If Jiffshot is already running in the tray, launching `jiffshot.exe` a second time forwards the command to the running instance.

```powershell
# Start Jiffshot in the system tray (or open the Capture Window if already running)
jiffshot.exe

# Start hidden without opening a running instance
jiffshot.exe --background

# Open one or more image, video, or .jsd files in the editor
jiffshot.exe screenshot.png recording.mp4

# Trigger an interactive capture mode immediately
jiffshot.exe --capture        # Region, window, or screen capture
jiffshot.exe --scrolling      # Scrolling window/page capture
jiffshot.exe --panoramic      # Panoramic capture
jiffshot.exe --text           # Grab Text (OCR) capture
jiffshot.exe --record         # Video screen recording
jiffshot.exe --menu           # Delayed capture for open menus
jiffshot.exe --steps          # Step Capture (numbered click guide)
jiffshot.exe --freehand       # Freehand lasso capture
jiffshot.exe --window         # Open the Capture Window

# Scripted / headless utilities
jiffshot.exe --grab 0,0,1920,1080 out.png   # Capture a screen rectangle (X,Y,W,H) to PNG
jiffshot.exe --grab screen out.png          # Capture the monitor under the cursor to PNG
jiffshot.exe --ocr image.png                # Print recognized OCR text lines to stdout
jiffshot.exe --monitors                     # List connected monitors, bounds, and DPI scale
jiffshot.exe --list-windows                 # List detected window and child-element capture targets
jiffshot.exe --quit                         # Stop the running Jiffshot instance
```

While recording, the Capture window's main button becomes **Stop** on every tab.
Use **Show controls** beside **Recording is running** to restore the floating
recording toolbar without restarting the take. On Windows, UAC and lock-screen
desktop switches temporarily produce black video while audio continues; video
resumes automatically when the normal desktop returns.

### Automation and AI agents: `jiffshot-cli`

On Linux, `jiffshot-cli` ships alongside `jiffshot` in the `.tar.gz` (`bin/jiffshot-cli`), `.deb`, and `.rpm` (`/usr/bin/jiffshot-cli`) packages. It supports `status`, `screenshot`, `open`, `ocr --path`, `library list|search|tag|pin`, `record start|status|pause|resume|annotate|clear|mark|stop|cancel`, manual `steps start|add|status|finish|cancel`, and `video info|verify|frame|export|join|edit` (plus `run` and `call`), served by the running Jiffshot over a private per-user Unix socket in `$XDG_RUNTIME_DIR/jiffshot`. Portal-based screenshots and recordings may require desktop consent. `open PATH` loads a file into the running editor; headless image-document (`doc`) editing and window/input automation commands are not yet available on Linux. The examples below use Windows.

On macOS, the CLI starts Jiffshot in the background without activating it or showing a Dock icon. Opening the editor, Capture, or Preferences promotes the same process to the foreground.

`jiffshot-cli.exe`, installed beside `jiffshot.exe`, drives the running Jiffshot (starting it if needed) so a script or an AI agent can screenshot, record and annotate a desktop software demo without anyone clicking through it by hand. The MSIX also registers `jiffshot-cli.exe` as a Windows app execution alias. Every command prints one JSON object and returns a meaningful exit code. It can click, type, press keys, find text by OCR and controls by UI Automation, and wait for windows or text.

The CLI also supports bounded scrolling captures, live recording annotations,
webcam/audio controls, headless editable image documents (all annotation tools,
undo/redo, transforms, effects and templates), and video trimming/joining,
timed overlays and MP4/GIF exports. Scripted sequences can reuse typed results
between steps and always execute cleanup. See the
[capability coverage and boundaries](docs/cli.md#capability-review-and-boundaries)
for what is supported and what still needs an external tool.

```powershell
jiffshot-cli windows --process notepad
jiffshot-cli record start --window 0x86070A --out C:\demo\demo.mp4 --clicks
jiffshot-cli type "Hello from an agent`n" --window 0x86070A
jiffshot-cli click --window 0x86070A --element File
jiffshot-cli record stop                       # waits for the finished MP4
jiffshot-cli run demo.json                     # a whole scripted sequence
jiffshot-cli help agent                        # the guide for AI agents
```

See [docs/cli.md](docs/cli.md) for every command, the JSON output and scripted sequences.

## Where Captures & Settings Are Stored

- **Captures Library:** `Pictures\Jiffshot` on Windows, or `~/Pictures/Jiffshot` on macOS. It is configurable in **Preferences ▸ Library** or through `JIFFSHOT_LIBRARY`.
- **Settings File:** `%APPDATA%\Jiffshot\jiffshot.json` on Windows, or `~/Library/Application Support/Jiffshot/jiffshot.json` on macOS.
- **Thumbnail Cache & Logs:** `%LOCALAPPDATA%\Jiffshot` on Windows, or `~/Library/Caches/Jiffshot` on macOS.

---

## Building from Source

Jiffshot is written in Rust with its UI built on [Rustolonia](https://github.com/Devolutions/rustolonia)'s code-first API (Avalonia, with no AXAML or C# in the application). See [docs/architecture.md](docs/architecture.md) for an overview of how the crates and threads fit together.

### Repository Layout

| Path | Contents |
|---|---|
| `crates/jiffshot-capture/` | Monitors and DPI, screen grabs, window targets, clipboard, OCR, media (recording and playback), the library, settings |
| `crates/jiffshot-doc/` | Documents: annotation objects, rendering, editing and undo, effects, smart tools, `.jsd` and image files |
| `crates/jiffshot-workflow/` | The capture side: tray, hotkeys, selection overlay, recording, capture panels, post-capture workflow, command-line modes, the control server for `jiffshot-cli` |
| `crates/jiffshot-control/` | The local control protocol: JSON requests over a per-user named pipe (Windows) or Unix socket (macOS and Linux) |
| `crates/jiffshot-cli/` | `jiffshot-cli`: the command-line client for scripts and AI agents (Windows, macOS, and Linux) |
| `crates/jiffshot-web/` | The image editor in the browser: `jiffshot-doc` compiled to WebAssembly, with a static page in `www/` (see its [README](crates/jiffshot-web/README.md)) |
| `app/` | Windows and Linux application entry points, editors, platform integrations, and UI |
| `package/` | Windows MSI/MSIX packaging and Linux tar.gz, DEB, and RPM package builders |

Platform implementations are isolated in `app/src/win/` and `app/src/linux/`,
with suffix-free module names and a thin `app/src/main.rs` dispatcher. The canvas,
document engine, tracing, and library-tag helpers stay shared; the shared canvas
view remains under `app/src/ui/`. Windows capture backends live in
`crates/jiffshot-capture/src/win/`, while the crate root retains its existing
public API and shared frame, geometry, and stitching primitives. The Windows
workflow engine remains in `jiffshot-workflow`; Linux workflows live under
`app/src/linux/`.

### Compiling

Jiffshot requires **Rust 1.88+** and pins the Rustolonia `12.2.3` release
published on crates.io. Cargo downloads the matching shared host automatically for local
development; release builds use the version-matched static host. CI verifies
the upstream release `SHA256SUMS` and the host archive's version, target,
linkage and ABI manifest before staging either host.

To build a host from the exact source revision that the Cargo.lock-resolved
crates were published from (recorded in their `.cargo_vcs_info.json`) instead of
using the official prebuilt archives, use PowerShell 7.4+, .NET 10 and the
platform's native compiler (Xcode on macOS, Visual Studio C++ tools on Windows,
Clang on Linux):

```powershell
pwsh ./package/build-rustolonia.ps1 -Rid osx-arm64 -OutputDirectory target/host-archives
```

Use `osx-x64`, `win-x64`, `win-arm64`, `linux-x64` or `linux-arm64` for the
other targets. The script creates a disposable versioned checkout under `target`,
verifies the exact source revision and patched producer, and packages both shared
and static hosts with checksums, source manifests and notices. `-Source <checkout>`
must name a **disposable** checkout, not another active development session; the
script builds and patches inside it. Linux static graphics must first be built
using that revision's `rust/build-linux-static-graphics.sh` on native Ubuntu
22.04; export its output as `RUSTOLONIA_LINUX_STATIC_GRAPHICS_DIR`.

The release packages use the static Rustolonia host, so the executable needs no companion host DLLs. A regular local build uses the shared host and stages its libraries beside the executable.

Release packaging builds Jiffshot with Rustolonia's static host. To try it locally,
use a separate output directory so shared-host build artifacts are not mixed in:

```sh
cargo build --release --locked -p jiffshot --features static-host --target-dir target/static-host
```

On macOS, prefix this command with `MACOSX_DEPLOYMENT_TARGET=13.0`. Windows
uses the static C runtime configured in `.cargo/config.toml`. The resulting
executable does not need the Rustolonia, Avalonia.Native, SkiaSharp,
HarfBuzzSharp, or ANGLE companion libraries, but still uses operating-system
libraries; Linux also retains Jiffshot's GStreamer, Tesseract, and other system
dependencies. CI tests static-host release packages on all supported platforms;
the Windows ARM64 static build is compiled but not run. Omit `--features static-host`
to use the shared host for local development.

On Linux (including WSLg), build and run the image/document editor with:

```sh
cargo run --release -p jiffshot
```

The installed `jiffshot` command accepts a single image, video or `.jsd` path.
Use `jiffshot --capture`, `--capture-interactive`, `--grab-text`, `--scrolling`,
`--scrolling-horizontal`, `--panoramic`, `--interval`, `--record`, or `--ocr FILE` to start a capture action
directly; scrolling and panning are manual, `--interval` uses saved interval preferences,
`--record` starts without audio (or stops an active recording when invoked a second time), and `--ocr FILE` prints recognized OCR text lines from an image. The installed desktop
entry also offers capture, screen text, scrolling, panoramic, interval and recording actions where the desktop
supports application actions. Use `--help` for the complete Linux command-line
usage. The separate `jiffshot-cli` automation client is included alongside `jiffshot`
in Linux packages (and can be built from source with `cargo build --release -p jiffshot-cli`);
run `jiffshot-cli --help` or `jiffshot-cli status` for the commands available on Linux.

File and folder choosers use the XDG FileChooser portal when available and
fall back to the native GTK picker when it is unavailable. Other portal errors
are reported; canceling a chooser does not change the document.

The Linux editor exposes the document engine's annotation and selection tools, undo/redo, zoom, pixel grid, tool-variant cycling, and horizontal, vertical, or grid image combining. Enable **Templates** to create an editable layout with a theme, optional captions, numbers and footer. Select a zone and choose **Paste into zone** to add an image from the clipboard; use the zone controls to fit, crop, clear or swap images (Shift-click selects two zones). Drag-and-drop into template zones is not currently supported on Linux. Enable **Editor properties and effects** to edit the selected text, callout, or step label and adjust annotation colors, stroke width, font, opacity, and emphasis. Style changes also set the current tool's defaults when nothing is selected. This panel also offers **Auto trim**, **Copy recognized text**, **Smart redact**, and **Simplify UI**. Simplify flattens annotations and replaces recognized text with editable bars, and can be undone. Smart redact covers whole recognized lines containing sensitive patterns, but OCR can miss text: review the result before sharing. Redactions in `.jsd` remain removable and do not erase the underlying image; export a flattened image when the underlying content must not be included. Whole-image effects are undoable. For effects with a numeric setting, enter a value in **Effect parameter** using the indicated units and range; leave it blank for the default. Changing the selected effect clears the value. Border and color replacement use the current stroke and fill colors. **Watermark** selects an image and places it in the bottom-right corner at 35% opacity by default; **Capture info** adds available sidecar capture time, window and process metadata, or the current local time when none is available. **Spotlight & magnify** uses the selected annotation's area, or the image center when nothing is selected. It replaces the selected annotation with the effect; Undo restores it. Linux OCR and Text Replace dynamically load the system Tesseract library at runtime (`dlopen`), avoiding distro-specific `liblept`/`libtesseract` SONAME pinning; install Tesseract and English language data to enable OCR (no Tesseract/Leptonica development headers or `libclang` are required to compile):

```sh
# Ubuntu / Debian
sudo apt-get install libtesseract5 tesseract-ocr-eng

# Fedora
sudo dnf install tesseract tesseract-langpack-eng

# Arch Linux / Omarchy
sudo pacman -S --needed tesseract tesseract-data-eng

# openSUSE
sudo zypper install tesseract-ocr tesseract-ocr-traineddata-english
```

Tesseract and Leptonica are optional across all Linux distributions and packages: Jiffshot starts cleanly and all non-OCR features work without them. OCR actions report an installation hint if the library or language data is unavailable. The `.deb` and `.rpm` packages declare Tesseract as `Recommends` (installed by default unless weak dependencies are disabled) and the Arch `PKGBUILD` lists it in `optdepends`; do not create compatibility symlinks for another distribution's `liblept` SONAME.

The **Editor properties and effects** panel also provides controls to select all, clear the selection, duplicate, delete, group, ungroup, reorder, or flatten annotations. Keyboard shortcuts are `Ctrl+A` (select all), `Ctrl+D` (duplicate), `Delete`, `Ctrl+T` (flatten all), and `Ctrl+Shift+I/G/U/F/B/T` (invert selection, group, ungroup, bring forward, send backward, or flatten selected). Text fields keep their normal editing shortcuts.

**Export…** saves the flattened document as PNG, JPEG, BMP, GIF, WebP or a single-page PDF, selected by the filename extension. Saving a `.jsd` separately keeps annotations editable.

The **Capture screen or window…** action uses the XDG ScreenCast portal and PipeWire to capture one selected monitor or window after desktop permission is granted. It opens the image in the editor and saves a PNG copy under `Pictures/Jiffshot` by default. **Choose captures folder…** selects and persists a different library directory in `$XDG_CONFIG_HOME/Jiffshot/settings.json` (or `~/.config/Jiffshot/settings.json`); **Open captures folder** opens the active folder in the desktop file manager. **Record screen… (start/stop)** records the portal-selected source to H.264 MP4 in the same folder. Use **Pause/resume recording** to omit a section from the saved video, and choose a recording action again to stop, even while paused. **Restart recording** discards the current video and starts again with the same source and devices; **Cancel recording** discards it. Stop or cancel during the portal chooser closes the request without saving a video. The capture session and selected audio and webcam devices stay active while paused. Separate recording actions can add the default microphone, the default output's monitor (system sound), or both mixed together as AAC. Audio availability and access follow the active PulseAudio-compatible sound server. Select **Webcam overlay** before recording to add a camera overlay. The webcam preferences near the bottom of the scrollable controls select a V4L2 device path, a rectangular or circular overlay in any corner, and a size from 10% to 50%; choose **Save webcam preferences** before starting. Rectangles use that percentage of the recording dimensions; circles use the recording height and are capped by its width. The default is `/dev/video0` as a 25% rectangle in the bottom-right corner. The camera must expose raw video and be accessible to the user. Changing the camera during recording is not yet supported. Building these backends also requires:

```sh
sudo apt-get install pkg-config libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-pipewire gstreamer1.0-pulseaudio gstreamer1.0-plugins-bad gstreamer1.0-plugins-good gstreamer1.0-plugins-ugly gstreamer1.0-libav
```

Screen capture and recording require a working desktop portal and PipeWire session; WSLg setups that do not expose those services can run the editor but cannot exercise these capture flows.

Set **Recording frame rate** to **Source** (the default), 15, 24, 30, or 60 fps and choose **Save recording frame rate** to apply it to new recordings, including command-line and global-shortcut starts. Restarting an active recording retains the rate chosen when it started. Fixed rates may drop or duplicate frames when the source runs at a different rate; they do not increase the source's actual temporal detail.

**Desktop screenshot chooser…** (also `--capture-interactive`) uses the desktop's XDG Screenshot portal. Depending on the desktop, the chooser may offer a rectangular region, window, or full-screen selection; its available modes and permission prompts are controlled by the desktop. Cancelling saves nothing, and a missing portal is reported. Capture results are still saved and copied when enabled if the editor changed while the chooser was open, but they do not replace newer editor changes.

**Grab text…** (also `--grab-text`, the Capture window's **Text from screen**, and text presets) uses that chooser to select an area, recognizes text with English Tesseract data, and copies the result to the text clipboard without changing the editor, its undo history, or saving a Jiffshot capture. Cancelling, finding no text, or an error before copying leaves the clipboard unchanged; clipboard errors are reported. Recognition can be imperfect, so review the copied text.

For a timed screen or window capture, set **Screen capture delay (seconds)** to 1–60 and choose **Save capture delay**. After selecting a source in the portal, the countdown gives you time to open the content to capture. **Cancel delayed capture** stops the countdown without saving; if the desktop chooser is still open, close it as well. A delay of 0 captures immediately. The setting also applies to `--capture` and the global capture shortcut, but not to the desktop screenshot chooser, scrolling capture, interval capture, daily capture, or recording.

**Open menus capture… (5 s)** selects a screen or window first, then waits five seconds so you can open a context menu or dropdown before the frame is taken; it includes the cursor. Enable **Screen presets** to save named screen/window capture setups with their own delay and cursor choices. Enter a name, choose the options, and select **Save screen preset**; saving an existing name replaces it. Names are case-sensitive and limited to 128 UTF-8 bytes. Use its **Capture** button to run it, or enter its name and choose **Delete screen preset**. Set **Mode** to `screen` (default), `desktop` (desktop screenshot chooser) or `text` (grab screen text); delay and cursor apply to `screen` presets only. Running a preset still asks the desktop for a source and does not change the normal capture preferences. Scrolling, recording and other modes are not yet available as presets.

Use **Include cursor in captures** and **Include cursor in recordings**, then **Save cursor preferences**, to request the pointer independently for screen, interval and daily captures and recordings. Both default to included; actual behavior depends on the desktop portal and compositor. Scrolling and panoramic capture request a hidden cursor, and the desktop screenshot chooser controls its own cursor behavior.

For manual scrolling capture, select **Horizontal scrolling** before starting if you want to scroll right; leave it unchecked to scroll down. Choose **Scrolling capture… (start/finish)** and select a monitor or window in the portal, then scroll slowly while keeping successive views overlapping. Choose the same control again to finish or **Cancel scrolling** to discard the capture. Cursor hiding is requested from the desktop; lost overlap is reported and the last complete image is saved if the capture reaches its memory or dimension limit. Automatic scrolling is not available on Linux.

For manual two-axis capture, choose **Panoramic capture… (start/finish)** or `--panoramic` and select a monitor or window. Pan slowly in any direction while keeping successive views overlapping, then choose the same control to finish or **Cancel scrolling** to discard it. It works best with stationary toolbars and animations excluded from the selected content. Unseen parts of the output remain transparent; lost overlap and size limits are reported. Panoramic capture, scrolling capture, interval capture, and recording cannot run at the same time.

Enable **Interval options** to set an interval of at least one whole second and optionally **Skip identical frames**. Choose **Interval capture… (start/stop)** and select a screen or window once; the first image is saved immediately and subsequent images follow at the configured interval. Choose the same control to stop; if the desktop chooser is still open, close it as well. The interval and skip preference are saved on start and are also used by `--interval`. Interval captures are saved in the captures folder without opening each image in the editor or copying it to the clipboard. Stop interval capture before starting a recording or scrolling capture, and vice versa.

Enable **Daily schedule options**, enter a local time in `HH:MM`, select **Enable daily capture**, and choose **Save daily schedule**. Jiffshot must remain open at the scheduled time; it requests a screen or window from the desktop portal, which may prompt for selection and authorization each time. The image is saved to the captures folder without replacing the editor or clipboard. The schedule makes at most one attempt per local date, including across restarts and time changes; a declined or failed request, or an active capture or recording, is not retried that day. A scheduled minute skipped by a clock change or daylight-saving transition is missed. Disabling the schedule prevents future attempts but does not close an already open desktop chooser; close it to cancel that request.

Completed screenshots, scrolling captures, and panoramic captures are also copied to the image clipboard by default. To change this, toggle **Copy captures to clipboard** and choose **Save capture preferences**; a clipboard error is reported without discarding the capture. **Copy image** and **New from clipboard** also use the system image clipboard. In the classic editor, save the current document as a `.jsd` before creating an image from the clipboard if it has unsaved edits. Wayland desktops need a supported data-control protocol; when that is unavailable the clipboard backend can fall back to X11/XWayland.

The **Capture library** initially lists the eight newest screenshots and recordings; select one to open its image or import a video's first frame. **Search all**, **Images**, **Videos**, **Pinned**, and **Tagged** search the whole capture folder, including Windows-style `YYYY-MM` subfolders. Search matches filenames and any existing Jiffshot metadata (window title, app, URL, timestamp, and tags). Use `app:browser`, `site:example.com`, or `tag:planning` to match only those metadata fields, and `age:day` or `age:week` to filter by the last 24 hours or seven days of file modification time. Terms can be combined and are case-insensitive; field values match substrings, and unknown prefixes are treated as ordinary text. Enable **Organize captures**, select a capture, and use **Save tags** or **Pin / unpin** to update its sidecar. Tags are comma- or semicolon-separated; existing metadata is preserved, malformed or symbolic-link sidecars are rejected, and changes detected during an edit are reported. New sidecars include image dimensions and Windows-compatible defaults; video dimensions and capture time are left unspecified when unavailable. **Recent** returns to the recent-capture strip. Scroll the controls above the canvas to reach additional options when the window is small. The editor supports Ctrl+O to open, Ctrl+S to save a `.jsd`, and Ctrl+Z/Ctrl+Y for undo/redo. **Theme: System / Light / Dark / Omarchy** (and **Preferences > Editor > Color theme** in the shared editor) switches the app theme; **System** follows the XDG Settings portal (`org.freedesktop.appearance` `color-scheme` and `accent-color`), and **Omarchy** reads the active Omarchy theme (`colors.toml` / `light.mode`), watches for live changes, and can also be reloaded from `~/.config/omarchy/hooks/theme-set.d/` via `jiffshot-cli --no-launch theme reload`. **Combine horizontal…**, **Combine vertical…**, and **Combine as grid…** accept multiple image files and create an editable document. **Video frame (seconds) / Import frame…** imports a frame at the requested timestamp into the editor. Opening AVI, MKV, MOV, MP4, or WebM also imports its first video frame; **Play video… / Stop** starts or stops GStreamer video and audio playback, and **Pause/resume video** controls playback. Set the **Trim range (seconds)** start and end values, select a video, and choose **Trim video to MP4…** to export that interval or **Cut range out…** to remove it and join the remaining parts. **Combine videos…** joins at least two clips in case-sensitive filename order (full path breaks filename ties), scales them to the first clip's dimensions, and exports at 30 frames per second. These MP4 edits preserve the selected source audio track as AAC; when combining clips with and without audio, silent clips contribute silence. The destination must differ from every source. **Export video as GIF…** creates a looping animated GIF using the source frame timing, rounded to GIF's 10 ms resolution; very short frames may be omitted. The GIF destination must differ from the source.

With **Organize captures** enabled, **Open saved capture with…** and **Email saved capture…** ask the desktop portal to open or attach the selected library file. **Copy saved capture to folder…** copies it to a chosen folder without overwriting existing files. **Print saved image…** sends a one-page PDF of the saved image to the desktop print portal; videos cannot be printed. Enter an absolute path under **External program**, choose **Save program**, then **Send saved capture to program** to run that executable with the selected file as its only argument (no shell is involved). These actions use the selected saved file, not unsaved editor changes. To share or print edits, export a flattened image into the capture folder and select it in the library. Open-with, email, and printing require compatible desktop portals and applications.

In the same panel, **Auto-copy new captures…** chooses a folder for automatic copies of newly saved screenshots, scrolling and panoramic images, interval and daily captures, and completed recordings. This opt-in persists until **Disable auto-copy** is selected. Existing files are never overwritten, and a copy failure is reported without removing the original. The copy folder must differ from the captures folder. Interval captures copy sequentially, so a slow destination can delay subsequent captures. Auto-copy does not include screen text or unsaved editor changes; email and printing remain manual.

**Export silent MP4…** writes a video-only MP4 without modifying the source. It re-encodes the video and removes all audio tracks.

Opening images, documents, and video frames runs in the background. If the editor changes or another file is opened before loading finishes, the older result is discarded rather than replacing newer work.

Enter a **Preferred capture shortcut** (for example `CTRL+SHIFT+X`) and choose **Enable global capture shortcut…** to request a binding from the desktop's XDG GlobalShortcuts portal. Optionally select **Include global recording controls** before enabling to request pause/resume and stop/save shortcuts, with preferred keys Shift+F9 and Shift+F10. The optional **Recording start shortcut** selects silent, microphone, system, or mixed audio and requests a start/stop binding with preferred key Shift+F8. It defaults to **No start shortcut**, including for existing users. Starting a recording still requests desktop capture permission and uses the current webcam-overlay checkbox. Disable and re-enable the shortcuts to apply changed choices. Jiffshot remembers these preferences and requests the bindings again on launch; the desktop may prompt again or choose different final bindings. A failed request is reported and retried on the next launch unless disabled. Use **Disable global shortcut** to turn off automatic rebinding. Availability and activation depend on the desktop portal. Select **Include preset shortcuts** to also request `Ctrl+Alt+1` to `Ctrl+Alt+9` for your first nine saved capture presets (of any mode); the portal may assign different keys, and the shortcuts follow the preset order when shortcuts are next enabled.

Choose **Enable tray** to keep Jiffshot running after closing its window. This requires a desktop with a working StatusNotifier system tray; the setting is remembered, but a normal launch still shows the window. Click the tray icon or select **Open Jiffshot** to restore it; its menu also offers capture and quit. While recording, Jiffshot also exposes **Stop recording** and **Pause/Resume recording** in the tray menu with a recording indicator badge and tooltip, posts a persistent desktop notification with **Stop** and **Pause/Resume** actions, and automatically requests the portal stop/pause shortcuts (`Shift+F10` / `Shift+F9`) if they are not already bound. Choosing **Quit Jiffshot** while recording stops and finalizes the video before exiting; quit remains blocked while other captures are active. Enabled shortcuts and daily schedules continue while the window is hidden, subject to desktop portal permission prompts. **Disable tray** restores normal close-to-quit behavior. If the tray host is unavailable or disappears, Jiffshot keeps or restores the window and reports the problem instead of hiding without a way back.

Choose **Enable login startup** to start Jiffshot when the desktop session supports XDG autostart. At login, it starts hidden only if the tray was enabled and a tray host is available; otherwise the editor stays visible. **Disable login startup** turns it off. This writes a user-owned desktop entry and does not change unrelated startup entries. If a portable installation is moved, enable login startup again so the entry points to its new location. `jiffshot --background` uses the same safe tray-or-visible behavior.

While hidden, capture and recording results, scheduled-capture problems, and shortcut failures are sent to the desktop notification service. Interval capture notifies on completion rather than every frame. If notifications are unavailable, the result remains in the editor's status bar and the failure to notify is logged.

#### Remaining Linux parity work

- [x] Build and verify a relocatable Linux x64 tar.gz, Ubuntu DEB, and Fedora RPM; clean-install-test the native packages.
- [x] Exercise capture, recording, and chooser workflows in isolated WSL/Sway portals with virtual audio and webcam sources.
- [x] Provide opt-in tray operation with window restoration if the tray host disappears.
- [x] Support opt-in desktop login startup with safe tray fallback.
- [x] Save named screen/window presets with independent delay and cursor choices.
- [x] Daily scheduled capture, delay/cursor presets and recording pause from the shared Capture window.
- [x] Scrolling, horizontal scrolling, panoramic, interval and text capture from the Capture window.
- [x] Selection overlay on a frozen portal screenshot (region, freehand, multi-area, fixed size, repeat last); no window detection on Wayland.
- [ ] Automatic scrolling, unattended/background scheduling, and presets for other capture modes.
- [x] Webcam overlay toggle on the Record tab; pause and stop from the Capture window, tray or global shortcuts.
- [ ] Floating recording controls, live drawing and cursor effects (a toolbar on screen would be captured by the portal recording).
- [x] Open, email, copy, and print selected saved captures through desktop integrations.
- [x] Automatically copy new captures and recordings to an opt-in folder.
- [x] Adjust numeric parameters for supported image effects.
- [x] Start, stop, and pause recordings with opt-in global shortcuts.
- [ ] Other automatic sharing destinations and additional global shortcuts.
- [x] Unified Preferences window (Capture, Editor, Library, Hotkeys) in the shared UI; global shortcuts bind at startup.
- [ ] Template drag-and-drop and richer library organization.
- [ ] Verify native desktop consent and global shortcut activation, and test physical audio and camera devices.

### Linux recording dependencies

Recording requires the GStreamer elements `pipewiresrc`, `videoconvert`, `x264enc`,
`h264parse`, and `mp4mux`. Recording with audio also needs `pulsesrc`, `audiomixer`,
`audioconvert`, `audioresample`, `aacparse`, and either `voaacenc` or `fdkaacenc`.
Check an element with `gst-inspect-1.0 x264enc` (substitute its name).

Package names vary by distribution; install the packages providing any missing elements:

- **Debian/Ubuntu:** `gstreamer1.0-pipewire`, `gstreamer1.0-plugins-base`,
  `gstreamer1.0-plugins-good`, `gstreamer1.0-plugins-bad`,
  `gstreamer1.0-plugins-ugly`, and `gstreamer1.0-pulseaudio`.
- **Fedora:** `pipewire-gstreamer`, `gstreamer1-plugins-base`,
  `gstreamer1-plugins-good`, `gstreamer1-plugins-bad-free`, and
  `gstreamer1-plugins-ugly`. The latter requires RPM Fusion Free; Fedora 43
  provides `fdkaacenc` in `gstreamer1-plugins-bad-free`.
- **Arch Linux:** `gst-plugin-pipewire`, `gst-plugins-base`, `gst-plugins-good`,
  `gst-plugins-bad`, and `gst-plugins-ugly`. In particular, `x264enc` is in
  `gst-plugins-ugly`.

The full missing-element diagnostic is written to the running Jiffshot process's
standard error, even if the desktop notification truncates it. For packaged Linux
releases, see `README-linux.txt` for Fedora codec repository details.

### Browser build (WebAssembly)

A feature-limited Jiffshot runs in the browser: the image editor (annotation tools, effects, undo, PNG/JPEG/WebP/PDF and `.jsd` saving) with images from files, the clipboard or the browser's screen-sharing picker. Capture overlays, recording, the library and OCR stay desktop-only. Build and serve it with:

```powershell
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
pwsh crates/jiffshot-web/build.ps1 -Serve
```

See [crates/jiffshot-web/README.md](crates/jiffshot-web/README.md) for details.

### macOS builds

The editor and Capture window use only the native macOS menu bar, with About
Jiffshot and Settings in the Jiffshot application menu and the standard macOS
Hide and Quit actions. The Capture window uses the standard macOS title bar
without a duplicate in-window menu bar.
Editor shortcuts use Command; Windows and Linux retain their in-window menus.

On macOS 13 or later, install Rust, PowerShell 7.4 or newer, and Xcode command-line tools. The Rustolonia release includes the required macOS host and companion dylibs:

```bash
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release --locked -p jiffshot -p jiffshot-cli
pwsh -NoLogo -NoProfile -File package/macos/build.ps1 -Binary target/release/jiffshot -Output macos-package -Arch arm64
```

CI fetches both host linkages from the pinned release, verifies the release's
`SHA256SUMS`, and checks archive version, ABI metadata, RID and linkage before
building the application. Both macOS CI jobs use ARM `macos-15` runners; the Intel
target is cross-built and tested with Rosetta, not an Intel runner. This does not
replace testing on physical Intel hardware. For shared-host debugging only,
`package/macos/build-host.ps1 -Source <disposable-checkout> -Arch arm64` (or
`x86_64`) builds a host from the exact Cargo.lock-resolved release source.

Use `-Arch x86_64` on an Intel Mac. The output contains `Jiffshot.app` and a DMG; the Rustolonia host and its companion libraries are kept together in the app's `Contents/Frameworks` directory, and `jiffshot-cli` is in `Contents/MacOS`. Packaging requires both executables and rejects any selected-architecture component whose deployment target is newer than macOS 13; this check does not substitute for testing on macOS 13. By default, the output is ad-hoc signed for local testing, not notarized for distribution. For local distribution builds, pass `-Identity` with a Developer ID Application identity and `-NotaryProfile` with an existing `xcrun notarytool` keychain profile. Release CI can also prepare an app for external notarization and build its disk image after the app's ticket has been stapled.

Packaging, CI and release builds, including dry runs, require the signed staged host's native popup-gate ABI, deferred termination, and outgoing file-drag support. They also verify that the bundle discovers its own host without environment overrides and that an isolated copy, re-signed ad hoc outside the bundle, cannot fall back to an unstaged host. The host probes check that popup, termination, and drag methods reject an invalid token; the termination and drag probes also load the exact staged `libAvaloniaNative.dylib` in separate processes and call its capability exports. For local debugging only, `-AllowUncheckedHost` skips these checks and warns that the app may not start; the packager refuses to Developer ID sign or notarize unchecked bundles. `RUSTOLONIA_HOST_DIR` does not verify its contents: verify the source or a trusted archive checksum before staging a host, and keep the host and its companion libraries from the same verified build together. These probes must run on a Mac capable of executing the selected architecture. Capability checks do not prove provenance or validate tray behavior, shutdown ordering, capture-frame exclusion, or overall feature parity.

Permissions are requested only when needed: **Screen Recording** (called **Screen & System Audio Recording** on newer macOS versions) for screenshots, screen text, window titles, and screen/system-audio recording; **Accessibility** for automatic scrolling, Step Capture details, and input automation; **Camera** for webcam recording; **Microphone** for microphone recording or narration; and **Automation > Preview** for printing. Opening the editor, preferences, or tray does not request these permissions. Optional Accessibility-based snapping to controls remains available only when already authorized; ordinary screenshots do not require Accessibility.

If a required permission is denied, Jiffshot shows a persistent guidance window, even with the editor hidden. Choose **Open System Settings** to open the relevant privacy pane, enable Jiffshot, and retry the original action (or turn the recording source on again). **Not now** dismisses the guidance without enabling anything; a later denied attempt can show it again. If macOS asks you to quit and reopen Jiffshot after granting screen access, save your work before doing so. Restricted permissions may require help from an administrator. Permissions are tied to the application identity; granting them to a terminal or a separate test tool does not authorize the packaged app. Standalone command-line tools report instructions as errors rather than opening guidance windows. The experimental port still needs end-to-end testing on both architectures and macOS versions.

Camera and audio sources start in the background, so a pending permission prompt does not pause screen recording. If a source is interrupted or disconnected, the recording toolbar reports it and turns that source off; switch it on again to retry.

On macOS, system and microphone audio use their capture clocks to align with the recording timeline. Audio that arrives too late for the short reorder buffer is omitted and reported in the toolbar; synchronization with physical microphones remains to be verified.

Narrated slideshows also request microphone access in the background. On macOS, captured audio is placed against the slide timeline and trimmed at Finish; finalization does not block the editor while late samples arrive. Jiffshot warns when microphone samples are missing and fills those gaps with silence. Finish cancels a pending request; if the microphone fails during narration, Jiffshot offers to save the audio recorded so far. Physical microphone timing still needs verification.

Finder open-with requests and later launches hand files to the running editor; a second launch waits briefly for the first instance to finish starting. The per-user hand-off uses a private socket and reports failures instead of silently dropping requests.

The bundled `Contents/MacOS/jiffshot-cli` can query status, monitors, windows, Accessibility controls and the pointer; capture, scroll-capture, recognize or wait for text in a region, window, display or desktop; focus or wait for windows; send pointer, scroll and keyboard input; record and annotate video; create step guides; inspect and export videos; open files; request a graceful quit; and create, annotate, save and export headless documents. It starts Jiffshot if necessary; `--no-launch` disables that behavior. Run `jiffshot-cli help` or `status` for the supported commands and `help agent` for scripting. Screen captures, recordings, OCR, step screenshots and window titles require Screen Recording permission; focusing, enumerating controls, describing a step and sending input require Accessibility permission. Scrolling capture requires both.

Without an explicit target, CLI screenshots, scrolling captures and recordings use the primary display; OCR, `wait text` and OCR-based pointer searches use the whole desktop. Use `--screen cursor` to select the display under the pointer.

The top-level `status` includes the current recording and step-guide states. Pointer command results and guide-step positions use `{"x": ..., "y": ...}`, matching the Windows control protocol; OCR and Accessibility match centers remain two-element arrays.

On macOS, window `class` identifies its owning application. With Accessibility permission, `windows` includes minimized and other off-screen windows when their process, title and bounds identify exactly one window in both the window server and Accessibility. Each result includes `on_screen` and `minimized`; `offscreen_omitted` and `offscreen_error` report inaccessible, ambiguous or bounded-out candidates. Without Accessibility, on-screen results remain available, but off-screen candidates are reported as omitted. Targeting or waiting for an omitted window fails rather than guessing that it is absent. Focusing a minimized window restores it; `--no-activate` refuses an off-screen window instead of capturing unrelated screen content. Other Spaces and physical mixed-display behavior still need separate verification.

Use `elements --title APP` to inspect a window's controls and `click --title APP --element NAME` to click one; `move` and `scroll` also accept element names. Enumeration reports `truncated` when the result or traversal limit is reached, and `enabled` is `null` when the application does not provide that state. Editable text values and their labels are omitted. Element targeting refuses incomplete inventories or windows covered at the target point. For `click`, `move`, and `scroll`, explicit coordinates take precedence over a window selector: the selected window is not activated or checked. Use `--text` or `--element` with a window to target it instead. Positive vertical `scroll` amounts scroll down, and positive horizontal amounts scroll right. Keyboard sequences targeting a window stop if it loses focus; Core Graphics does not acknowledge whether another application accepted posted input, and interrupted multi-click or typing commands may have already delivered some events.

`capture scroll` stitches overlapping vertical frames; `--horizontal` captures to the right instead. It reports `frames`, `stopped` and `limited` when it reaches the end or a frame, time or pixel limit. Use a content-only region, fewer `--notches` or a longer `--settle-ms` if frames do not overlap. It stops if the selected window moves or is covered at the scroll point, or if pointer movement is observed, and does not restore the pointer over an observed user movement. Input already delivered before an interruption cannot be undone.

CLI recording and tray recording share one recorder. `record start` returns when the first frame is written; use a unique `--key` to make a retry idempotent. The returned output path is published only after `record stop` finalizes the MP4, or when Jiffshot exits gracefully; `record cancel` discards it. A private staging file prevents replacing an existing output, including one created while recording; a publication failure reports the recoverable staging path. A window target records its initial visible rectangle, so keep the window still. Optional microphone, system audio and webcam sources are subject to macOS permissions and device availability.

For **Open at login**, run the signed `Jiffshot.app`; macOS manages its login item and may require approval in **System Settings ▸ General ▸ Login Items & Extensions**. The tray and Preferences identify items awaiting approval. If an older experimental Jiffshot LaunchAgent is present, review and remove it before changing this setting; Jiffshot does not remove it automatically.

To exercise the login-item API without changing Jiffshot's own login setting, run `cargo test --locked -p jiffshot-workflow --no-run`, then pass the printed unit-test executable to `pwsh -File package/macos/login_selftest.ps1 -TestBinary PATH`. The fixture temporarily registers a uniquely identified, ad-hoc-signed test app and verifies its removal. A Developer ID signed app and actual login still need separate verification.

Capture from file uses a native multi-file picker for PNG, JPEG, BMP, GIF, and WebP images. Save-copy dialogs are native as well; cancellation is distinct from a panel error.

On mixed-scale displays, selection and input coordinates currently use a shared reference grid. The selection overlay and magnifier use each monitor's native pixels. Screen-under-pointer captures and recordings, selection monitor choice, fixed-size previews, video guides and arrow-key nudges use the unrounded pointer position to select the display and its native-pixel density. Overlay window and Accessibility-target hit testing also uses the unrounded pointer and retained logical bounds; freehand and other selection rectangles remain grid-rounded. Step Capture retains the original event position for display choice, control descriptions and guide markers; explicit CLI coordinates remain on the reference grid. Full-monitor, whole-desktop, window and Accessibility-target captures retain their precise logical edges even when those edges fall between grid coordinates; whole-desktop and window-targeted recordings and CLI captures retain them too. Captured cursor images and recording pointer effects use unrounded Quartz positions with the capture's retained display scale. AppKit can round window frames to whole points; selection and Screen Draw use an enclosing frame and position their content and input within it rather than stretching them to the rounded frame. Display pixel extents use AppKit's oriented backing transform when available; without it, rotated or ambiguous display modes report an error rather than guessing their dimensions. A single-display capture uses that display's native pixel density; a capture spanning displays uses the largest intersecting density on each axis and resamples lower-density portions. Screen Draw uses the recording's output dimensions for both its preview and video marks. If Jiffshot cannot resolve selection geometry or detects a display configuration change during a capture or recording, it stops that operation instead of guessing; retry after the display arrangement settles. Real rotated, fractional-origin and mixed-density display configurations still need validation.

The reference grid depends on the highest connected display density. As an interim safeguard, fixed positions and scheduled areas use absolute grid coordinates and must be reviewed in **Capture ▸ Region options** or **Capture ▸ Time delay** when their saved coordinate space cannot be matched. Fixed width and height are output pixels; scheduled area dimensions and both positions use grid pixels. Use **Select scheduled area on screen** to choose a region without entering grid coordinates. This applies the other Time delay options; cancelling the selection leaves the existing area unchanged. Legacy areas and confirmations without display UUIDs need explicit review once. A confirmation survives a restart only if the saved rectangle, display-grid geometry and ColorSync display UUIDs match; a detected display change during a session invalidates it. If macOS cannot provide a display UUID, Jiffshot warns that the confirmed area works only until it quits and must be reviewed after restarting. A scheduled capture with an unconfirmed area pauses until it is reviewed, or the area is disabled to capture the screen under the pointer; its menu-bar entry remains checked but says it is paused. If another capture is in progress when a schedule is due, Jiffshot waits up to two minutes and warns if the capture must be skipped or its settings change. Display UUIDs can collide or change, so a match still does not prove that the same physical monitors are present; this does not yet implement following a particular monitor when displays move.

On macOS, capture controls and Screen Draw wait for active captures to exclude their native windows before appearing. With a compatible Rustolonia host, toolbar and Capture Widget tooltips and menus also remain hidden until their separate native windows have been excluded. If an incompatible host cannot create the protected popups, the Capture Widget fails to open and recording is cancelled rather than showing unprotected popups. Local ad-hoc app bundles with a rebuilt host have been exercised on Apple Silicon and with Intel binaries under Rosetta; native Intel and macOS 13 remain unverified.

Popup gates are cleared when their owners unload and installed again before a reused Capture Widget is shown. Explicit quit closes the protected owners and releases the gate before the macOS UI platform is disposed; a cancelled close keeps its gate installed.

On macOS, menu-bar Exit, `--quit`, and native Quit wait for edited captures and in-flight capture processing to finish, including active recording finalization. Once quit can proceed, Jiffshot's native capture/share file panels are cancelled and new ones are suppressed until shutdown completes; saved captures remain in the library. Unsaved untitled edits, unfinished exports or narration, and save failures cancel the quit and report the problem. A recording publication error includes its recoverable staged file; if capture has already stopped, restart Jiffshot before capturing again. macOS may impose a deadline during logout or shutdown, and force quit or a crash cannot guarantee cleanup.

Closed window numbers remain excluded for captures already in progress; if macOS reuses a number, an unrelated window may be temporarily excluded until those captures finish. Popup closure is not a ScreenCaptureKit frame-drain guarantee, so the tested exclusion behavior does not prove that every buffered frame is safe on every macOS version.

On macOS, an editable pointer remains a separate object in the library, including for fixed-area, full-screen and repeat captures. It follows automatic canvas-size effects, while clipboard and share output includes it in the image. **Copy Image** in the editor preserves transparency in the PNG and TIFF clipboard formats. Clipboard write failures and unreadable image data are reported; a valid TIFF is used if a copied PNG is invalid. If the share image cannot be prepared, Jiffshot reports the error instead of sending a capture without the pointer. A flattened file share cannot replace the original capture or its companions.

On macOS, the editor uses the closest installed face in the requested family, or falls back to Helvetica Neue and then Arial Unicode MS. It reports family substitutions and differences in weight, italic/oblique style, or width in the editor status or a notification when opening documents, changing text styles, or preparing flattened output. Successful library copy and drag and Step Capture also report substitutions. Editable `.jsd` files retain the requested family and style; restart Jiffshot after installing fonts so it reloads the system font database. These notices describe the primary face, not per-character fallback or missing glyphs; complex shaping and color emoji still need verification.

On macOS, document information and the applicable document, `record.annotate`, and `steps.finish` control responses include a `font_substitutions` array. Each entry contains `requested`, `bold`, `italic`, `reason` (`family`, `style`, or `unavailable`), and `replacement`. The replacement is `null` if no usable primary or fallback face was loaded and text cannot render; otherwise it contains the selected `family`, `post_script_name`, OpenType `weight`, `style` (`normal`, `italic`, or `oblique`), and `stretch` width class (5 is normal). `doc.action` flatten also returns `flattened_font_substitutions` for the selected objects, and `doc.combine` returns `source_font_substitutions` for source documents rasterized into the result. An empty array does not guarantee glyph coverage.

On macOS, **Copy** in a library or recent-capture tile's context menu copies a single image as pixels, including its saved or current unsaved edits. A recording or a selection of multiple captures is copied as file URLs; images in a selection are flattened to private temporary PNGs and recordings remain in the library. Those temporary PNGs are kept for pasteboard consumers and may later be removed by macOS. A preparation failure leaves the existing clipboard unchanged; a copy is cancelled if another clipboard change is detected while it is being prepared.

With a compatible host, dragging a library tile offers file URLs with Copy-only semantics. Images are flattened to private PNG snapshots, including saved or current unsaved edits and editable pointers; recordings remain in the library. Dragging a selected tile includes the selected captures. Cancelled snapshots are removed after the native drag ends; copied snapshots are retained for the destination and may later be removed by macOS. Quit is refused while a drag is pending or active; retry after it finishes. A disposable external AppKit application has accepted two dragged images with simulated input on Apple Silicon and under Rosetta; a physical mouse and drops into Finder or other applications still need verification.

On macOS, **Share ▸ Add program…** selects an application bundle (`.app`) and saves it as a reusable destination; names already used by built-in destinations cannot be added. **Open with…** uses the same native application picker to choose an app for one share. Selected program removals are saved together, and a settings error leaves the previous destinations in place. If destinations change while Preferences is open, changed Share settings are rejected and must be reviewed in a reopened dialog; leaving Share unchanged preserves the newer destinations. Direct insertion into Word, Excel, PowerPoint, and OneNote is not yet available on macOS; copy and paste the capture into the destination instead. Printing uses Preview through macOS automation; if permission is denied, check **System Settings ▸ Privacy & Security ▸ Automation**. The signed print flow still needs end-to-end verification. macOS share and print exports are kept in private, per-operation temporary folders so that overlapping shares cannot replace each other's attachments; the operating system may remove these temporary files later. Folder shares choose a new name without replacing an existing file or link; if copying fails, the reported destination may contain an incomplete file.

On macOS, Preferences refuses to replace unreadable or malformed settings. If it cannot read the Share fields, it leaves the dialog open without applying changes. Editor theme, layout, export format, and library changes are saved together and remain unchanged if that save fails; Share changes are a separate save.

The capture service applies Capture window and Preferences capture changes in order and reports settings-save failures. Fixed and scheduled-area confirmations are not installed unless their settings are saved. Other capture settings, presets and hotkeys can take effect only for the current session after a failed save; a later successful settings write may persist them. Editor and Share changes are saved separately.

The Capture window's pencil toggle (**Open captures in the editor**) in the
quick-options row beside the Capture button uses the same preference as
**Preview in Editor** (enabled by default). Turn it off to save images and
deliver them to the clipboard or configured destination without opening the
editor; an editor that is already showing still selects the new image. After a
one-shot image capture from this window, Capture returns ready
for another shot, with a brief **Capture saved** confirmation pill and an
**Edit** action for that image. Interval and scheduled captures do not reopen
the Capture window after each image. On Linux, images are saved in the
configured capture directory and copied when **Send to → Clipboard** is enabled.

macOS recordings are staged in the library and published without replacing an existing recording. If publication fails, the error identifies the temporary location for recovery.

### Windows on ARM

For Windows on ARM, cross-build from x64 (requires Visual Studio's ARM64 build tools); the output is in `target/aarch64-pc-windows-msvc/release`:

```powershell
rustup target add aarch64-pc-windows-msvc
cargo build --release -p jiffshot --target aarch64-pc-windows-msvc
```

CI (`.github/workflows/ci.yml`) builds and tests Windows x64 and cross-builds Windows ARM64. Linux uses native `ubuntu-24.04` (x64) and `ubuntu-24.04-arm` (ARM64) hosted runners: each runs workspace tests, app Clippy, package-content tests, and portable smoke tests. The exhaustive Linux GUI suites are not run in CI; their scripts remain available under `app/tests` for local runs. Portable and installed-package startup smoke tests remain enabled in CI. Fedora 43 containers on each native runner separately compile and test the Fedora build and RPM. Windows artifacts include portable ZIP, MSI, and MSIX packages for both architectures (`jiffshot-win-x64`, `jiffshot-win-arm64`, and their `-msi` / `-msix` variants). Linux artifacts contain Ubuntu 24.04 tar.gz/DEB packages (`jiffshot-linux-x64`, `jiffshot-linux-arm64`) and separately compiled Fedora 43 RPMs (`jiffshot-linux-x64-rpm`, `jiffshot-linux-arm64-rpm`), with architecture/distro-specific caches. Clean Ubuntu/Fedora containers on both native architectures verify package and installed ELF architecture, checksums, dependency resolution, desktop/MIME registration, isolated graphical startup, and removal without deleting user settings. Release assembly requires all six Linux packages and verifies their builder checksums before collecting them, per-architecture Linux checksums, and `SHA256SUMS.txt`; Windows packages are signed, while Linux packages are currently unsigned.

CI uses the release's matching host archives for all six targets. Availability of
a host archive alone does not establish a successful native Jiffshot ARM64 build
or smoke test. To update Rustolonia, change both exact `=X.Y.Z` version
requirements in `Cargo.toml`'s `[workspace.dependencies]`, run
`cargo update -p rustolonia -p rustolonia-sys -p rustolonia-macros`, and commit
the manifest and lockfile together. The published crates include the projection generated
for that release; Jiffshot has no application AXAML or separate bindgen/compiler
generation step to update.

### Building and Installing Linux Packages

On native Ubuntu 24.04 x64 or ARM64, after installing the Linux build dependencies above:

```sh
cargo build --release --locked -p jiffshot -p jiffshot-cli
sudo apt-get install binutils dpkg-dev desktop-file-utils
# PowerShell 7.4 or newer (pwsh) is required: https://learn.microsoft.com/powershell/scripting/install/install-ubuntu
pwsh package/linux/build.ps1 -Format tar.gz,deb
```

With a custom Cargo target directory, pass `-BuildDir /path/to/target/release`. Outputs default to `package/out/linux`:

| Format | x64 filename | ARM64 filename | Use |
| --- | --- | --- | --- |
| Portable | `Devolutions.Jiffshot-linux-x64-0.4.0.tar.gz` | `Devolutions.Jiffshot-linux-arm64-0.4.0.tar.gz` | Extract, then run `jiffshot-0.4.0-linux-<arch>/bin/jiffshot` or `bin/jiffshot-cli` |
| Ubuntu package output | `jiffshot_0.4.0_amd64.deb` | `jiffshot_0.4.0_arm64.deb` | `sudo apt install ./<matching-architecture>.deb` |
| Fedora package output | `jiffshot-0.4.0-1.x86_64.rpm` | `jiffshot-0.4.0-1.aarch64.rpm` | `sudo dnf install ./<matching-architecture>.rpm` |

On GitHub Releases, the native Ubuntu and Fedora packages are named `Devolutions.Jiffshot-linux-<arch>-<version>.deb` and `Devolutions.Jiffshot-linux-<arch>-<version>.rpm`; the platform and architecture are explicit in every release asset filename.

The version is read from the workspace `Cargo.toml`; `-Version` or `JIFFSHOT_VERSION` can assert the expected release version. Architecture is detected from the executable's ELF64 header and must match `jiffshot-cli` and **every** bundled Rustolonia, SkiaSharp, and HarfBuzzSharp library. Invalid, unsupported, or mixed-architecture inputs are rejected before packaging. Optional `-Arch x64` or `-Arch arm64` asserts this identity; it never relabels or cross-compiles a binary. `SHA256SUMS-linux-x64.txt` or `SHA256SUMS-linux-arm64.txt` covers the formats generated by each invocation; use separate output directories for the Ubuntu and Fedora invocations, which have separate checksum manifests.

**Build the RPM natively on Fedora 43 on each architecture**, with Fedora's development dependencies listed in [the Linux packaging instructions](package/linux/README.txt):

```sh
cargo build --release --locked -p jiffshot -p jiffshot-cli
pwsh package/linux/build.ps1 -Format rpm -OutputDir package/out/linux-rpm
```

**Arch Linux / Omarchy:** Tesseract OCR is loaded dynamically at runtime (`dlopen`), so the portable release `.tar.gz` has no distro-pinned `liblept`/`libtesseract` SONAMEs and runs on Arch Linux and Arch-based distributions such as Omarchy. Install runtime dependencies with:

```sh
sudo pacman -S --needed gtk3 icu openssl fontconfig ttf-dejavu \
  gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad \
  gst-plugins-ugly gst-libav gst-plugin-pipewire \
  xdg-desktop-portal pipewire desktop-file-utils shared-mime-info hicolor-icon-theme
# Optional OCR
sudo pacman -S --needed tesseract tesseract-data-eng
```

On a stock Omarchy installation, most of these are already present and typically only `gst-plugins-ugly` is needed for H.264 recording. An AUR-ready `jiffshot-bin` template is provided in [`package/linux/PKGBUILD`](package/linux/PKGBUILD); render it with `pwsh package/linux/render-pkgbuild.ps1 -OutputPath PKGBUILD -TarballX64 <tarball>` and build/install with `makepkg -si`. CI builds and verifies this Arch package—including `ldd`, `--ocr`, GStreamer plugins, desktop/MIME registration, and removal—in an `archlinux:latest` container.

Packages inherit their build distro's glibc and base library ABI requirements (Ubuntu 24.04 builds require glibc 2.39 or newer); these builds do not claim compatibility with older distributions or other architectures.

Each format contains a relocatable launcher, `jiffshot-cli`, Jiffshot (with its three private native runtime libraries in shared-host builds, or statically linked in release builds), the SVG icon, desktop entry, `.jsd` MIME registration, and documentation. The launcher preserves file arguments and the caller's working directory, including paths containing spaces. Native packages install under `/usr` and resolve system libraries through the package manager; the portable archive still needs those libraries installed. No .NET SDK is required. Fedora may need additional RPM Fusion media codecs for recording/export; missing GStreamer elements are reported by the app. Removing a native package leaves user captures and settings untouched.

Jiffshot is dual-licensed under the MIT License or Apache License, Version 2.0, at your option. The RPM records this license expression; bundled native runtimes retain their upstream licensing terms.

### Logo Assets

`assets/jiffshot.svg` is the source for the program logo. Regenerate the Windows icon (all nine sizes) and rebuild the executable to embed it:

```powershell
cargo run --release -p jiffshot -- --write-icon assets\jiffshot.ico
cargo build --release -p jiffshot
```

To export a square PNG from the SVG, choose a size from 1 through 4096 pixels:

```powershell
cargo run --release -p jiffshot -- --write-logo 512 jiffshot-512.png
```

The notification-area artwork uses an enlarged version of the same logo. On
Windows, regenerate the Windows/macOS tray icon and the 32-pixel Linux tray
image with:

```powershell
cargo run --release -p jiffshot -- --write-tray-icon assets\jiffshot-tray.ico
cargo run --release -p jiffshot -- --write-tray-logo 32 assets\jiffshot-tray.png
```

### Building the MSI Installer

`package/` builds a per-machine MSI with [WixSharp](https://github.com/oleg-shilo/wixsharp) on its WiX 4+ stream. It installs `jiffshot.exe`, `jiffshot-cli.exe`, and any shared runtime DLLs found in the build output into `C:\Program Files\Devolutions\Jiffshot`, adds a Start menu shortcut and associates `.jsd` documents; installing a newer MSI upgrades the old one. Release MSIs use the static host and need no companion DLLs. It needs the .NET SDK (the packager is a small .NET Framework program) and WiX CLI 5.0.2 (`winget install --id WiXToolset.WiXCLI --version 5.0.2.0 --exact`) with `wix.exe` on `PATH`:

```powershell
cargo build --release -p jiffshot
dotnet build package -c Release
package/bin/Release/net472/Jiffshot.Package.exe -bin target/release -platform x64
```

The MSI lands in `package/out` as `Devolutions.Jiffshot-x64-0.4.0.msi` (with the selected architecture and version; `-out` picks another folder). Programs and Features lists it as **Devolutions Jiffshot** under publisher **Devolutions Inc.**. Each MSI checks the host OS's native `PROCESSOR_ARCHITECTURE` registry value before `LaunchConditions`: on Windows on ARM, the x64 MSI directs users to the ARM64 MSI rather than installing under emulation, and on Intel/AMD PCs Windows Installer rejects the ARM64 MSI package (with a matching ARM64 launch condition in the package). The version comes from `Cargo.toml` unless `-version` gives one. CI builds both MSIs from its builds (`jiffshot-win-x64-msi`, `jiffshot-win-arm64-msi`), and installs and uninstalls the x64 one.

### Releases & Code Signing

`ci.yml` builds and tests unsigned portable packages, MSIs, and MSIX packages for pushes to master, pull requests, and manual runs. The x64 MSIX installation test signs a temporary copy with a short-lived test certificate; the uploaded CI artifact remains unsigned. `release.yml` reuses those jobs with signing enabled: it signs the static-host portable executables before building the installers, then signs the MSI and MSIX. The x64 MSI and signed MSIX release builds are installed and uninstalled before the release can proceed.

The MSIX manifest (`package/AppxManifest.xml`) declares a `uap13:AutoUpdate` App Installer file. The MSIX job generates `Devolutions.Jiffshot-windows-<arch>.appinstaller` with `package/MsixAppInstaller.ps1`, embeds an identical copy as `Update.appinstaller`, and verifies that both match the staged identity. The feed's own URI is the `releases/latest/download` copy, so installed packages follow whichever release GitHub marks latest; its package URI names this version's `v<version>` MSIX asset. Release assembly re-verifies each feed against the renamed, signed MSIX and publishes both feeds, and the release is explicitly marked latest. Because Windows rejects updates whose publisher differs, publishing a test-signed (`github_env=test`) release also breaks automatic updates for production installs until a newer production release is published. Run `pwsh -NoProfile -File package/test-msix-appinstaller.ps1` to test feed generation and validation.

Run **Release** from GitHub Actions with a version matching `Cargo.toml` (for example, `0.4.0`, without `v`). Update and commit the workspace version before releasing a new version. Dry runs are enabled by default and upload packages as Actions artifacts without creating a tag or release. The `github_env` input selects the signing environment independently of `dry_run`: on master, `auto` (the default) and `prod` use `publish-prod`, while `test` uses `publish-test`. Other branches always use `publish-test` and only permit dry runs, even if `prod` is requested. For test signing, the workflow retrieves the `publish-test` profile root with psign and trusts it in each ephemeral runner's machine root store, falling back to the current-user root store if necessary, so Authenticode validation remains enabled. The MSIX job establishes that trust before reading the executable's publisher and requires a valid executable signature when signing is enabled. A non-dry-run dispatch with `github_env=test` publishes test-signed artifacts that are not publicly trusted. The workflow rejects non-dry-run releases from other branches, version mismatches, and existing tags.

Both modes retain the portable, MSI, MSIX, Linux, and macOS Actions artifacts plus a `release-assets` artifact containing x64/ARM64 MSIs, MSIX packages, MSIX App Installer feeds, ZIP archives, all six Linux tar.gz/DEB/RPM packages, the Apple Silicon and Intel macOS DMGs, `SHA256SUMS-linux-x64.txt`, `SHA256SUMS-linux-arm64.txt`, and the overall `SHA256SUMS.txt`. Missing Linux formats, architectures, builder checksum manifests, or mismatched hashes block assembly. After all builds, signing, and validation succeed, a non-dry-run creates `v<version>` at the dispatched commit and publishes a GitHub Release with those same files attached. Do not create the tag manually.

```powershell
# Validate with test signing without publishing (defaults to dry_run=true).
gh workflow run release.yml --ref master -f version=0.4.0 -f github_env=test
# Create the tag and release with production signing after validation.
gh workflow run release.yml --ref master -f version=0.4.0 -f dry_run=false
```

Signing uses psign and Azure Trusted Signing with the same secrets as `Devolutions/windbg-tool`: `AZURE_CLIENT_ID`, `AZURE_TENANT_ID`, `AZURE_SUBSCRIPTION_ID`, `TRUSTED_SIGNING_ENDPOINT`, `TRUSTED_SIGNING_ACCOUNT_NAME`, and `TRUSTED_SIGNING_PROFILE_NAME`. The Azure identity must allow GitHub Actions OIDC authentication for this repository's selected environment and have signing access to the profile. `TRUSTED_SIGNING_TIMESTAMP_SERVER` is an optional repository variable, defaulting to `http://timestamp.acs.microsoft.com/`. Missing signing configuration or failed signature/timestamp verification fails the build rather than uploading unsigned release artifacts.

For macOS, the release workflow supports the same secrets and shared `Devolutions/actions` signing and notarization actions as `Devolutions/UniGetUI`: `APPLE_APP_DEV_ID_APP_CERTIFICATE` (base64-encoded Developer ID Application `.p12`), `APPLE_APP_DEV_ID_APP_CERTIFICATE_PASSWORD`, and `APPLE_BOT_PASSWORD`. It also requires `DEVOLUTIONSBOT_TOKEN` with read access to `Devolutions/actions`. The shared notarization action supplies its Apple account and team defaults. The default signing identity is `Developer ID Application: Devolutions inc.`; the `APPLE_DEVELOPER_ID` repository or environment variable can override it, and an existing `APPLE_DEVELOPER_ID` secret takes precedence.

The legacy secrets `APPLE_CERTIFICATE_BASE64`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_DEVELOPER_ID`, `APPLE_ID`, `APPLE_TEAM_ID`, and `APPLE_APP_PASSWORD` remain supported. If any UniGetUI-specific Apple secret is present, that configuration takes precedence and its certificate and password must both be present; certificate and notarization credentials from the two configurations are not mixed. Ordinary CI pushes and pull requests do not use Apple signing secrets. A release dry run without Apple credentials produces ad-hoc-signed apps and unsigned DMGs; with a certificate but no notarization password it produces signed, unnotarized DMGs. A non-dry-run requires complete signing and notarization credentials before starting the macOS builds, and verifies stapled tickets on both the app and DMG for each architecture before publishing.

Local packaging and release CI retry app and DMG ticket stapling and stapled-ticket validation up to nine times (ten attempts total) when Apple's ticket service is unavailable (`stapler` exit 68), waiting 10, 20, and 40 seconds, then 60 seconds between remaining attempts (7 minutes 10 seconds of total retry delay). Other errors, including a missing or invalid ticket, fail immediately; an exhausted retry budget still fails packaging. Only `stapler staple` and `stapler validate` are retried, not the build or notarization submission.

### Testing

From the repository root:

```powershell
cargo test --release --workspace                          # capture side, documents, media, library, editor
./target/release/jiffshot.exe --selftest DIR                  # overlay logic, offscreen
./target/release/jiffshot.exe --record-selftest DIR 4         # records its own test window
```

The native OCR selection regression runs with the workspace tests on macOS. On Windows,
it is ignored by default because it requires an English-capable OCR language; run it with
`cargo test --locked -p jiffshot-workflow text_capture_recognizes_only_the_selected_area -- --ignored`.
This test uses a synthetic image and mocked clipboard and result-window callbacks; it
does not exercise live screen capture or pointer input.

Set `JIFFSHOT_UITEST_LIBRARY_LATENCY=1` with `JIFFSHOT_UITEST` pointing to a scratch
output folder and `JIFFSHOT_LIBRARY` to an empty folder inside it to check refreshes
with 120 and 600 visible tiles and delivery of a new capture. Use isolated settings
and cache directories (`JIFFSHOT_CONFIG_DIR` and `JIFFSHOT_LOCAL_DIR`); the test logs
timings and asserts that unchanged refreshes rebuild no tiles and capture delivery
creates only one.

On Windows, use the same scratch setup with `JIFFSHOT_UITEST_LIBRARY_NAVIGATION=1`
instead to check thumbnail clicks, Left/Right navigation and Ctrl+click without moving the system pointer.

The editor drives its own UI when `JIFFSHOT_UITEST=DIR` is set (with `JIFFSHOT_UITEST_IMAGE`, `JIFFSHOT_UITEST_VIDEO`, an isolated `JIFFSHOT_LIBRARY` and, to leave your settings alone, scratch `APPDATA` and `LOCALAPPDATA`), writing screenshots of every window and `ui-log.txt` to `DIR`. Set `JIFFSHOT_UITEST_CAPTURE_ONLY=1` to check just the Capture window and chooser, or `JIFFSHOT_UITEST_HUD_ONLY=1` to check the recording toolbar, including restoring hidden controls. Set `JIFFSHOT_UITEST_KEEP=1` to leave the Capture window open for inspection. To exercise library edits, set `JIFFSHOT_LIBRARY` to an existing folder inside `DIR`; otherwise those steps are skipped to protect the normal library. `cargo run -p jiffshot-doc --example synthetic -- OUT.png` writes the test image its coordinates assume.
On Windows, set `JIFFSHOT_UITEST_IDLE=1` and run `JIFFSHOT_UITEST_TASKBAR=initial`, then `restart` with the same scratch `APPDATA` and `LOCALAPPDATA`, to check live taskbar grouping and persistence. Use `lazy` with fresh scratch settings to check enabling it before Capture is created.
Set `JIFFSHOT_UITEST_CAPTURE_WORKFLOW=1` with an empty isolated library inside
`JIFFSHOT_UITEST` to check the auto-open control, editor-free image confirmation,
repeated captures, cancellation, confirmation expiry and the Edit action using
synthetic saved images, without capturing the screen or changing the clipboard.
On macOS, `JIFFSHOT_UITEST_CAPTURE_EDITOR=1` checks live capture-to-editor delivery,
same-size image replacement, and, with auto-open disabled, that a showing editor
(with or without an image open) saves its edits and selects the new capture while a
hidden editor, a background capture and unsaveable edits only update Recent Captures,
without reopening hidden windows or consuming a foreground request.
Use an empty isolated `JIFFSHOT_LIBRARY` inside `JIFFSHOT_UITEST`, plus scratch
`JIFFSHOT_CONFIG_DIR` and `JIFFSHOT_LOCAL_DIR`. It saves synthetic captures and
checks the rendered editor pixels (Screen Recording permission is required).
Set `JIFFSHOT_UITEST_CANVAS=1` to check all canvas handle cursors and view-coordinate crop and expansion at fit and zoom, without moving the system pointer.
On macOS, set `JIFFSHOT_UITEST_CANVAS_KEYS=1` to check Backspace, Cmd+Backspace, forward Delete, undo, protected selections and text editing with keyboard events sent only to the fixture application. Use isolated settings, cache and library paths.
Set `JIFFSHOT_UITEST_SELECTION=1` to check full-image and Select-region selection, Alt-drag routing, background-fill controls, rectangular Copy/Cut, clipboard failure reporting and undo without changing the system clipboard.
Set `JIFFSHOT_UITEST_NEW_FROM_CLIPBOARD=1` to check clipboard imports and unsaved-document protection with synthetic data, without changing the system clipboard.
On Linux, `dbus-run-session -- pwsh -File app/tests/linux_selection_e2e.ps1 -Binary target/release/jiffshot -RuntimeDir target/release` checks selection, clipboard shortcuts and Select-to-Arrow transitions in the classic editor, plus the shared editor's responsive toolbar and clipboard File-menu command. It requires Xvfb, xclip, xwininfo and libXtst, and uses a private X11 display and clipboard.
On Windows, `JIFFSHOT_UITEST_CAPTURE_MENUS=1` checks Capture menu hover switching, click-to-dismiss, dismissal cleanup, and DarkBlue popup backgrounds and borders without changing the system pointer. It also checks that changing to Light closes the old popup and preserves the light palette. Use the same isolated settings and library paths.
Set `JIFFSHOT_UITEST_VIDEO_EDIT=1` with a short `JIFFSHOT_UITEST_VIDEO` fixture and an empty scratch library inside `DIR` for the focused multi-cut, undo/redo, playback, automatic-save and subsequent-save checks.
On macOS, set `JIFFSHOT_UITEST_APP_NAME=1` to check the native application name and menu across editor and Capture windows. Set `JIFFSHOT_UITEST_OVERLAY=1` to run a focused synthetic selection-window lifecycle test without screen captures. Use scratch `JIFFSHOT_CONFIG_DIR` and `JIFFSHOT_LOCAL_DIR` for both.
On macOS, `JIFFSHOT_UITEST_GRAB_TEXT=1` captures a visible fixture from the real screen with programmatic selection, then checks the OCR result, private pasteboard, unchanged editor and undo/redo history, and empty scratch library. It requires Screen Recording permission, an empty library inside `JIFFSHOT_UITEST`, and isolated configuration and local-data directories. It starts the capture engine and temporarily registers capture hotkeys, but does not move the pointer or modify the system clipboard.
On Windows, `pwsh -NoProfile -File app\tests\windows_grab_text_e2e.ps1 -Binary <jiffshot.exe> -AllowDesktopInput` checks the same behavior with real screen capture, pointer input, native OCR and the system clipboard. Run it only on an isolated interactive desktop: it moves the pointer, sends mouse input, replaces the system clipboard and temporarily registers capture hotkeys. It uses scratch settings and library directories and refuses to start the capture engine if another Jiffshot instance is running.
On Windows, `cargo test -p jiffshot-workflow startup` includes a subprocess that redirects its registry access to a unique, temporary volatile key outside the real startup locations. It verifies Run-entry registration, migration, ownership and Windows approval markers without changing the user's startup settings.
On Windows, `pwsh -NoProfile -File app\tests\windows_startup_e2e_tests.ps1` checks the startup harness without launching Jiffshot or changing the registry. The separate `app\tests\windows_startup_e2e.ps1` requires an explicitly identified disposable, interactive Windows profile: it changes that profile's startup registration and launches the app. Follow the script's instructions for actual sign-in, tray, and installed-MSIX checks; running its automated checks alone does not verify those behaviors.
`JIFFSHOT_UITEST_NATIVE_MENU=1` checks the exported macOS editor, Capture window and application menus, Command shortcuts, single-dispatch clicks and shortcuts, reactive enabled states and checkmarks, and changing recent-file and share submenus. Use the same isolated settings, cache and library paths; it sends keyboard input only to the fixture application and does not capture the screen or move the pointer.
`JIFFSHOT_UITEST_PERMISSIONS=1` exercises permission guidance for synthetic screen, Accessibility, camera, microphone, and Automation denials, including duplicate failures, dismissal, retry, and a hidden editor. It does not request permissions, open System Settings, or capture the screen; use the same isolated test paths.
`JIFFSHOT_UITEST_RECENT=1` uses an empty `JIFFSHOT_LIBRARY` inside `JIFFSHOT_UITEST` to check editor and tray recent-file actions with a synthetic image whose name contains Unicode and URI-reserved characters, including malformed-URI reporting.
`JIFFSHOT_UITEST_LIBRARY=1` uses the same isolated-library requirement to check filtering, pinning, tags, multi-selection, combining, renaming with companions, collision handling, saved edits, closed items, and metadata errors using synthetic captures.
`JIFFSHOT_UITEST_CLIPBOARD=1` uses the same isolated-library requirement to check editor copy, paste, new-from-clipboard and failure reporting with synthetic data without changing the system clipboard.
`JIFFSHOT_UITEST_FONTS=1` checks font-substitution notices on opening, copy, export, flatten and text-style changes with a synthetic document; it does not send desktop input or change the system clipboard.

The macOS PowerShell application fixtures below use scratch settings and library paths. Their application environments discard inherited `JIFFSHOT_*`, `RUSTOLONIA_*`, and `DYLD_*` overrides and select the host explicitly with `-HostLibrary`.

`pwsh -File package/macos/library_copy_selftest.ps1 -Binary <jiffshot> -HostLibrary <librustolonia_host.dylib>` checks library Copy, asynchronous delivery and shutdown autosave using synthetic captures and a private pasteboard. It does not replace the system clipboard. Add `-AutosaveFailure` to check error reporting and preservation of the prior document; run that variant as a non-root user.
`pwsh -File package/macos/library_drag_selftest.ps1 -Binary <jiffshot> -HostLibrary <librustolonia_host.dylib>` checks the production tile's click and drag gestures, multi-file snapshots, cancellation, quit and owner/rebuild races using self-directed AppKit events. A separate process reads the active drag pasteboard and its two synthetic images; this mode does not move the system pointer. Add `-ExternalDrop` to use simulated input for an accepted drop into a disposable AppKit application and verify Copy completion, snapshot retention, pointer restoration and button release. Add `-SimulateReceiverFailure` to check cleanup after the receiver exits unexpectedly; `-SimulatePointerChange` also checks an intervening fixture pointer movement. `-SimulateSourceOwnerFailure` (with receiver failure), `-SimulateSourceTimeout`, and `-SimulateReceiverTimeout` exercise interrupted drag recovery. These modes require Accessibility permission and temporarily move the pointer; do not use the mouse or keyboard during them. Recovery requires the source to have stopped, waits for an active receiver to stop, and refuses to release a button before the fixture has armed its press or post input if it cannot verify the fixture's position and an owned target. It also avoids restoring the pointer while other input is active. Forced termination of the driver cannot guarantee cleanup. Both modes require a host with retained-event file dragging and the Xcode command-line tools; neither substitutes for testing a physical mouse or Finder.
`pwsh -File package/macos/control_selftest.ps1 -Binary <jiffshot> -Cli <jiffshot-cli> -HostLibrary <librustolonia_host.dylib>` exercises the supported CLI commands against a disposable app, library and configuration. Add `-ScreenCapture` to capture, record and focus synthetic windows in Jiffshot and a disposable helper, and verify their pixels, minimized and hidden window restoration, ambiguous-window rejection, recording lifecycle, shutdown finalization, library metadata, screen OCR coordinates and explicit and current-pointer Step Capture; this requires Xcode command-line tools and Screen Recording and Accessibility permissions. It does not move the pointer.
`pwsh -File package/macos/background_selftest.ps1 -BinaryDirectory <directory> -Output <new-directory>` checks quiet CLI auto-launch, foreground promotion, LaunchServices reopen and listener failures in a disposable bundle. Add `-HostDirectory <directory>` for a shared host; omit it for a statically linked host. This requires Xcode command-line tools and temporarily activates the fixture before restoring the foreground app.
`pwsh -File package/macos/input_selftest.ps1 -Binary <jiffshot> -Cli <jiffshot-cli> -HostLibrary <librustolonia_host.dylib>` exercises pointer, keyboard, OCR and Accessibility targeting against disposable AppKit windows, including cancellation and focus safety. It requires Screen Recording and Accessibility permissions, temporarily moves the pointer and attempts to restore its original position. Do not use the mouse or keyboard during this fixture. On failure it requests input-source shutdown before restoring the pointer. It refuses restoration if a fixture input source may still be active or if a button or modifier is held, and checks that the replacement control server belongs to the fixture. It attempts to stop its fixture processes and reports cleanup errors; forced termination cannot guarantee input recovery.
`pwsh -File package/macos/share_program_selftest.ps1 -Binary <jiffshot> -HostLibrary <librustolonia_host.dylib>` exercises custom application and Open With pickers, automatic image and recording sharing, folder sharing, settings failures, and Share Preferences using a disposable app and scratch settings. It requires Xcode command-line tools, Accessibility permission, and the compatible host's companions alongside it; the driver sends accessibility actions and a keyboard event only to the fixture process.
`pwsh -File package/macos/panel_shutdown_selftest.ps1 -Binary <jiffshot> -HostLibrary <librustolonia_host.dylib>` checks explicit and native Quit, including a self-directed logout-reason event, while an automatic-share panel is open. It verifies that unsaved edits veto Quit without closing the existing panel, a later panel is suppressed once shutdown proceeds, both synthetic captures remain saved, and file panels reopen after a failed quit.

Run the macOS PowerShell regression tests with PowerShell 7.4 or later and Pester 5.9.1: `pwsh -File package/macos/run-tests.ps1`.
`JIFFSHOT_UITEST_SAVED_AREAS=1` checks saved-area controls, session-only notice rows, and a scrollable Time delay flyout without capturing the screen. Add `JIFFSHOT_UITEST_SAVED_AREAS_PIXELS=1` to save a screenshot of that flyout; this requires Screen Recording permission.
Add `JIFFSHOT_UITEST_SAVED_AREAS_ENGINE=1` to exercise the real capture service, picker cancellation and monitor selection, settings persistence, schedule recovery and tray toggle. It also checks that the selection and protected Screen Draw windows cover the full display and receive input at its edges. This test needs isolated settings and library directories, Screen Recording permission, and a compatible Rustolonia host; it temporarily registers capture hotkeys but does not move the pointer.
`JIFFSHOT_UITEST_SETTINGS_HANDOFF=1` checks ordered Capture and Preferences edits, busy and cancelled-quit state refreshes, and warnings for deliberately blocked scratch settings writes. It needs isolated settings and library directories and a compatible host; it temporarily registers capture hotkeys and shows the Capture Widget, but does not move the pointer.

`JIFFSHOT_UITEST_WIDGET=1` checks the expanded floating bar and visible controls at the display's DPI, its vertical options menu and hover lifetime, the Hide action, persisted preference, repeated hiding, and restoration with an isolated tray model (no capture engine or hotkeys). Set the configuration directory inside `JIFFSHOT_UITEST`, along with the usual isolated library and local-data directories. `JIFFSHOT_UITEST_KEEP=1` leaves the expanded bar and menu available for inspecting or clicking Hide Capture Widget.
`JIFFSHOT_UITEST_STARTUP=1` runs a read-only login-item and Preferences check from a signed `Jiffshot.app`; use a scratch `HOME` as well as the isolated paths above. It saves an unrelated capture setting in the scratch configuration but does not register or unregister the login item. Set `JIFFSHOT_UITEST_STARTUP_LEGACY=1` when the scratch home contains a test legacy LaunchAgent plist to check its warning.
Add `JIFFSHOT_UITEST_STARTUP_WATCH=1` to check automatic status refresh using a newly created, unregistered legacy plist. This fixture requires `HOME` to be a sibling directory named `home` beside `JIFFSHOT_UITEST`, and removes its plist afterward.
For a live saved-area capture check, set `JIFFSHOT_SAVED_AREAS_CAPTURE_ONLY=1` and run `--scroll-selftest DIR` with an empty scratch `JIFFSHOT_LIBRARY` and isolated `JIFFSHOT_CONFIG_DIR` and `JIFFSHOT_LOCAL_DIR`. It captures its own synthetic window, checks the fixed and scheduled PNGs and metadata, and does not move the pointer.
Add `JIFFSHOT_UITEST_OVERLAY_PIXELS=1` to capture small regions of the synthetic overlay and Screen Draw preview, check their fractional placement, and verify that fractional pointer positions select adjacent magnifier pixels. This additional check requires Screen Recording permission and does not move the system pointer.
`JIFFSHOT_UITEST_GUIDES=1` checks that video guides render and follow programmatic input across synthetic monitors without moving the system pointer.
`JIFFSHOT_FROZEN_ONLY=1` runs `--scroll-selftest DIR` only through its synthetic frozen-selection fixture, checking active display sizes against AppKit backing dimensions and comparing still captures and recording streams at native, scaled, offset and fractional-edge image sizes without moving the system pointer. It checks both the existing reference-grid mappings and precise logical-point bounds, including a half-point region, an explicitly sized output, whole-desktop and fractional window selections and recordings, and a control screenshot of its synthetic window. A synthetic fractional cursor must match pixel-for-pixel in flattened captures, editable cursor objects and recording mappings. It also checks that selecting a monitor returns its native frozen image. Stills must match exactly; stream color channels may differ by up to two 8-bit values. The reason for that difference has not been verified. It requires Screen Recording permission. Whole-desktop, window and Accessibility-target captures and overlay target hit testing retain exact logical bounds; saved areas still use the density-dependent reference grid.
Set `JIFFSHOT_SCROLL_CONTROL_SELFTEST=1` and `JIFFSHOT_SCROLL_AXES=vertical` or `horizontal` when running `--scroll-selftest DIR` to check CLI scrolling limits, metadata, pointer restoration and every stitched pixel against an independent synthetic scroll view. It requires Screen Recording and Accessibility permissions and temporarily moves the pointer.
`JIFFSHOT_UITEST_EXCLUSION=1` exercises live recording, still-capture and native-window exclusion with synthetic windows, including popup opening and delayed closure. It also checks that an ordinary editor popup is capturable during recording but hidden with its editor for still captures. It requires Screen Recording permission and a Rustolonia host with native popup gating. `JIFFSHOT_TEST_LIVE_EXCLUSIONS=1` adds live filter-update checks to `--record-selftest`.
`JIFFSHOT_UITEST_TRANSPARENCY=1` checks that the capture outline, Screen Draw, countdown and repeated notifications remain transparent over a synthetic background while their visible pixels stay out of recordings. It uses the same isolated directories and Screen Recording permission; adding `JIFFSHOT_HUD_CAPTURABLE=1` checks the intentionally capturable debug mode instead.
`JIFFSHOT_UITEST_MULTISTREAM_EXCLUSION=1` checks that a gated tooltip remains hidden while a second recording is stale or cannot resolve an exclusion, then verifies its pixels are absent from both streams after recovery. It uses the same permissions and host requirements and does not move the pointer.
`JIFFSHOT_UITEST_POPUP_SHUTDOWN` accepts `widget-pending`, `widget-revealed`, `toolbar-pending`, or `toolbar-revealed`; prefix those cases with `auto-` to exercise last-window shutdown. `widget-cancelled-pending` and `widget-cancelled-revealed` check rejected gate clearing, cancelled shutdown, and safe owner reuse after a failed unload. These require a compatible host. For local host testing, `RUSTOLONIA_HOST_LIB` can point to the rebuilt host dylib, with its companion dylibs alongside it.
`JIFFSHOT_UITEST_IMAGE_SHUTDOWN=1` holds a synthetic image save in progress while requesting native Quit, then checks that the saved pixels and metadata exist before termination. Add `JIFFSHOT_UITEST_IMAGE_PUBLICATION_FAILURE=1` to deny the scratch library, check that the error cancels Quit, restore permissions, and retry; run this variant as a non-root user. `JIFFSHOT_UITEST_IMAGE_EXIT_OVERLAP_NATIVE=1` starts explicit Exit immediately before the native request; `JIFFSHOT_UITEST_DELAY_CANCEL_STATE=1` also delays the prior cancellation state while retrying. Set `JIFFSHOT_UITEST_SHUTDOWN_POST_FAILURES` to a positive count to simulate transient UI-dispatch failures; optionally set `JIFFSHOT_UITEST_SHUTDOWN_POST_TARGET` to a specific shutdown callback's logged description and `JIFFSHOT_UITEST_SHUTDOWN_POST_SKIP` to the number of matching post attempts before injecting failures. Set `JIFFSHOT_UITEST_SHUTDOWN_POST_PANIC=1` to inject panics instead of returned errors, or `JIFFSHOT_UITEST_SHUTDOWN_WORKER_PANICS` to a positive count to exercise worker recovery. With the image failure and overlapping Exit fixture, `JIFFSHOT_UITEST_EXPECT_CANCEL_DURING_POST_RETRY=1` checks that cancellation is not starved by a failing native-request post. These fixtures require an empty `JIFFSHOT_LIBRARY` inside `JIFFSHOT_UITEST` and a compatible host.
`JIFFSHOT_UITEST_RECORDING_SHUTDOWN=1` checks that native Quit saves an edited capture and finalizes an active synthetic recording before termination. Add `JIFFSHOT_UITEST_RECORDING_PUBLICATION_FAILURE=1` to deny the scratch recording destination, check that quit is cancelled and a decodable recovery file is reported, then restore permissions and retry; run this variant as a non-root user. Add `JIFFSHOT_UITEST_RECORDING_EXTERNAL_QUIT=1` instead to test `--quit` during recording. `JIFFSHOT_UITEST_ENGINE_QUIT=1` checks that external quit with untitled edits asks to save them, that Cancel keeps Jiffshot running, and then runs capture-tray Exit; use `JIFFSHOT_UITEST_ENGINE_QUIT=discard` to answer Don't Save and check that Jiffshot quits without writing to the library. These fixtures require an empty `JIFFSHOT_LIBRARY` inside `JIFFSHOT_UITEST`, Screen Recording permission, and a compatible host.
The capture panels and outlines are left out of screen captures; set `JIFFSHOT_HUD_CAPTURABLE=1` to see them in screenshots while checking them. On macOS this debugging option also disables popup protection. `JIFFSHOT_CAPTURE_DRY_RUN=1` runs the selection overlay for real but only logs the selection (nothing is saved or copied), for checking it live; `JIFFSHOT_RECORD_DRAW=1` and `JIFFSHOT_RECORD_SWITCH=1` make `--record-selftest` check Screen Draw marks and switching sound and the pointer part-way. On macOS, `JIFFSHOT_RECORD_OUTPUT_SIZE=WIDTHxHEIGHT` lets the recording self-test exercise a different output mapping, and `JIFFSHOT_RECORD_POINTER_FX=1` enables cursor highlights and click rings without requiring a webcam or moving the pointer. The pointer can be outside the fixture, so this does not verify that those effects are visible in the decoded video.

On macOS, `JIFFSHOT_RECORD_SYNTHETIC_POINTER=all` makes `--record-selftest` inject a fractional pointer, cursor image and click only into that self-test, then check the cursor, highlight and click ring in decoded recording pixels. Use `no-cursor`, `no-highlight` or `no-click` instead for negative controls. Set `JIFFSHOT_RECORD_AUDIO=none` to avoid audio permissions, and optionally set `JIFFSHOT_RECORD_OUTPUT_SIZE=WIDTHxHEIGHT` to test scaling; the output must be at least 180x120. These checks require Screen Recording permission but do not move the real pointer or validate physical mouse input. Do not combine them with `JIFFSHOT_RECORD_SWITCH`, `JIFFSHOT_RECORD_DRAW` or `JIFFSHOT_RECORD_FX`.

On macOS, `JIFFSHOT_RECORD_WORKFLOW_TEST=1` makes `--record-selftest DIR 1` exercise the production recording toolbar's restart, cancel, stop and publication-failure recovery against its own synthetic window. Run as a non-root user with `JIFFSHOT_LIBRARY=DIR/workflow-library`, `JIFFSHOT_CONFIG_DIR=DIR/workflow-config` and `JIFFSHOT_LOCAL_DIR=DIR/workflow-local`, using an empty scratch `DIR`; the library directory must not already exist. The test deliberately preserves one recoverable recording in that scratch library.

`JIFFSHOT_RECORD_SHUTDOWN_TEST=1` uses the same scratch paths to request capture-engine shutdown after a synthetic recording starts, then checks that the recording is published and decodable. This exercises the engine's quit message, not an external macOS logout or shutdown.

## License

Jiffshot is dual-licensed under the [MIT License](LICENSE-MIT) or
[Apache License, Version 2.0](LICENSE-APACHE), at your option. Bundled native
runtimes and other third-party components retain their respective licenses.
