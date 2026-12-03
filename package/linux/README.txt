Jiffshot for Linux x64 and ARM64
===============================

The packages use Rustolonia's static host and do not bundle companion
Rustolonia, SkiaSharp, or HarfBuzzSharp libraries. They do not bundle system
libraries or codecs. No .NET SDK is required to run the application.

The release tar.gz and Debian package are built on Ubuntu 24.04 (glibc 2.39)
and target Ubuntu 24.04 and newer glibc-compatible distributions. The RPM is
built natively on Fedora 43 and targets Fedora 43. Tesseract OCR is loaded
dynamically at runtime (dlopen) rather than linked to distro-specific
liblept/libleptonica/libtesseract SONAMEs, so the portable tar.gz and Arch
PKGBUILD (jiffshot-bin) run across distributions such as Ubuntu 24.04, Fedora
43, and Arch Linux / Omarchy without symlink workarounds.
Both x64 and ARM64 are configured for the Linux packages; other architectures
and distributions older than glibc 2.39 are not currently supported. Rustolonia
v12.2.0 publishes linux-x64 and linux-arm64 runtime host assets. Host asset
availability alone does not validate an application build: native CI must
build, test and package the complete packages on each architecture.
The GUI requires an X11 display or XWayland. The current Rustolonia host
does not support a Wayland-only session without XWayland.

Portable tar.gz:
  Extract the matching archive and run ./jiffshot-VERSION-linux-ARCH/bin/jiffshot
  (or ./jiffshot-VERSION-linux-ARCH/bin/jiffshot-cli for scripting/automation),
  where ARCH is x64 or arm64.
  The directory can be relocated, including to paths containing spaces.
  Add its bin directory to PATH to use "jiffshot" and "jiffshot-cli" from a terminal.
  Desktop and MIME files are included but are not installed automatically.
  Tesseract and Leptonica are optional: the app starts and non-OCR features
  work without them. OCR actions report an installation hint when unavailable.
  Install your distribution's Tesseract runtime and language data to enable
  OCR; do not symlink another distribution's Leptonica SONAME.
  The DEB and RPM packages declare Tesseract as Recommends (installed by
  default unless weak dependencies are disabled) and the Arch PKGBUILD lists
  it in optdepends.

Debian / Ubuntu:
  sudo apt install ./jiffshot_VERSION_amd64.deb
  On ARM64 use ./jiffshot_VERSION_arm64.deb instead.
  Start Jiffshot from the application menu, run "jiffshot [image-video-or-jsd]",
  or use "jiffshot-cli" to drive the running app from scripts and keybindings.
  sudo apt remove jiffshot

Fedora:
  sudo dnf install ./jiffshot-VERSION-1.x86_64.rpm
  On ARM64 use ./jiffshot-VERSION-1.aarch64.rpm instead.
  Start Jiffshot from the application menu, run "jiffshot [image-video-or-jsd]",
  or use "jiffshot-cli" to drive the running app from scripts and keybindings.
  sudo dnf remove jiffshot
  H.264 recording and some import formats need extra codec plugins.
  Enable RPM Fusion Free for Fedora 43 and Fedora's Cisco OpenH264 repository,
  install gstreamer1-plugins-ugly and gstreamer1-plugins-bad-freeworld, and use
  gstreamer1-plugin-libav with RPM Fusion's full FFmpeg build (see below).
  Missing elements and AAC encoder creation errors are reported in the UI.
  Fedora 43's GStreamer 1.26 release/update packages do not supply voaacenc;
  they supply fdkaacenc in gstreamer1-plugins-bad-free instead. Recording, video
  editing and media fixtures share capability selection: voaacenc is preferred
  when present, otherwise fdkaacenc is used. A present encoder that fails to
  create is reported, not silently replaced. Both use 128 kbit/s AAC-LC with raw
  framing through aacparse into MP4; upstream conversion/resampling negotiates
  interleaved S16LE audio. No encoder alias or test skip is provided.
  Recording and exports count the actual 48 kHz stereo source samples and
  finalize MP4 presentation edits after EOS. The edit excludes AAC-LC priming
  (FDK: 2048 samples; VisualOn: 1600 samples) and terminal codec padding without
  discarding compressed packets or moving video timestamps/chunk offsets.
  VisualOn's non-draining wrapper receives complete padded frames at EOS so
  the real source tail is encoded; that padding is not audible. A continuous
  encoder input segment avoids resets between concatenated source intervals.
  Editing uses presentation/stream time, not priming-offset media timestamps.
  Invalid or unsupported timing metadata fails explicitly. Native media tests
  verify decoded sample counts, tone boundaries/tails and repeated-edit sync,
  not just installed factory names or padded elementary-AAC frame counts.

Arch Linux / Omarchy:
  A jiffshot-bin PKGBUILD template is provided at package/linux/PKGBUILD
  (rendered with package/linux/render-pkgbuild.ps1 from the release tar.gz
  checksums). Build and install from the rendered PKGBUILD with:
    makepkg -si
  Or install the runtime dependencies and run the portable tar.gz directly:
    sudo pacman -S --needed gtk3 icu openssl fontconfig ttf-dejavu \
      gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad \
      gst-plugins-ugly gst-libav gst-plugin-pipewire \
      xdg-desktop-portal pipewire desktop-file-utils shared-mime-info hicolor-icon-theme
  Optional OCR:
    sudo pacman -S --needed tesseract tesseract-data-eng
  On a stock Omarchy installation, most of these packages are already present
  and typically only gst-plugins-ugly is needed for H.264 recording (x264enc).
  Arch's gst-plugins-bad provides fdkaacenc for AAC audio encoding.
  sudo pacman -R jiffshot-bin

Run "jiffshot --capture", "--capture-interactive", "--grab-text", "--scrolling",
"--scrolling-horizontal", "--panoramic", "--interval", "--record", or
"--ocr FILE" to start an action directly. Scrolling and panning are manual,
--interval uses saved preferences, --record starts without audio, and
--ocr FILE prints recognized OCR text lines from an image to stdout. Capture,
screen text, scrolling, panoramic, interval capture and recording are also
offered as application actions by supporting desktops. Use "jiffshot --help"
for the Linux app CLI, or "jiffshot-cli --help" for the JSON automation client
(served over $XDG_RUNTIME_DIR/jiffshot/control.sock).

Portable runtime dependencies on Ubuntu 24.04:
  sudo apt install libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 \
    libfontconfig1 libice6 libsm6 libx11-6 \
    libxcursor1 libxi6 libxrandr2 libgtk-3-0t64 libicu74 libssl3t64 fonts-dejavu-core \
    gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
    gstreamer1.0-plugins-ugly gstreamer1.0-libav gstreamer1.0-pipewire \
    gstreamer1.0-pulseaudio
  Optional OCR:
    sudo apt install libtesseract5 tesseract-ocr-eng
  (The native .deb resolves its exact ELF dependencies automatically and
  recommends libtesseract5 and tesseract-ocr-eng for runtime-loaded OCR.)

Linux recording dependencies:
  Recording needs pipewiresrc, videoconvert, x264enc, h264parse, and mp4mux.
  Recording with audio also needs pulsesrc, audiomixer, audioconvert,
  audioresample, aacparse, and either voaacenc or fdkaacenc.
  Check any element with "gst-inspect-1.0 x264enc" (substitute its name).
  Packages providing these elements have different names:
    Debian/Ubuntu: gstreamer1.0-pipewire, gstreamer1.0-plugins-base,
      gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad,
      gstreamer1.0-plugins-ugly, gstreamer1.0-pulseaudio
    Fedora: pipewire-gstreamer, gstreamer1-plugins-base,
      gstreamer1-plugins-good, gstreamer1-plugins-bad-free,
      gstreamer1-plugins-ugly (RPM Fusion Free)
    Arch: gst-plugin-pipewire, gst-plugins-base, gst-plugins-good,
      gst-plugins-bad, gst-plugins-ugly (provides x264enc)
  The full missing-element diagnostic is written to the running Jiffshot
  process's standard error, even if the desktop notification truncates it.

File and folder choosers use the XDG FileChooser portal when available.
If that portal is unavailable, the app falls back to the native GTK picker;
other portal errors are reported rather than silently treated as cancellation.

Screen capture and recording require a working XDG ScreenCast portal,
PipeWire, and a graphical desktop. System-sound and microphone recording need
a PulseAudio-compatible sound server; system sound uses the default output's
monitor. An optional rectangular or circular webcam overlay uses a raw-video
V4L2 camera accessible to the user. The webcam preferences in the scrollable
controls select the device path, corner, shape and size (10-50 percent); choose
"Save webcam preferences" before recording. Circle size is a percentage of the
recording height, capped by its width. The default is a rectangle from
/dev/video0 at 25 percent in the bottom-right corner. WSLg without these
portals can run the editor, but cannot validate real screen capture/recording.
Use "Pause/resume recording" to omit a section from a recording, then use a
recording action again to stop and save, including while paused. The capture
session and selected audio and webcam devices stay active while paused.
"Restart recording" discards the current video and starts again with the same
source and devices; "Cancel recording" discards it. Stop or cancel during the
portal chooser closes the request without saving a video.

Set "Recording frame rate" to Source (the default), 15, 24, 30, or 60 fps
and choose "Save recording frame rate" to apply it to new recordings, including
command-line and global-shortcut starts. Restart retains the rate chosen when
the recording began. Fixed rates may drop or duplicate frames and cannot
increase the source's actual temporal detail.

The "Desktop screenshot chooser" uses the desktop's XDG Screenshot portal.
Its available selection modes may include a rectangular area, window or
screen, depending on the desktop. Cancelling saves nothing. If the editor
changes while a capture is pending, the captured image is saved and copied
when enabled but does not replace newer editor changes.

"Grab text..." or --grab-text uses the desktop Screenshot chooser and English
Tesseract data to recognize the selected image and copy text to the clipboard.
It does not replace the editor or save a Jiffshot capture. Cancellation,
unrecognized text or errors leave the clipboard unchanged; review OCR results.

For timed screen or window capture, set "Screen capture delay (seconds)" to
1-60 and choose "Save capture delay". The countdown starts after source
selection, allowing time to open the content to capture. "Cancel delayed
capture" stops it without saving; close the desktop chooser too if it is still
open. Zero captures immediately. This setting also applies to --capture and
the global capture shortcut, but not to the desktop screenshot chooser,
scrolling capture, interval capture, daily capture or recording.

Enable "Screen presets" to save named screen/window captures with their own
delay and cursor choices. Enter a name and options, then choose "Save screen
preset"; saving the same name replaces it. Choose the preset's "Capture" button
to run it, or enter its name and choose "Delete screen preset". A preset still
requests a desktop source and does not change the normal capture preferences.
Names are case-sensitive and limited to 128 UTF-8 bytes. Presets for other
capture modes are not currently available.

"Include cursor in captures" and "Include cursor in recordings" control the
pointer independently for screen, interval and daily captures and recordings. Choose
"Save cursor preferences" to apply them; both default to included, subject to
desktop portal and compositor support. Scrolling and panoramic capture request a hidden cursor,
while the desktop screenshot chooser controls its own cursor behavior.

Manual scrolling capture uses the portal-selected source. Check "Horizontal
scrolling" before starting to scroll right; leave it unchecked to scroll down.
Scroll slowly while retaining overlap between views, and use the same control
to finish or "Cancel scrolling" to discard it. It reports lost overlap and
finishes the last complete image when its size limit is reached. Automatic
scrolling is not implemented.

"Panoramic capture... (start/finish)" or --panoramic selects a screen or window
and lets you pan slowly in any direction while keeping the views overlapping.
Choose the same control to finish, or "Cancel scrolling" to discard it.
Stationary toolbars and animations can interfere with matching. Unseen output
areas remain transparent; lost overlap and size limits are reported.
Panoramic and scrolling capture cannot run with interval capture or recording.

Enable "Interval options" to set an interval of at least one whole second and
optionally skip identical frames. "Interval capture... (start/stop)" selects a
screen or window once, saves an image immediately, and repeats until stopped.
Close the desktop chooser too if stopping while it is open. The choices are
saved on start and apply to --interval. Images go to the capture folder without
opening each in the editor or copying it to the clipboard. Stop interval capture
before starting a recording or scrolling capture, and vice versa.

Enable "Daily schedule options", enter a local time in HH:MM, select "Enable
daily capture" and choose "Save daily schedule". Jiffshot must remain open and
requests a screen or window from the desktop portal, which may prompt for
selection and authorization each time. The image is saved without changing
the editor or clipboard. There is at most one
attempt per local date, including across restarts and time changes; a cancelled
or failed request, or an active capture or recording, is not retried that day.
A scheduled minute skipped by a clock or daylight-saving change is missed.
Disabling the schedule prevents future attempts but does not close an existing
desktop chooser; close it to cancel a pending request.

Screenshots, scrolling captures and panoramic captures are copied to the image clipboard by default.
Toggle "Copy captures to clipboard" and choose "Save capture preferences" to
change this. A clipboard failure is reported without discarding the capture.

The capture library can search filenames and existing Jiffshot metadata in the
capture folder and YYYY-MM subfolders, with image, video, pinned, and tagged
filters. Enable "Organize captures" and select an item to edit its tags or pin.
Other sidecar fields are preserved; malformed, concurrently changed, and
symbolic-link metadata files are rejected when detected.
Use app:browser, site:example.com, and tag:planning for case-insensitive
substring matches in those metadata fields. Use age:day or age:week for the
last 24 hours or seven days of file modification time. Combine qualifiers with
ordinary search terms; unknown prefixes are searched literally.

The same panel can open the selected saved capture with another application,
attach it to an email, or copy it to a chosen folder without overwriting an
existing file. It can also send a one-page PDF of the selected saved image to
the print portal; videos cannot be printed. These actions use the saved file,
not unsaved editor changes. To share or print edits, export a flattened image
into the capture folder and select it in the library. Opening, email, and
printing require compatible desktop portals and applications.

In the same panel, "Auto-copy new captures..." selects a folder for automatic
copies of newly saved screenshots, scrolling and panoramic images, interval and
daily captures, and completed recordings. This opt-in persists until "Disable
auto-copy" is selected. Existing files are never overwritten, and failures are
reported without removing the original. The copy folder must differ from the
captures folder. Interval captures copy sequentially, so a slow destination
can delay later captures. Screen text and unsaved editor edits are not copied;
email and printing remain manual.

Enable "Editor properties and effects" to edit annotation text, colors, stroke,
font and opacity, and to apply undoable whole-image effects. For effects with a
numeric setting, enter an Effect parameter within the displayed range, or leave
it blank for the default. Changing effects clears the value. Borders and color
replacement use the current stroke and fill colors. This panel also offers Auto
trim, Copy recognized text, Smart
redact and Simplify UI. Simplify flattens annotations and replaces recognized
text with editable bars; undo restores the original. Smart redact covers entire
recognized lines with sensitive patterns. OCR can miss text, so review before
sharing. Redactions in .jsd are removable and retain the original pixels; export
a flattened image to omit those pixels. Watermark selects an image and places it
at 35% opacity by default in the bottom-right corner. Capture info adds available sidecar
time, window and process metadata, or the current local time when none is
available. Spotlight & magnify uses the selected annotation's area, or the image
center when nothing is selected. It replaces the selected annotation; Undo
restores it. Scroll the controls above the canvas to reach more options in a
small window.

"Export..." saves the flattened image as PNG, JPEG, BMP, GIF, WebP or a
single-page PDF according to its filename extension. Saving as .jsd separately
retains editable annotations.

The "Editor properties and effects" panel also provides controls to select all,
clear the selection, duplicate, delete, group, ungroup, reorder, or flatten
annotations. Ctrl+A selects all, Ctrl+D duplicates, Delete removes the selection,
and Ctrl+T flattens all annotations. Ctrl+Shift+I/G/U/F/B/T inverts the selection,
groups, ungroups, brings forward, sends backward, or flattens selected annotations.
Text fields keep their normal editing shortcuts.

Enable "Templates" to create an editable layout with a theme, optional captions,
numbers and footer. Select an image zone and use "Paste into zone" to fill it
from the clipboard. The zone controls fit, crop, clear and swap images;
Shift-click selects two zones for swapping. Drag-and-drop is not supported.

Enter a preferred global capture shortcut such as CTRL+SHIFT+X and enable it
through the XDG GlobalShortcuts portal. Optionally select "Include global
recording controls" first to request pause/resume and stop/save shortcuts,
preferring Shift+F9 and Shift+F10. The optional "Recording start shortcut" can
start/stop a silent, microphone, system-sound, or mixed-audio recording,
preferring Shift+F8. It defaults to "No start shortcut"; starting still asks the
desktop for capture permission and uses the current webcam-overlay checkbox.
Preferences are saved when shortcuts are enabled. Disable and re-enable them
to apply changed choices. The app requests bindings again at launch; the
desktop may prompt again or choose different bindings. Failed requests are
reported and retried on the next launch unless disabled. Disable shortcuts to
stop automatic rebinding. Portal support varies by desktop.

Choose "Enable tray" to keep Jiffshot running after closing its window when a
StatusNotifier system tray host is available. The preference persists, but
normal launches show the window. Activate the tray icon or use "Open
Jiffshot" to restore the window; its menu also offers capture and quit.
Enabled shortcuts and daily schedules continue while hidden, but the desktop
may still request capture permission. Finish or cancel an active capture
before quitting. Choose "Disable tray" to close normally. If the tray host is
unavailable or disappears, Jiffshot keeps or restores the window and reports
the problem; the saved preference can be retried or disabled.

Choose "Enable login startup" to start Jiffshot in desktops that support XDG
autostart. Login startup hides the editor only when the tray is enabled and a
tray host is available; otherwise it stays visible. "Disable login startup"
turns it off. The user-owned startup entry leaves unrelated entries unchanged.
After moving a portable installation, enable login startup again so it points
to the new launcher. "jiffshot --background" uses the same tray-or-visible
behavior.

While hidden, capture and recording results, scheduled-capture problems, and
shortcut failures are sent to the desktop notification service. Interval
capture notifies on completion, not every frame. If notifications are
unavailable, the editor status remains available and notification errors are
logged.

Trim, cut, and combined-video exports preserve the selected audio track as AAC.
Combined clips are ordered by case-sensitive filename (path breaks ties),
normalized to the first clip's dimensions at 30 fps, and silent clips add
silence if another clip has audio. "Export silent MP4" re-encodes the video
without audio and leaves the source unchanged. "Export video as GIF" follows
source frame timing, rounded to 10 ms; very short frames may be omitted. Its
destination must differ from the source. Full preferences/hotkey
parity is not implemented. See the included
README.md for current capabilities.
Settings and captures live in the user's XDG config/Pictures directories;
installing or removing a package does not modify or delete them.

Building packages from the repository on native Ubuntu 24.04 x64 or ARM64:
  cargo build --release --locked -p jiffshot -p jiffshot-cli --features jiffshot/static-host
  sudo apt install binutils dpkg-dev desktop-file-utils
  # Also install PowerShell 7.4 or newer (pwsh); see
  # https://learn.microsoft.com/powershell/scripting/install/install-ubuntu
  pwsh package/linux/build.ps1 -Format tar.gz,deb -StaticHost

Build the Fedora binary and RPM on native Fedora 43 on each architecture
(or in a Fedora 43 container on a matching native runner):
  sudo dnf install gcc-c++ \
    pkgconf-pkg-config gstreamer1-devel gstreamer1-plugins-base-devel \
    binutils rpm-build desktop-file-utils dnf5-plugins libicu
  sudo dnf config-manager setopt fedora-cisco-openh264.enabled=1
  sudo dnf install \
    gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free \
    gstreamer1-plugin-libav ffmpeg-free pipewire-gstreamer \
    tesseract tesseract-langpack-eng fontconfig dejavu-sans-fonts
  sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-43.noarch.rpm
  sudo dnf swap ffmpeg-free ffmpeg --allowerasing
  sudo dnf install gstreamer1-plugins-ugly gstreamer1-plugins-bad-freeworld
  cargo build --release --locked -p jiffshot -p jiffshot-cli --features jiffshot/static-host
  # Also install PowerShell 7.4 or newer (pwsh); see
  # https://learn.microsoft.com/powershell/scripting/install/install-rhel
  pwsh package/linux/build.ps1 -Format rpm -OutputDir package/out/linux-rpm -StaticHost

The CI Fedora container explicitly installs media plugins, PipeWire's GStreamer
source, English OCR data and DejaVu Sans fonts before workspace tests; development
libraries alone are insufficient. These packages are available for x86_64 and
aarch64 (OCR data/fonts are noarch). Repository setup follows
https://rpmfusion.org/Configuration and https://rpmfusion.org/Howto/Multimedia .
The correct Fedora libav plugin package is gstreamer1-plugin-libav, not
gstreamer1-libav. Full FFmpeg requires Fedora's Cisco OpenH264 repository.
Provider checks require the real fdkaacenc factory on Fedora and fail if codecs,
English data or the expected font are missing. They do not replace native media
tests, which encode and decode audio using the selected AAC encoder and verify
tone content, timing, mixing and edits on each native architecture.

Override the release directory (including CARGO_TARGET_DIR builds):
  pwsh package/linux/build.ps1 -BuildDir /tmp/jiffshot-linux-target/release

Outputs default to package/out/linux. The default formats are tar.gz and DEB.
Select -Format rpm for the native Fedora build. DEB and RPM cannot be selected
together, and the builder verifies that the executable does not link directly
to distro-specific OCR SONAMEs (liblept, libleptonica, or libtesseract).
Render the Arch Linux jiffshot-bin PKGBUILD with:
  pwsh package/linux/render-pkgbuild.ps1 -OutputPath package/out/linux/PKGBUILD \
    -TarballX64 package/out/linux/Devolutions.Jiffshot-linux-x64-VERSION.tar.gz
The default shared-host mode requires jiffshot, jiffshot-cli, and three companion
libraries; -StaticHost packages jiffshot and jiffshot-cli without companion host
libraries. All selected inputs must be valid little-endian ELF64 for one supported
architecture; every private library must be a shared object. -Arch x64 or -Arch arm64 is an
optional assertion against actual ELF headers, never a relabeling option.
Tar names/top directories use linux-x64 or linux-arm64; DEB architecture and
filenames use amd64 or arm64; RPM target and filenames use x86_64 or aarch64.
-Version (or JIFFSHOT_VERSION) must match the
workspace's X.Y.Z version. SOURCE_DATE_EPOCH controls archive timestamps
(default: 0). SHA256SUMS-linux-x64.txt or SHA256SUMS-linux-arm64.txt covers the
generated artifacts. Keep Ubuntu and Fedora outputs in separate directories;
each invocation writes its own checksum manifest.
The script never modifies the build input or installs the application.

Package tests (Pester 5):
  pwsh -c 'Install-Module Pester -RequiredVersion 5.9.1 -Scope CurrentUser -Force'
  # Unit/regression tests only, no compiled application required:
  pwsh package/linux/run-tests.ps1 -ExcludeTag PackageContent
  # Real packages from native builds; use JIFFSHOT_TEST_ARCH=arm64 on ARM64:
  JIFFSHOT_TEST_STATIC_HOST=1 JIFFSHOT_TEST_FORMATS=tar.gz,deb pwsh package/linux/run-tests.ps1
  JIFFSHOT_TEST_STATIC_HOST=1 JIFFSHOT_TEST_FORMATS=rpm JIFFSHOT_PACKAGE_DIR=package/out/linux-rpm \
    pwsh package/linux/run-tests.ps1
  # Omit JIFFSHOT_TEST_STATIC_HOST for packages built with the shared host.
  # Content tests default to the native machine; CI explicitly asserts the arch.
  # Synthetic ARM64 ELF unit tests do not execute an ARM64 runtime.
CI also verifies clean installation/removal, runtime OCR loading, and
desktop/MIME registration on Ubuntu 24.04, Fedora 43, and Arch Linux.

The source CI also tests global shortcuts, responsive file loading, native
file-picker fallback, image and GIF export and effects, saved-capture sharing,
webcam and frame-rate preferences, screenshots, automatic copies, screen text
OCR, timed, interval and daily capture, screen presets, tray and login startup
with a private Xvfb display and mock D-Bus services. The drivers are
PowerShell 7.4+ scripts; on first run they download Tmds.DBus.Protocol
0.95.2 from nuget.org into ~/.cache/jiffshot-e2e and verify its SHA256 (set
JIFFSHOT_E2E_TMDS_DBUS to a local Tmds.DBus.Protocol.dll to skip the
download). They require pwsh, libxtst6, libgtk-3-0t64, dbus, Xvfb, xclip,
xwininfo, and English Tesseract data:
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_shortcuts_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_load_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_export_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_file_dialog_fallback_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_interactive_effects_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_video_export_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_share_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_webcam_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_recording_frame_rate_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_screenshot_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_automatic_copy_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_grab_text_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_shared_grab_text_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_timed_capture_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_screen_presets_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_interval_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_schedule_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_tray_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
  dbus-run-session -- pwsh -NoProfile -File app/tests/linux_autostart_e2e.ps1 \
    -Binary target/release/jiffshot -RuntimeDir target/release
This mock does not verify a real desktop's shortcut activation.

Jiffshot is dual-licensed under the MIT License or Apache License, Version 2.0,
at your option. The source repository includes both license texts at its root.
Bundled native runtimes retain their upstream licensing terms.
