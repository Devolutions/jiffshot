# jiffshot-cli: driving Jiffshot from scripts and AI agents

`jiffshot-cli` ships alongside `jiffshot` on Windows (`jiffshot-cli.exe` under
`C:\Program Files\Devolutions\Jiffshot` for the MSI, plus an MSIX Windows app
execution alias when aliases are enabled), macOS (`Jiffshot.app/Contents/MacOS/jiffshot-cli`),
and Linux (`bin/jiffshot-cli` in the portable `.tar.gz`, and `/usr/bin/jiffshot-cli`
in the `.deb` and `.rpm` packages).
It lets a script or an AI agent screenshot, record and narrate a demo of any desktop
software, driving the mouse and keyboard itself, so nobody has to click through the
demo by hand while recording.

Run `jiffshot-cli help` for the full command list and `jiffshot-cli help agent` for
the guide written for AI agents (also printed below in spirit).

## How it works

```mermaid
flowchart LR
    agent[Script / AI agent] -->|argv| cli[jiffshot-cli.exe]
    cli -->|"JSON request, u32 length-prefixed"| pipe["\\.\pipe\Jiffshot.Control.&lt;SID&gt;.&lt;session&gt;"]
    pipe --> server[control server in jiffshot.exe]
    server --> capture[screen grabs, recorder, Step Capture, OCR]
    server --> input[SendInput, UI Automation]
```

- The running Jiffshot (the tray process) owns all state: recordings, guides, settings.
  On Windows its control server serves a named pipe restricted to the same user
  and session. On macOS and Linux it uses a private per-user Unix socket.
- `jiffshot-cli` is a short-lived client. Each invocation sends one request and prints
  one JSON object. When Jiffshot is not running it starts `jiffshot` (`jiffshot.exe`
  on Windows) beside it
  (or `JIFFSHOT_EXE`) and waits until it answers. On Windows and macOS it passes
  `--background` to avoid opening the Capture window; Linux retains its normal
  startup behavior. `--no-launch` disables auto-start.
- On macOS, background startup keeps the app out of the Dock and does not
  activate it. The menu-bar icon, capture services and required overlays remain
  available. The saved Capture Widget and startup notices wait until the app
  is opened. `open`, opening the Capture window, or opening Preferences
  explicitly promotes the existing process to an ordinary foreground app. Video
  commands still use the same app process over IPC; they do not open the editor.
- The protocol lives in `crates/jiffshot-control`: requests are
  `{"protocol":1,"id","command","args"}`, responses `{"id","ok","result"|"error"}`.
  A protocol mismatch is refused with `unsupported`.

## Output and exit codes

stdout carries exactly one JSON object per invocation:

```json
{"ok":true,"result":{"path":"C:\\demo\\shot.png","width":1920,"height":1200,"...":"..."}}
{"ok":false,"error":{"code":"not_found","message":"no window matches title \"Settings\""}}
```

stderr only carries diagnostics. Paths in results are absolute; media is never
inlined.

| Exit | Error codes | Meaning |
|---|---|---|
| 0 | | success |
| 1 | `not_found`, `conflict`, `internal`, `ambiguous` | the command failed |
| 2 | `invalid_request` | bad usage or arguments |
| 3 | `unavailable`, `unsupported`, `transport` | Jiffshot is not reachable (or too old for the command) |
| 4 | `timeout` | a wait or the reply timed out |
| 5 | `app_hung` | the target application is not responding |

Some errors carry `details`: `ambiguous` lists `count` and `candidates` (name, type,
automation id, path, rectangle); `app_hung` names the `window`; when the reply to an
input command is lost (`timeout`/`transport`), the CLI adds the request's `op_id`
and a hint to run `jiffshot-cli outcome OP_ID`.

## Commands

The command table describes the Windows control server; most commands are also
available on macOS. Linux has a smaller control server but supports manual guides,
live recording annotations, markers and the shared video-editing commands. Use `status` or
`jiffshot-cli help` on the target platform to see its available commands.

| Command | What it does |
|---|---|
| `status` | Version, protocol, library folder, running recording and guide, all commands |
| `monitors` | Displays with rectangles, work areas and DPI |
| `windows [TITLE] [--process P] [--class C] [--all]` | Top-level windows: hwnd, title, process, rect |
| `cursor` | The pointer position |
| `screenshot [TARGET] [--out F.png] [--cursor] [--delay-ms N] [--marks]` | Capture to PNG (default: into the library); `--marks` numbers the window's controls in the image and returns the numbered list |
| `snapshot [TARGET] [--out FOLDER] [--marks] [--no-ocr] [--no-elements] [--deadline-ms N]` | One observation: `screenshot.png`, optional `marks.png`, and `snapshot.json` with the focused control, windows, controls and OCR lines |
| `capture scroll [TARGET] [--out F.png] [--horizontal] [--max-frames N] [--timeout-ms N] [--settle-ms N] [--notches N]` | Automatically scroll and stitch a content region, with time/frame/pixel limits |
| `record start [TARGET] [--out F.mp4] [--fps N] [--audio none\|system\|mic\|both] [--clicks] [--highlight] [--no-cursor] [--max-seconds N] [--key ID]` | Start recording; returns once frames flow |
| `record status \| pause \| resume` | The recording |
| `record options [--id ID] [--args JSON]` | Change live camera, audio, cursor, highlight and click switches |
| `record annotate --kind JSON [--style JSON] [--duration-ms N]` | Render an annotation into recorded frames, without desktop input |
| `record clear [--id ID]` | Remove live recording annotations |
| `record mark --label NAME` / `record mark --discard` | Toggle a labeled keep range or discard range boundary |
| `record stop` / `record cancel` | Finalize the MP4 and return its metadata / delete it |
| `record clip [TARGET] --seconds N [record start options]` | Record N seconds, stop, and return the saved clip in one command |
| `steps start [TITLE] [--restart]` | Begin a step-by-step guide |
| `steps add [X,Y] [--description T] [--right]` | Add a step without clicking |
| `steps status \| cancel` | The guide |
| `steps finish [--out F.png] [--title T] [--open]` | Lay out the guide; saves the PNG and an editable `.jsd` |
| `click [X,Y] [POINTER] [--right\|--middle] [--double] [--no-step] [--description T]` | Click; adds a guide step while a guide is in progress |
| `move [X,Y] [POINTER]` | Move the pointer |
| `drag X1,Y1 X2,Y2` | Drag |
| `scroll N [POINTER] [--horizontal]` | Mouse wheel notches; positive vertical scrolls down; horizontal positive is right |
| `type TEXT [TARGET] [--delay-ms N] [--stdin]` | Type Unicode text, including actual newline and tab characters |
| `key COMBO [TARGET] [--repeat N]` | Key combinations: `ctrl+s`, `alt+f4`, `win+r`, `enter`, `f5`… |
| `focus [TITLE] [--process P] [CONTROL]` | Restore and bring a window to the front, or focus a control in it (`conflict` when focus does not move; a wrapper that does not take focus passes it to the field inside it; `element` is the control that took focus, `target` the one aimed at) |
| `invoke CONTROL [--wait-ms N]` | Press a button, menu item or link through UI Automation (Invoke, else SelectionItem, Toggle or the default action); `"pending":true` when it did not return within `--wait-ms` (3000), typically because it opened a modal dialog. A list item is selected, not opened: use `click --double` |
| `set-value VALUE CONTROL [--stdin] [--keyboard] [--no-verify]` | Set a field through the Value pattern and verify it (`conflict` when it does not read back); falls back to typing only once the field is confirmed focused. Password fields (by the password property, or a class or automation id naming a password) and values shown only as dots are not read back (`"verified":null`); `--no-verify` skips the check for fields that reformat their value. Values are never logged; password values are never returned |
| `select ITEM CONTROL [--item-exact]` | Pick an item in a combo box or list (expands it, finds the item, including inside groups or by the text of items named after a class (read with OCR when UI Automation shows no text for them), selects it, collapses). A drop-down UI Automation cannot read is stepped through with the keyboard (Down to its last entry, Up to its first, waiting for each step to show), until the combo shows the item (`"method":"keyboard"`); when the item is missing it is put back as it was, and the error says so. A readable drop-down without the item fails at once, untouched. ITEM matches containing text unless `--item-exact`. Aimed at an item, selects that item |
| `toggle CONTROL [--state on\|off]` | Toggle a check box, or bring it to a state |
| `expand CONTROL` / `collapse CONTROL` | Tree nodes, combo boxes, menus |
| `focused` | The control with keyboard focus and its window |
| `clipboard set TEXT [--stdin] [--private]` / `clipboard get` | Clipboard text; `--private` keeps it out of clipboard history and cloud sync |
| `outcome OP_ID` | Whether an input command reached Jiffshot and sent input (the last 256 are kept) |
| `ocr [TARGET] [--find TEXT] [MATCH] [--unique] [--enhance\|--no-enhance] [--within-element NAME]` | Recognized text lines with screen rectangles; a contrast-enhanced pass retries when plain OCR finds nothing (`ocr_pass`: `plain`, `enhanced` or `plain+enhanced`). Words OCR runs together still match. OCR is evidence only: assert controls and tree rows with `wait element` |
| `elements [TARGET] [--element N] [--automation-id ID] [--type T] [--labeled-by L] [--within C] [--state S] [--interactive] [--include-offscreen] [--max N] [--max-depth N] [--deadline-ms N]` | UI Automation controls of a window with their state (enabled, focused, selected, toggle, expand, value) and patterns; `partial` when the deadline cut the walk short |
| `wait window [TITLE] [--title-exact] [--new] [--exclude H1,H2] [--gone] [--timeout-ms N]` | Wait for a window to appear (or go); windows report `owner`, `modal` and `enabled` |
| `wait text TEXT [TARGET] [MATCH] [--gone] [--timeout-ms N]` | Wait for text on screen (OCR) |
| `wait element NAME [TARGET] [CONTROL] [--state S] [--gone] [--timeout-ms N]` | Wait for a control to exist, reach a state (`enabled`, `focused`, `selected`, `on`, `expanded`, `visible`…) or go (at once, with `"window_closed":true`, when its window closed; each poll searches the whole window, so in a large one add `--within` or `--automation-id`) |
| `wait focus [NAME] [TARGET] [CONTROL] [--timeout-ms N]` | Wait until that control has keyboard focus |
| `wait stable [TARGET] [--quiet-ms N] [--timeout-ms N]` | Wait until the target stops changing for `--quiet-ms` (1000) |
| `ring start [TARGET] [--seconds N] [--fps N] [--scale F]` / `ring status` / `ring stop` | Keep the last N seconds (60) of frames in memory |
| `ring save --out F.mp4 [--seconds N] [--force]` | Write the buffered frames to an MP4 (for example when a test fails) |
| `open [PATH]` | Open a capture in the editor, or show the editor |
| `quit` | Exit Jiffshot |
| `version` / `--version` / `-V` | Print the CLI version without launching Jiffshot |
| `sleep MS` | Pause (client side) |
| `run FILE.json` | Run a scripted sequence |
| `session` | Long-lived JSON-lines loop: one script step per stdin line (with an optional `id` echoed back), one reply per stdout line carrying its input `line` number |
| `call COMMAND [JSON]` | Send any command with a raw JSON arguments object |
| `doc tools \| list` | Discover annotation tools, variants, default styles, effects, templates, themes and formats; list open document sessions |
| `doc new --width W --height H [--color C]` / `doc open PATH` | Create/load an editable document and return its stable `id` |
| `doc status --id ID` | Dimensions, objects, selection, modified state and undo/redo labels |
| `doc draw --id ID --tool T --from X,Y --to X,Y [--variant V] [--text T] [--style JSON] [--points JSON] [--amount N]` | Use any editor annotation/raster tool in document coordinates |
| `doc add --id ID --kind JSON [--style JSON]` | Add precise typed geometry, including curved arrows and multi-tail callouts |
| `doc update --id ID --object-id N [--kind JSON] [--style JSON] [--rotation N]` | Edit an existing object's geometry and appearance |
| `doc image PATH --id ID [--at X,Y]` | Insert image pixels |
| `doc select --id ID --object-ids JSON` / `doc action NAME --id ID` | Select, undo/redo, group, align, move, delete, duplicate, stack, rotate or flip |
| `doc crop --id ID --x X --y Y --width W --height H` | Crop with strict canvas bounds |
| `doc resize --id ID --width W --height H [--canvas] [--x X --y Y] [--color C]` | Resample image/objects, or expand/reposition the canvas |
| `doc effect NAME --id ID [--color C --fill C]` | Apply an existing named effect with its catalog defaults |
| `doc ocr \| redact \| simplify --id ID` | Recognize bitmap text; add sensitive-pattern redactions; simplify UI text/colors |
| `doc combine --document-ids JSON [--layout vertical\|horizontal\|grid] [--gap N] [--template NAME] [--theme NAME] [--captions] [--numbers] [--footer T]` | Build an editable montage or template from document images |
| `doc save --id ID --out F.jsd` / `doc export --id ID --out FILE` | Save editable source / flattened PNG, JPEG, BMP, GIF, WebP or PDF |
| `doc close --id ID` | Release the headless document session |
| `video info PATH [--exact]` | Inspect metadata; optionally decode video for frame count and CFR |
| `video verify PATH` | Decode every frame and return a verified frame count |
| `video frame PATH --at SECONDS --out F.png` | Extract a decoded frame |
| `video frames PATH [--out FOLDER] [--sheet F.png] [--scenes [SHARE] \| --at S[,S…] \| --fps N \| --count N] [--from S --to S] [--max N] [--max-width W] [--columns N] [--thumb-width W] [--force]` | Stills where the picture changed (default), at given times, or sampled, named by time and listed in `frames.json`; optionally a numbered contact sheet. See [Reading a recording](#reading-a-recording) |
| `video audio PATH [--threshold-db DB]` | Whether the video has an audio track and where it has sound |
| `video export PATH --out F.mp4\|gif [--from S --to S] [--duration S] [--keep-marked] [--drop-discarded] [--captions-from-recording] [--idle-after S --idle-mode speed\|cut] [--idle-speed N] [--min-pause S] [--fps N] [--width W --height H] [--palette-size N] [--max-bytes N] [--mute] [--overlays JSON]` | Trim, fit, select marked ranges, edit idle intervals, resize, caption and overlay |
| `video join --segments JSON --out F.mp4 [--duration S] [--transition S] [--captions-from-recording] [--idle-after S --idle-mode speed\|cut] [--idle-speed N] [--min-pause S] [--fps N] [--width W --height H] [--mute] [--overlays JSON]` | Join, speed, edit idle intervals and fit segments; add timed captions and image overlays |
| `video edit PLAN.json` | Run one JSON edit plan to one MP4 and up to seven derived GIFs |

**TARGET** picks what to capture, look at or type into (the default is the primary
display on Windows and macOS, and portal-managed on Linux): `--screen N`, `--desktop`,
`--region X,Y,W,H`, or a window by `--window HWND`
(decimal or `0x` hex), `--title`, `--process` or `--class`. Targeted windows are
restored and brought to the front first unless `--no-activate`.

**POINTER** picks where to act: `X,Y` in screen pixels, `--text TEXT` (found by OCR in
the target), or a CONTROL (UI Automation, in the target window), with
`--nth N` to choose among matches and `--offset DX,DY` to nudge.

**CONTROL** picks a UI Automation control in the target window: `--element NAME`,
`--automation-id ID`, `--labeled-by LABEL` (the field a label names, through UIA's
LabeledBy or, failing that, the nearest field right of or below the label), `--type T`,
or `--mark N [--marks-id ID]` (a number from the last `screenshot --marks`; the id
rejects stale marks). A label that names several fields is `ambiguous` unless `--nth`
picks one. When several matches share an automation id (a wrapper and the field
inside it), an action takes the ones that support it. Multiple matches are ordered
in visual reading order (top-to-bottom, left-to-right) so `--nth` is consistent
across lookup strategies. Narrow with `--within CONTAINER`, `--nth N` or `--unique`, and
`--include-offscreen` to consider hidden controls. Every UI Automation request has a
deadline (`--deadline-ms`, 15000): a slow application yields partial results or
`timeout`, and a hung one `app_hung`, rather than a blocked CLI.

**MATCH** says how NAME and TEXT compare. By default an exact name (any case and
spacing) wins over names that contain it. `--exact` requires the whole name, `--word`
whole words (so `View` does not match `Overview`), and `--regex` a case-insensitive
regular expression. `--unique` fails with `ambiguous` and the candidates instead of
taking the first match; `JIFFSHOT_UNIQUE=1` makes that the default for commands that
act on one control.

Options are `--kebab-case` and become the command's `snake_case` arguments; `--args
'{"glide_ms":0}'` merges extra raw arguments. Global options: `--pretty`,
`--timeout SECS`, `--no-launch`.

## Recording a demo

```powershell
jiffshot-cli windows --process notepad          # pick the hwnd of the right window
jiffshot-cli record start --window 0x86070A --out C:\demo\demo.mp4 --clicks --key demo-1
jiffshot-cli type "Hello from an agent`n" --window 0x86070A
jiffshot-cli click --window 0x86070A --element File
jiffshot-cli wait text "Save as" --window 0x86070A --timeout-ms 5000
jiffshot-cli key esc
jiffshot-cli record stop                        # returns path, size, duration, frames
```

- `record start` returns once frames are flowing, so what follows is on video.
  `record stop` returns after the MP4 is finalized.
- `--key` makes the start idempotent: retrying after a lost reply returns the running
  recording (`"already_started": true`) instead of a conflict.
- While recording, pointer moves glide (`--glide-ms`, default 400) and typing is paced
  (`--delay-ms`, default 35) so viewers can follow. Pass 0 to disable.
- A window target records the window's rectangle at start; keep the window still.
- `--audio mic` is an alias for `microphone`. Camera options at start are
  `--webcam`, `--webcam-corner top-left|top-right|bottom-left|bottom-right`,
  `--webcam-circle`, `--webcam-size 0.25` (fraction of recording width,
  0.05..0.75), and microphone `--noise-gate`.
- Runtime switches are `cursor`, `highlight`, `clicks`, `webcam`,
  `webcam_circle`, `webcam_corner`, `system` and `microphone`. For example:
  `record options --args '{"microphone":false,"webcam":true}'`.
  Check the returned `options` and `audio_note`: an unavailable camera or audio
  device reports a note and turns off its switch. `record status` and `record stop`
  also return `system_silent` and `microphone_silent`, indicating whether a source
  has recently produced no detectable sound; the indicators clear when sound
  resumes or recording is paused.
- The recorder is exclusive across tray and CLI launches. A tray-started recording
  is reported as `tray_recording` but must be finalized from its toolbar; the CLI
  never silently takes it over. Concurrent CLI starts/stops are serialized.
- Recording outputs must not already exist. `--max-seconds` is a positive finite
  wall-clock limit (up to 86400), including pauses, not recorded duration.

## Live annotations

Annotations are composited into the video, not clicked/drawn onto the user's
desktop. They use **recording-local pixels**: subtract the target rectangle's
screen origin from absolute desktop coordinates.

```powershell
jiffshot-cli record annotate --kind '{"type":"Line","a":{"x":20,"y":30},"b":{"x":180,"y":90}}' --style '{"stroke":"#FF0000","end_cap":"Arrow","width":8}' --duration-ms 3000
jiffshot-cli record annotate --kind '{"type":"Text","rect":{"x0":20,"y0":100,"x1":400,"y1":180},"text":"Open Settings"}' --style '{"text_color":"#FFFFFF","fill":"#C0000000","font_size":32}'
jiffshot-cli record clear
```

`duration_ms=0` persists until cleared/stopped. Positive durations use recorded
time, so pausing does not consume them. Up to 256 live marks are retained.
Supported geometry uses the same `Kind` schema as `doc add`: Line, Shape, Text,
Callout, Step, Pen, Highlight, Blur, Magnify, Polygon, Spotlight and Stamp.
For image overlays, use video post-production below.
Linux converts recording frames for composition only while annotations are visible;
it does not support a recording `--id` argument. Linux accepts annotations after
the first recording frame establishes the video size.

`record mark --label demo` toggles a keep-range boundary for `demo`; the first
mark opens the range and the next closes it. An open range continues to the end
of the recording. `record mark --discard` toggles a discard-range boundary with
the same open/close behavior. Up to 256 markers are stored in the adjacent
`PATH.jiffshot.json` sidecar when recording stops. Use `video export --keep-marked`
to include only labeled ranges and `--drop-discarded` to remove discard ranges;
the flags can be combined. Marked ranges are clipped to `--from`/`--to` and
concatenated in chronological order. Sidecars stay beside the original recording
and are not copied automatically when the MP4 is moved.

On Windows, macOS and Linux, text `record annotate` items made while recording are
also saved as timed caption metadata, as are `steps.add` descriptions. Use
`video export --captions-from-recording` or `video join --captions-from-recording`
to render guide-step captions after trimming and speed changes. Live annotation
text is already burned into the recording, so its caption metadata is marked
`burned_in` and is not rendered a second time. Annotation metadata ends when
its annotation expires, is cleared, or recording stops. Guide-step captions
continue until the next recorded caption or the end of the recording. If steps
share a timestamp, such as while recording is paused, only the last caption at
that time remains visible. Older
sidecars without `burned_in` are treated as captions that still need rendering.
On Windows and macOS, if a step caption cannot be recorded after a click has
succeeded, the guide keeps the step and the error explicitly reports that the
click occurred. If Windows reports that input could not be completed, the click
may have partially occurred; inspect the target before retrying.
On Windows, cancelling or restarting a guide while its step is being captured
rejects the step before its click and caption are recorded.

Automatic idle editing requires a recording sidecar so visual stillness can be
checked against recorded input activity. `--idle-after S` sets the minimum
unchanged-frame interval to recognize; `--idle-mode speed` accelerates its
portion after the retained pause (default `--idle-speed 4`), while
`--idle-mode cut` removes that portion. `--min-pause S` retains the beginning
of each detected idle interval (default 0.5 seconds). Decoded frames must match
pixel-for-pixel; codec noise can leave otherwise still intervals unedited.
Input and the 250 ms on either side are excluded from otherwise still intervals.
Windows, macOS and native
Linux X11 sessions sample input timing, held keys and mouse buttons, and cursor
motion, without storing key contents. macOS requires Input Monitoring permission,
which Jiffshot does not request. Wayland does not expose global physical input,
so recordings made in a Wayland session have incomplete histories even when
XWayland is present. If tracking fails, permission is unavailable or revoked, an
active sampling gap exceeds 200 ms, or the activity history overflows, the
sidecar marks the history incomplete and idle editing is rejected. Older
sidecars without a completeness flag are rejected too. For example:

```powershell
jiffshot-cli video export C:\demo\raw.mp4 --out C:\demo\edited.mp4 --idle-after 2 --idle-mode speed --idle-speed 6 --min-pause 0.75
```

`video join --transition S` overlaps adjacent segments by up to 10 seconds
and crossfades both video and compatible audio. Its duration is rounded to
output frames. Each segment must be long enough for its incoming and outgoing
overlaps. Without `--duration`, every overlap shortens the joined output;
with `--duration`, the segment frame allocations are fitted so the requested
output frame count remains exact. When idle editing splits a segment, transitions
occur only between the original joined segments. The edited piece immediately
before and after each transition must still be long enough for the overlap;
use a shorter transition or export idle edits separately if they are not.

## Editable annotations and image editing

Headless document sessions use the same Rust `Editor` and `Document` engine as the
desktop editor, including undo/redo. They are deliberately **separate from GUI
documents**, so an agent cannot accidentally overwrite the user's unsaved editor
work. Save a `.jsd` and use `open PATH` to inspect it in the GUI when desired.

```powershell
$d = (jiffshot-cli doc open C:\demo\shot.png | ConvertFrom-Json).result.id
jiffshot-cli doc draw --id $d --tool Arrow --from 30,40 --to 240,100
jiffshot-cli doc draw --id $d --tool Callout --from 30,130 --to 400,230 --text "Choose this option"
jiffshot-cli doc draw --id $d --tool Blur --variant Redact --from 20,260 --to 300,310
jiffshot-cli doc effect "Rounded corners" --id $d
jiffshot-cli doc save --id $d --out C:\demo\annotated.jsd
jiffshot-cli doc export --id $d --out C:\demo\annotated.png
jiffshot-cli doc close --id $d
```

- Colors are `#RGB`, `#RRGGBB` or **`#AARRGGBB`**, not RGBA byte order.
  `doc tools` returns exact tool names/variants, the full default `Style` object,
  effect names, templates, themes and export formats. Unknown style properties
  fail instead of being ignored. Style patches retain unspecified defaults.
- `doc draw` always creates a new annotation even when geometry overlaps another.
  For paths, `--points '[{"x":10,"y":20},{"x":30,"y":50},{"x":70,"y":10}]'`
  supplies vertices/stroke samples. Shift/Ctrl/Alt modifiers follow the editor.
  Raster tools include fill, crop, cut out, selection/lifting, magic wand, eraser,
  eyedropper, Smart Move and OCR-backed Text Replace.
- Precise `doc add`/`doc update` geometry is the serialized `jiffshot-doc::object::Kind`
  tagged union. Rectangles use `{x0,y0,x1,y1}`, points `{x,y}`. Line/arrow kinds
  optionally take `control` for a curved arrow. An `Image` needs actual pixels,
  so insert it through `doc image`, not an unresolved JSON image reference.
- `doc action` supports `undo`, `redo`, `select-all`, `invert-selection`, `delete`,
  `duplicate`, `group`, `ungroup`, `flatten`, `move` (x/y offsets), `text`,
  `front`, `back`, `forward`, `backward`, `rotate-right`, `rotate-left`,
  `flip-horizontal`, `flip-vertical` and `align-left/right/top/bottom/center/middle`.
  A rectangular Select region is reported as `selected_region: {x,y,w,h}`; it is
  separate from the `selected` object IDs. Use `doc draw --tool Select` to draw
  one. The Move tool selects and edits annotations; Select is for image regions.
  `select-all` always selects the whole image as a region, whatever the active
  tool, so copying it gives the flattened image with its annotations;
  `invert-selection` from an empty selection selects every annotation.
  Region copies use visible composited pixels, while destructive region edits are
  blocked when the region overlaps editable annotations; flatten annotations
  explicitly before cutting or moving through them.
- For comparisons/step layouts, open the source images, then `doc combine` with
  their ids. Use `--template "Before and after"` or `"Step by step"` and a theme.
  Captions/title/footer remain editable objects returned by `doc status`.
- Eight document sessions are retained; explicitly close them in script cleanup.
  Canvas limits are 16384 per side and 64 million pixels, with 4096 top-level
  objects, 10000 path samples and the editor's bounded 100-step undo history.
  Sessions are in-memory and disappear when Jiffshot quits; `.jsd` saves persist.

**Privacy:** blur/pixelation are presentation effects, not guaranteed secrecy.
Use opaque redaction and export a flattened image for distribution. Editable `.jsd`
files intentionally retain the original background, including covered information.
Automatic sensitive-pattern detection depends on OCR and does not find every secret;
inspect its results before sharing.
Windows library Copy and drag cancel if saved edits cannot be read or their export
cannot be prepared; each edited-image transfer keeps its own snapshot. Editable
documents also limit the total pixels in rotated annotation layers and effect
shadows, including off-canvas geometry, to the engine's 33,177,600-pixel limit.

## Video post-production

The CLI and desktop video editor use native post-production backends:
Media Foundation on Windows, AVFoundation on macOS, and GStreamer on Linux.
Commands operate on files and do not scrub or replace the user's GUI session.
Each output is finalized and atomically replaced, and cannot overwrite an input
source. `video edit` renders and stages all outputs before publishing
any of them, so a rendering or staging error preserves every existing destination.
Publishing multiple destinations is not one atomic filesystem transaction: a
failure during final replacement can leave earlier outputs published.
On Unix, intermediate and staging directories request owner-only permissions;
privacy also depends on the filesystem and its ACLs honoring those permissions.

```powershell
jiffshot-cli video info C:\demo\raw.mp4
jiffshot-cli video export C:\demo\raw.mp4 --from 2 --to 12 --fps 30 --width 1280 --height 720 --out C:\demo\trimmed.mp4
jiffshot-cli video frame C:\demo\trimmed.mp4 --at 3 --out C:\demo\cover.png
jiffshot-cli video join --segments '[{"path":"C:\\demo\\take1.mp4","from":1,"to":8,"speed":2},{"path":"C:\\demo\\take2.mp4","from":0,"to":6}]' --duration 30 --fps 30 --out C:\demo\joined.mp4
jiffshot-cli video export C:\demo\joined.mp4 --fps 10 --palette-size 128 --dither-mode floyd-steinberg --optimize-frames --max-bytes 500000 --out C:\demo\preview.gif
jiffshot-cli video edit C:\demo\edit.json
```

An edit plan uses the same segment, timing, audio, and overlay options as
`video join`, and lists one MP4 output plus optional GIF outputs:

```json
{
  "fps": 30,
  "duration": 30,
  "segments": [
    {"path": "take1.mp4", "from": 1, "to": 8, "speed": 2},
    {"path": "take2.mp4", "from": 0, "to": 6}
  ],
  "overlays": [
    {"text": "Final result", "x": 20, "y": 20, "from": 25, "to": 30}
  ],
  "outputs": [
    {"format": "mp4", "path": "joined.mp4"},
    {"format": "gif", "path": "preview.gif", "fps": 10, "max_width": 800}
  ]
}
```

Paths in the plan are resolved relative to the plan file. Output paths must be
distinct. A temporary intermediate MP4 is removed after the outputs are staged.
Set MP4 encoding options at the top level; per-output encoding options apply to GIFs.
GIF-only plans discard audio without requiring compatible source audio formats,
and report when source audio was omitted.

Times and speeds are seconds and playback-rate multipliers. A segment's `speed`
defaults to 1 and must be between 0.01 and 100. MP4 exports support 1..120 fps;
GIF supports 1..50 fps and defaults to 10 fps / maximum width 960. `--duration`
sets the total output length; MP4 rounds it to the nearest frame and distributes
the frame count in proportion to each segment's source duration divided by its
speed. Audio follows the same time mapping and changes pitch with playback
speed. Output MP4 frames use a constant frame rate. GIF duration is rounded to
its centisecond frame delay. GIF controls include a 2..256 color RGB palette,
`none`, `ordered`, or `floyd-steinberg` dithering, identical-frame merging and
changed-region encoding (`--optimize-frames`), and a best-effort `--max-bytes`
limit. Delta rectangles are used for opaque frames; transparency falls back to
full-frame encoding to preserve compositing. A size
limit is met by reducing width and frame rate; export fails without replacing
an existing output if the limit cannot be met at the minimum settings. The
legacy `--dither` boolean remains supported. GIF options can also be supplied
through `--args '{"max_width":800,"palette_size":128,"dither_mode":"ordered","optimize_frames":true,"max_bytes":500000}'`.
Joining re-encodes and fits source frames into the output geometry, rather than
requiring identical source resolutions. Join outputs MP4; export that MP4 to GIF
as a separate step if needed. MP4 audio is preserved when all segments share a
supported 44.1/48 kHz mono/stereo format. Mismatched, unsupported or undecodable
audio is an error unless `--mute` explicitly permits dropping it; GUI exports
retain their previous compatibility policy. GIF has no soundtrack and returns an
`audio_note` when discarding source audio. Inspect finalized metadata (`path`,
`format`, `width`, `height`, `fps`, `duration`, `audio`, `bytes`, `frames`,
`codec`, `pixel_format`, `keyframe_interval`, and `constant_frame_rate`).
Encoded codec names are reported where the platform reader exposes them;
for supported non-fragmented MP4/MOV files, `keyframe_interval` is the average
decode-time spacing of the video track's sync samples. It is omitted for
fragmented or ambiguous tracks and when fewer than two sync samples are available.
Unavailable codec details are omitted. Decoded MP4 pixel format is reported as
BGRA. `video info --exact` decodes the primary video stream to report its frame
count and constant-frame-rate status; without `--exact`, MP4 inspection does not
decode every frame and leaves those fields unavailable. Exact inspection can be
slower on long videos and does not verify audio. `video verify` decodes every frame and audio block in the
primary streams, reporting decoder failures, frame count, and whether timestamps
are constant-rate. Platform decoders may conceal some corrupt data. GIF metadata
reports GIF/indexed color and whether frame delays are uniform.

For image/document overlays such as arrows or privacy masks, create a
**transparent** annotation document (`doc new --color "#00000000"`), save it,
then add timed image overlays:

```powershell
jiffshot-cli video export C:\demo\raw.mp4 --out C:\demo\captioned.mp4 --overlays '[{"path":"C:\\demo\\caption.jsd","x":20,"y":20,"from":0,"to":5}]'
```

Image overlays load ordinary images or `.jsd`. Text captions may be specified
directly in the same JSON array:

```powershell
jiffshot-cli video export C:\demo\raw.mp4 --out C:\demo\captioned.mp4 --overlays '[{"text":"Edit the DWORD value","x":24,"y":680,"from":1.5,"to":5.5,"font":"Segoe UI","size":32,"color":"#FFFFFF","background":"#B0000000","padding":10,"fade":0.25}]'
```

`path` entries require `from` and `to`; optional `x` and `y` default to zero.
Caption entries require `text`, `from`, and `to`; their optional `font`, `size`,
`color`, `background`, `padding`, `fade`, `x`, and `y` default to Segoe UI, 28
pixels, white text, translucent black, 8 pixels, no fade, and the origin. Colors
accept `#RGB`, `#RRGGBB`, or `#AARRGGBB`. Fade is in seconds and applies at both
ends. All intervals are half-open (`from <= time < to`) on the **output**
timeline after trimming/joining by default. To anchor a caption to source time,
set `"timeline":"source"` and `"segment":N` (zero-based for `video join` or
`video edit`; use `0` for `video export`). Source captions are clipped to that
segment's trim and then mapped through its speed and any target-duration fit.
Source-caption fades follow that source timeline through clipping and retiming;
source captions blend with their clips during transitions. For `video export`
GIFs, overlays are positioned after resizing, including when markers or idle
edits are used. A `video edit` plan renders overlays on its joined MP4 canvas;
the derived GIFs scale those overlays together with the video. Text and image
positions use the respective canvas pixels; up to 256 segments and 256 total
overlays/captions are accepted.

## Reading a recording

`video frames` and `video audio` turn a recording into what an agent can read:
a few stills, their times, and where someone is talking. They use the same
platform decoders as the rest of video post-production, so no ffmpeg install
is needed.

```powershell
jiffshot-cli video frames C:\demo\raw.mp4 --sheet C:\demo\sheet.png --out C:\demo\frames
jiffshot-cli video frames C:\demo\raw.mp4 --from 10 --to 14 --fps 4 --out C:\demo\zoom
jiffshot-cli video frames C:\demo\raw.mp4 --at 12.5,13.25 --out C:\demo\moments
jiffshot-cli video frames C:\demo\raw.mp4 --count 12 --sheet C:\demo\overview.png
jiffshot-cli video audio C:\demo\raw.mp4
```

**Picking stills.** Exactly one way, scenes by default:

- `--scenes [SHARE]` keeps the first frame, then each frame where at least
  SHARE of the picture (0..1, default 0.005, i.e. 0.5%) changed from the last
  kept still. A screen recording is mostly identical frames, so this keeps
  only the moments that matter. The picture is compared on a coarse
  brightness grid, so compression noise, a moving pointer or a blinking caret
  do not count. A change is kept once the picture has been still for 0.3 s,
  so a dialog is captured after its animation and not halfway in; while the
  picture keeps changing (scrolling, typing, video) a still is kept every 2 s.
  Each still reports `changed_at` (when the change began) and `changed` (the
  share of the picture). Changes that came and went before settling, such as
  a flicker, a tooltip or a single wrong frame, keep no still but are listed
  in `brief_changes` with their `from`, `to` and peak `changed`.
- `--at 12.5` or `--at 1,4.5,12.5` keeps the frame showing at each time.
- `--fps N` samples N stills per second; with `--from`/`--to`, a dense sample
  around a moment.
- `--count N` spreads N stills evenly (the middle of N equal slices).

`--from`/`--to` limit scenes, `--fps` and `--count` to a range. A time that
lands on an already kept frame does not repeat it. `--max` caps the number of
stills (100, up to 1000): `--fps`, `--count` and `--at` fail up front when they
would exceed it, and a scene run stops at it with `"truncated":true` and a
`next_from` time to continue with `--from`.

**Outputs.** Give `--out FOLDER`, `--sheet FILE.png`, or both:

- `--out` writes `frame-0001-0.000s.png`, `frame-0002-12.480s.png`… (number,
  then source time in seconds) and `frames.json`, the same JSON as the
  command's result: the source's size, frame rate, duration and audio format,
  and for each still its `index`, `time`, `file`, `width`, `height` and, by
  pick, `requested` or `changed_at`/`changed`. Stills, the index, and any contact
  sheet are staged before publication. If publishing fails, Jiffshot restores
  the previous export or reports where it kept the recovery files if it could
  not restore them.
  A folder already holding stills or a `frames.json` from an earlier run is a
  `conflict` unless `--force`, which replaces just those files.
  `--max-width W` scales stills down (pixel-averaged, so screen text stays
  legible).
- `--sheet` lays out numbered thumbnails with their times in one PNG, with
  the file name and still count on top, to find a moment before zooming in.
  Numbers match the stills and `frames.json`. `--thumb-width` (320) and
  `--columns` (up to 6 by default) set its layout.

**Sound.** `video audio` reports `track` (whether the file has an audio
track), its `sample_rate` and `channels`, and `ranges`: the stretches with
sound, `{"from":1.2,"to":8.75,"level_db":-18.3}`, with `has_sound` and
`sound_seconds`. Levels are measured every 50 ms; the threshold is 12 dB
above the quiet parts (the 10th percentile level, `noise_floor_db`), kept
between -50 and -30 dBFS, or `--threshold-db`. Pauses under 0.5 s join two
stretches; blips under 0.2 s are ignored. It measures loudness, so it tells
when someone may be narrating but not speech from music.

**Short clips.** `record clip --window HWND --seconds 5 --out C:\demo\clip.mp4`
starts a recording, waits, and returns the finalized clip. The recorder applies
the time limit even if the CLI exits early. On Linux, use `record clip --seconds 5`
to select a source through the desktop portal. Other `record start` options
apply. A freeze or a flicker shows up in a clip
(and in `video frames`' `brief_changes`) but not in single screenshots.

## Step-by-step guides

On Windows and macOS, clicks can automatically add steps:

```powershell
jiffshot-cli steps start "How to save a file"
jiffshot-cli click --title Notepad --element File --description "Open the File menu"
jiffshot-cli click --title Notepad --element "Save as"
jiffshot-cli steps finish --out C:\demo\guide.png
```

Each click during a guide captures the display just before the click, marks it and
captions it (from `--description`, or the UI Automation name of the control). The
guide is saved as a PNG plus an editable `.jsd` beside it. On Windows and macOS,
the guide remains available if finishing fails; if the PNG was already saved but
the `.jsd` could not be written, the error names the saved image.

`steps start` returns the guide created by that request. A concurrent restart or
cancellation may change the current guide; use `steps status` to check it.

On Linux, steps are manual:

```sh
jiffshot-cli steps start "How to save a file"
jiffshot-cli steps add 120,80 --description "Open the File menu"
jiffshot-cli steps add 150,140 --description "Choose Save as"
jiffshot-cli steps finish --out guide.png
```

Each `steps add` captures a fresh portal-selected monitor or window and may ask
for desktop consent. Coordinates are pixels relative to that captured image, not
global desktop coordinates, and the description is required. `--right` changes
the marker style; it does not click. Linux does not provide automatic click or UI
element capture through these commands, and the selected screenshot source can
differ from an active recording. A step remains in the guide if adding its
recording caption fails. If the caption request times out, it may still be
recorded; inspect `steps status` before retrying a timed-out step request.

## Scripted sequences

`jiffshot-cli run demo.json` runs steps in order, stops at the first failure (unless
`continue_on_error`), then always runs `finally`:

```json
{
  "continue_on_error": false,
  "steps": [
    {"command": "focus", "args": {"process": "notepad"}},
    {"command": "record.start", "args": {"process": "notepad", "out": "C:\\demo\\a.mp4"}},
    {"argv": ["type", "Hello\n"]},
    {"sleep_ms": 500},
    {"argv": ["wait", "text", "Hello", "--process", "notepad"], "continue_on_error": true}
  ],
  "finally": [
    {"command": "record.stop"}
  ]
}
```

A step is a `command` (the dotted name `status` lists) with `args`, an `argv` array
(the words you would type after `jiffshot-cli`), or `sleep_ms`. The result reports
every step with its result or error and elapsed time; the exit code is that of the
first failure.

Scripts may declare `"version":1`. Successful steps can save their result under
`save_as`; subsequent arguments and cleanup use exact `{"$ref":"name.field"}` objects.
References preserve the JSON type, support numeric array indices, and fail loudly
on missing results/fields. No shell commands or code interpolation are performed.
Relative input/output paths (including segment/overlay paths) resolve against the
CLI's working directory.

```json
{
  "version": 1,
  "steps": [
    {"command": "doc.new", "args": {"width": 640, "height": 360}, "save_as": "image"},
    {"command": "doc.draw", "args": {"id": {"$ref": "image.id"}, "tool": "Text", "from": "20,20", "to": "620,120", "text": "Demo title"}},
    {"command": "doc.save", "args": {"id": {"$ref": "image.id"}, "out": "title.jsd"}},
    {"command": "doc.export", "args": {"id": {"$ref": "image.id"}, "out": "title.png"}}
  ],
  "finally": [
    {"command": "doc.close", "args": {"id": {"$ref": "image.id"}}}
  ]
}
```

## Driving applications for automated GUI tests

These commands let an agent drive an application without guessing coordinates:

```powershell
jiffshot-cli snapshot --title "Remote Desktop Manager" --marks --out C:\t\s1
jiffshot-cli invoke --title "Remote Desktop Manager" --automation-id AddEntryButton
jiffshot-cli wait window "New Entry" --title-exact --timeout-ms 10000
jiffshot-cli select "RDP (Microsoft Remote Desktop)" --title "New Entry" --labeled-by Type
jiffshot-cli set-value "Server 01" --title "New Entry" --labeled-by Name
$secret | jiffshot-cli set-value --title "New Entry" --automation-id Password --stdin
jiffshot-cli invoke --title "New Entry" --element OK --exact
jiffshot-cli wait window "New Entry" --gone
```

- Observe with `snapshot`, which writes `snapshot.json` and, with `--marks`,
  `marks.png`. Numbers in the image are the `mark` values in the JSON. Act on a
  number with `--mark N --marks-id ID`.
- `invoke` returns `"pending":true` when the control's handler did not return
  in time (usually a modal dialog). Follow it with `wait window` instead of
  retrying the click.
- `wait window --new` ignores the windows open when the wait starts. A window
  can open before that, so for a race-free wait, list `windows` before the
  action and pass their handles to `--exclude`.
- Secrets: use `--stdin` with `set-value`, `type` and `clipboard set`. The
  server log records only command names. `set-value` never echoes a password
  value, and types into a password field only after confirming it has focus.
- Every input command carries an `op_id` (the CLI adds one). If the reply is
  lost, `outcome OP_ID` tells whether the input was sent, so a retry never
  sends twice.
- Waits (`wait element`, `wait focus`) retry transient UI Automation errors,
  which apps that rebuild part of their tree (filtered lists) produce now and
  then, until their timeout.
- `ring start` keeps recent frames (PNG-compressed, identical frames shared)
  so a failing test can `ring save` the last minute as evidence.

Limitations: OCR reports no confidence scores (the Windows OCR engine has
none), and the control pipe is local only. Remote callers, such as Hyper-V lab
hosts, still run `jiffshot-cli` inside the guest session.

## Capability review and boundaries

The original CLI had no annotation, image-editing or video-editing commands.
The expanded surface covers ordinary automated product demos end-to-end, not
every possible desktop or professional video workflow:

| Agent need | CLI coverage / boundary |
|---|---|
| Observe and operate software | Window handles, screenshots, OCR, UI Automation elements, focus, mouse/keyboard and bounded waits. Acceptance is not proof the app processed an action; verify afterwards. |
| Record a demo | Display/window/region/desktop targets, fps, pause/resume, finalized MP4, system/mic audio, camera, cursor emphasis, click rings and runtime switches. A target window is a fixed rectangle, not a moving-window tracker. |
| Annotate during a recording | Live timed text, arrows, shapes, highlights, redaction, steps, spotlight and magnification, composited without stealing input. Blur/magnification sample each current recording frame rather than a cached screenshot. |
| Annotate screenshots / edit guides | All vector tools, editable geometry/styles, raster tools, Smart Move/Text Replace, sensitive-pattern redaction, simplify, crop/resize/rotate/flip, grouping/stacking/alignment, effects, combining/templates and image/PDF exports. |
| Finish video / animated demos | Inspect, verify, trim, speed and duration fitting, crossfade joins, idle edits, timed captions and image/document overlays, MP4/GIF exports. |
| Repeatable automation | JSON results, typed errors, ids, idempotent recording start, scripted sequencing, typed saved-result references and guaranteed cleanup execution after step failures. Scripts still run in the client, not a durable server-side job ledger. |
| Scrolling captures | Bounded vertical/horizontal scroll-and-stitch. `limited`/`stopped` reports frame/pixel/deadline truncation. Prefer content-only regions without sticky headers; a failed overlap reports an error. The cursor is restored, but the page scroll position is not. |
| Other special capture modes | Open menus can be captured with a target rectangle and delayed screenshot; freehand/multi-area compositions can be masked/combined in documents. Native interactive panoramic/two-axis capture, daily scheduling and presets are not dedicated CLI APIs. |
| Professional video timeline | No multitrack timeline, arbitrary transition effects, speed ramps, synthesized narration, subtitles/transcription, background-music mixing, camera-device selection or arbitrary codecs. Use an external media tool for these rather than assume support. |
| GUI editor/settings/sharing | Headless documents/video file editing do not expose the user's live GUI document, preferences, saved styles/presets or mail/Office/print dialogs. `open` is available for visual inspection. |
| Platform/security | Windows and macOS use the interactive user desktop; Linux capture is portal-mediated (see [Linux notes](#linux-notes) and [macOS notes](#macos-notes)). No Session-0 capture, lock-screen/UAC secure-desktop bypass or automation of protected/elevated apps beyond Windows permissions. Same-user programs are inside the control endpoint's trust boundary. |
| Safe unattended work | Target exact HWNDs and dedicated demo apps; don't type into the user's existing documents. Device warnings, OCR uncertainty and annotations must be inspected. A disconnected client does not roll back an already accepted command. |

This matrix is the coverage contract: unsupported rows are intentional boundaries,
not promises hidden behind a success response.

## Linux notes

- `jiffshot-cli` ships alongside `jiffshot` in the Linux `.tar.gz` (`bin/jiffshot-cli`),
  `.deb`, and `.rpm` (`/usr/bin/jiffshot-cli`) packages.
- The control socket is `$XDG_RUNTIME_DIR/jiffshot/control.sock`, owned by the running app.
- Linux supports `status`, `screenshot`, `ocr`, `open`, `library list|search|tag|pin`,
  `record start|clip|status|pause|resume|annotate|clear|mark|stop|cancel`, manual
  `steps start|add|status|finish|cancel`, and the shared `video` commands.
  On Linux, `record pause` toggles the pause state; `record resume` resumes or
  leaves an already-running recording unchanged. If a recording command times out,
  it may still take effect after a status check; don't blindly retry a toggle,
  marker or annotation. An explicit `record resume` can be repeated safely.
  A full recording-command queue returns an error rather than discarding the
  active recording, so the command can be retried after the queue drains.
  Screenshots and recordings go through the desktop portal, which may ask for
  consent; there is no window/element automation (Wayland forbids it).
- On Linux, `record start --max-seconds N` limits the recording after the portal
  opens, including time spent paused. Use `record stop` to collect the saved MP4
  path, even if the recorder has already stopped. If the marker sidecar
  cannot be written, the command reports the error and the saved MP4's path;
  the recording is not discarded.
- `theme status` and `theme reload` inspect or immediately re-apply the active
  desktop / Omarchy theme palette (for example from
  `~/.config/omarchy/hooks/theme-set.d/` with `jiffshot-cli --no-launch theme reload`).

## macOS notes

- `jiffshot-cli` is in `Jiffshot.app/Contents/MacOS` and talks to the running app over a
  private per-user Unix socket in the app's local-data directory; both ends verify the
  peer user.
- Window ids are Quartz window numbers rather than HWNDs; `--class` matches the
  owning application name.
- Untargeted screenshots, scrolling captures and recordings use the primary display;
  OCR and text search without a target use the whole desktop.
- The default target is the primary display.
- Positive vertical `scroll` notches scroll down;
  positive horizontal notches scroll right.
- `elements` and `--element` use the Accessibility API, and input uses Quartz events.
  Jiffshot needs Screen Recording and Accessibility permissions (and Microphone/Camera
  for those recording sources); missing permissions are reported as errors.
- Direct Office insertion is not available; use files, the clipboard or `open`.

## Tips for agents

- Look before acting (`windows`, `screenshot` then view the PNG, `ocr`, `elements`),
  act on elements or text rather than guessed coordinates, synchronize with
  `wait window`/`wait text` instead of sleeps, and verify afterwards.
- Target exact windows with `--window HWND`: many apps (Notepad, browsers, Office) open
  new documents as tabs in an existing window, which may be one the user is working in.
- Only one recording and one guide run at a time.
- Typed text is sent as Unicode, independent of the keyboard layout.
- Input goes to the interactive desktop: the user should not use the mouse and keyboard
  while a sequence runs.
