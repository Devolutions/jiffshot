//! `jiffshot-cli`: drives the running Jiffshot from scripts and AI agents.
//!
//! Every command is one request over Jiffshot's control pipe (see the
//! `jiffshot-control` crate). The result is printed to stdout as one JSON
//! object, `{"ok":true,"result":…}` or `{"ok":false,"error":{"code","message"}}`,
//! and the exit code says how it went:
//!
//! | code | meaning                                                        |
//! |------|----------------------------------------------------------------|
//! | 0    | success                                                        |
//! | 1    | the command failed (not found, conflict, internal)             |
//! | 2    | invalid usage or arguments                                     |
//! | 3    | Jiffshot is unavailable (not running and could not be started) |
//! | 4    | timed out                                                      |
//! | 5    | the target application is not responding (app_hung)            |
//!
//! When Jiffshot is not running it is started (unless `--no-launch`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use jiffshot_control::{Error, ErrorCode};
use serde_json::{json, Map, Value};

#[cfg(windows)]
const USAGE: &str = r##"jiffshot-cli: drive the running Jiffshot from scripts and AI agents

USAGE
    jiffshot-cli [GLOBAL OPTIONS] COMMAND [ARGS] [--option value]...

GLOBAL OPTIONS
    --pretty            indent the JSON output
    --timeout SECS      give up waiting for the reply after SECS (default 60)
    --no-launch         fail with exit code 3 instead of starting Jiffshot
    --args JSON         extra arguments as a JSON object (merged last)

CAPTURE
    status                                  what is running, the library folder, all commands
    monitors                                displays with their rectangles and DPI
    windows [TITLE] [--process P] [--all]   top-level windows (hwnd, title, process, rect)
    cursor                                  the pointer position
    screenshot [TARGET] [--out FILE.png] [--cursor] [--delay-ms N] [--marks]
                                            --marks numbers the window's controls in the image
    snapshot [TARGET] [--out FOLDER] [--marks] [--no-ocr] [--no-elements]
                                            screenshot + focus + windows + controls + OCR in one
    ring start [TARGET] [--seconds N] [--fps N] [--scale F]   rolling buffer of recent frames
    ring save --out FILE.mp4 [--seconds N] [--force] | ring status | ring stop
    capture scroll [TARGET] [--out FILE.png] [--horizontal] [--max-frames N]
                   [--timeout-ms N] [--settle-ms N] [--notches N]
    record start [TARGET] [--out FILE.mp4] [--fps N] [--audio none|system|mic|both]
                 [--clicks] [--highlight] [--no-cursor] [--max-seconds N] [--key ID]
    record clip [TARGET] --seconds N [--out FILE.mp4] [record start options]
                                            record N seconds, stop, return the saved clip
    record status | pause | resume
    record stop [--id ID]                   waits until the MP4 is final; returns its metadata
    record cancel [--id ID]                 stops and deletes the recording
    record options [--id ID] [--args JSON]  change camera/audio/cursor switches
    record mark [--label NAME|--discard]    mark a kept range boundary or discard boundary
    record annotate --kind JSON [--style JSON] [--duration-ms N]
    record clear [--id ID]                 clear live annotations
    steps start [TITLE] [--restart]         begin a step-by-step guide
    steps add [X,Y] [--description TEXT] [--right]
    steps status | cancel
    steps finish [--out FILE.png] [--title T] [--open]

INPUT (pointer moves glide visibly and typing is paced while recording)
    click [X,Y] [POINTER] [--right|--middle] [--double] [--no-step] [--description TEXT]
    move [X,Y] [POINTER]
    drag X1,Y1 X2,Y2 [--right]
    scroll N [POINTER] [--horizontal]       positive scrolls down (or right)
    type TEXT [TARGET] [--delay-ms N] [--stdin]   \n presses Enter, \t presses Tab
    key COMBO [TARGET] [--repeat N]         e.g. ctrl+s, alt+f4, win+r, enter, f5
    focus [TITLE] [--process P] [CONTROL]   bring a window to the front (or focus a control)

CONTROLS (UI Automation patterns, no pointer needed; need a window TARGET or --mark)
    invoke CONTROL [--wait-ms N]            press a button/menu item/link; returns "pending"
                                            when the click opened something modal; a list item
                                            is selected, not opened (use click --double)
    set-value VALUE CONTROL [--stdin] [--keyboard] [--no-verify]
                                            set an edit field (verifies it, except password fields)
    select ITEM CONTROL [--item-exact]      pick an item in a combo box or list (steps through
                                            a drop-down with the keyboard when it cannot be read)
    toggle CONTROL [--state on|off]         check/uncheck
    expand CONTROL | collapse CONTROL       tree nodes, combo boxes, menus
    focused                                 the control with keyboard focus
    clipboard set TEXT [--stdin] [--private] | clipboard get
    outcome OP_ID                           what became of an input command whose reply was lost

SEE AND WAIT
    ocr [TARGET] [--find TEXT] [MATCH] [--enhance|--no-enhance] [--within-element NAME]
    elements [TARGET] [--element N] [--automation-id ID] [--type T] [--labeled-by L]
             [--within C] [--state S] [--interactive]
             [--max N] [--max-depth N] [--include-offscreen] [--deadline-ms N]
    wait window [TITLE] [--process P] [--title-exact] [--new] [--exclude HWNDS] [--gone]
                [--timeout-ms N]
    wait text TEXT [TARGET] [MATCH] [--gone] [--timeout-ms N]
    wait element NAME [TARGET] [CONTROL] [--state S] [--gone] [--timeout-ms N]
    wait focus [NAME] [TARGET] [CONTROL] [--timeout-ms N]    until that control has focus
    wait stable [TARGET] [--quiet-ms N] [--timeout-ms N]     until the screen stops changing
    sleep MS                                pause (client side)

EDIT IMAGES AND ANNOTATIONS (document pixels, separate from open GUI documents)
    doc tools | list                      discover tools/styles/effects, or list sessions
    doc new --width W --height H [--color "#RRGGBB"]
    doc open PATH                         load an image or .jsd, returns a document id
    doc status --id ID                     objects, selection, undo/redo and dimensions
    doc draw --id ID --tool NAME --from X,Y --to X,Y [--text T] [--variant V]
             [--style JSON] [--points JSON] [--amount N]
    doc add --id ID --kind JSON [--style JSON]
    doc update --id ID --object-id N [--kind JSON] [--style JSON] [--rotation N]
    doc image PATH --id ID [--at X,Y]
    doc select --id ID --object-ids JSON   select an array of object ids
    doc action NAME --id ID                undo/redo, delete, group, stacking, transforms
    doc crop --id ID --x X --y Y --width W --height H
    doc resize --id ID --width W --height H [--canvas] [--color "#RRGGBB"]
    doc effect NAME --id ID                named effect (see doc tools)
    doc ocr | redact | simplify --id ID    OCR, sensitive-pattern redaction, UI simplification
    doc combine --document-ids JSON [--layout vertical|horizontal|grid]
                [--template NAME] [--theme NAME] [--captions] [--numbers] [--footer TEXT]
    doc save --id ID --out FILE.jsd        editable document
    doc export --id ID --out FILE          PNG/JPEG/BMP/GIF/WebP/PDF
    doc close --id ID                      release the document

EDIT VIDEO
    video info PATH [--exact]             metadata; optionally decode to count frames and check CFR
    video verify PATH                     decode every frame and report verified metadata
    video frame PATH --at N --out FILE.png
    video frames PATH [--out FOLDER] [--sheet FILE.png] [--max N] [--max-width W] [--force]
                 [--scenes [SHARE]] | [--at S[,S...]] | [--fps N] | [--count N]  [--from S --to S]
                 stills where the picture changed (default), at times, or sampled;
                 frames.json lists each still's time; --sheet makes a numbered contact sheet
    video audio PATH [--threshold-db DB]  audio track present? where is there sound?
    video export PATH --out FILE.mp4|gif [--from N] [--to N] [--duration N]
                 [--keep-marked] [--drop-discarded] [--captions-from-recording] [--mute]
                 [--idle-after N --idle-mode speed|cut] [--idle-speed N] [--min-pause N]
                 [--fps N] [--width W --height H] [--palette-size N] [--max-bytes N]
                 [--dither-mode none|ordered|floyd-steinberg] [--optimize-frames] [--overlays JSON]
    video join --segments JSON --out FILE.mp4 [--duration N] [--transition S] [--mute] [--overlays JSON]
                 [--idle-after N --idle-mode speed|cut] [--idle-speed N] [--min-pause N]
                 each segment may include "speed" (default 1)
    video edit PLAN.json                     run one JSON plan to MP4 and/or GIF

OTHER
    open [PATH]                             open a capture in the editor (or show the editor)
    quit                                    exit Jiffshot
    version | --version | -V                print CLI version without launching Jiffshot
    run FILE.json                           run a scripted sequence (see `help agent`)
    session                                 JSON-lines loop: one step per stdin line, one reply
                                            per stdout line
    call COMMAND [JSON]                     send a raw command with a JSON arguments object
    help [agent]                            this text, or the guide for AI agents

TARGET (what to capture, look at or type into)
    --screen N|primary|cursor | --desktop | --region X,Y,W,H
    --window HWND | --title TEXT | --process NAME | --class NAME   (windows come to the front
    first unless --no-activate)
    Without a target, screenshot, capture scroll and record start use the primary display;
    OCR, wait text and OCR-based pointer searches use the whole desktop.

POINTER (where to click, move or scroll; in screen pixels)
    X,Y | --text TEXT (found by OCR in TARGET) | CONTROL (UI Automation in TARGET)
    and optionally --nth N (1-based match, visual reading order), --offset DX,DY

CONTROL (which UI Automation control)
    --element NAME | --automation-id ID | --labeled-by LABEL | --mark N [--marks-id ID]
    [--type T] [--within CONTAINER] [--nth N | --unique] [--include-offscreen]
    [--deadline-ms N]    (UI Automation gives up after 15 s by default)

MATCH (how NAME/TEXT match; default: exact name first, else containing it, any case)
    --exact | --word | --regex
    --unique fails with "ambiguous" (listing the candidates) instead of taking the first
    match; set JIFFSHOT_UNIQUE=1 to make that the default.

EXIT CODES
    0 success, 1 failed, 2 invalid usage, 3 Jiffshot unavailable, 4 timed out,
    5 the target application is not responding
"##;

#[cfg(windows)]
const AGENT: &str = r#"jiffshot-cli for AI agents
=========================

Jiffshot is a Windows screen capture and recording app. jiffshot-cli lets you
screenshot, record and narrate a demo of any desktop software by driving the
mouse and keyboard yourself. It talks to the running Jiffshot (starting it if
needed) and prints exactly one JSON object per invocation on stdout:

    {"ok":true,"result":{...}}
    {"ok":false,"error":{"code":"not_found","message":"..."}}

Check "ok" (or the exit code: 0 ok, 1 failed, 2 bad usage, 3 unavailable,
4 timed out, 5 app not responding). Error codes: invalid_request, not_found,
conflict, unavailable, timeout, unsupported, transport, internal, ambiguous,
app_hung. Some errors carry "details" (ambiguous: the candidates; app_hung:
the window; a lost input reply: the op_id to pass to `outcome`). Paths in
results are absolute. Never parse stderr; it only carries diagnostics.

RECOMMENDED LOOP
1. Look before you act: `windows`, `monitors`, `screenshot --out x.png` (then
   view the PNG), `ocr --title App`, `elements --title App`.
2. Act with targets rather than guessed coordinates:
   `click --title App --element "Save"` or `click --title App --text "Next"`.
   Coordinates are absolute screen pixels; `--offset DX,DY` nudges a match.
3. Synchronize with bounded waits, never blind sleeps:
   `wait window "Settings" --timeout-ms 10000`,
   `wait text "Completed" --title App --timeout-ms 30000`.
4. Verify with another screenshot or OCR before moving on.

RECORDING A DEMO
    jiffshot-cli focus --process notepad
    jiffshot-cli record start --process notepad --out C:\demo\demo.mp4 --clicks --key demo-1
    jiffshot-cli type "Hello from an agent\n"
    jiffshot-cli key ctrl+s
    jiffshot-cli wait window "Save as" --timeout-ms 5000
    jiffshot-cli record stop

`record start` returns only once frames are flowing, so actions after it are
on video. `record stop` returns after the MP4 is finalized with its path,
size, duration and frame count. Pass `--key` (any unique string) so that
retrying a start after a lost reply does not start a second recording. While
recording, pointer moves glide (--glide-ms, default 400) and typing is paced
(--delay-ms, default 35) so viewers can follow; pass 0 to disable.
A window target records that window's rectangle at start; keep the window
still. Only one recording runs at a time (conflict otherwise).

STEP-BY-STEP GUIDES
    jiffshot-cli steps start "How to save a file"
    jiffshot-cli click --title Notepad --element File --description "Open the File menu"
    jiffshot-cli click --title Notepad --element "Save as"
    jiffshot-cli steps finish --out C:\demo\guide.png

While a guide is in progress every click adds a step (screen captured just
before the click, with the click marked). Without --description the step is
captioned from UI Automation. Use `--no-step` to click without a step and
`steps add X,Y --description ...` to add one without clicking.

SCRIPTED SEQUENCES: `jiffshot-cli run demo.json`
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
Steps take either a command (dotted name as listed by `status`) with an args
object, an argv array (the same words you would type after jiffshot-cli), or
sleep_ms. The run stops at the first failure unless continue_on_error, then
runs "finally" (use it to stop recordings). The result lists every step with
its result or error and elapsed milliseconds; the exit code is that of the
first failure.

DRIVING CONTROLS WITHOUT THE POINTER
    jiffshot-cli snapshot --title "Remote Desktop Manager" --marks --out C:\t\s1
    (view C:\t\s1\marks.png; numbers match "marks" in snapshot.json)
    jiffshot-cli invoke --mark 12 --marks-id 3
    jiffshot-cli set-value --title App --labeled-by "Name" "Server 01"
    echo $secret | jiffshot-cli set-value --title App --automation-id Password --stdin
    jiffshot-cli select "RDP (Microsoft Remote Desktop)" --title App --labeled-by Type
    jiffshot-cli toggle --title App --element "Remember me" --state on
    jiffshot-cli wait focus --title App --automation-id Password
    jiffshot-cli wait stable --title App --quiet-ms 1000
`invoke` returns {"pending":true} when the control did not return in time
(typically because it opened a modal dialog): follow with `wait window`.
A prompt the app opens after the call returned is not reported: after a
Save or OK, `wait window --exclude ...` for prompts before the next step.
On a list item, `invoke` selects it; open it with `click --double`.
`set-value` fails (conflict) when the field does not read back the value;
password fields (and fields that show only dots) are not read back
("verified":null), and --no-verify skips the check for fields that reformat
what they are given. Typing is used only once the field is confirmed
focused. Values are never logged. `focus CONTROL` fails when focus did not
move; its "element" is the control that has focus (the edit inside a
wrapper, which takes focus when the wrapper does not), "target" the one
aimed at. When a wrapper and the field inside it share an automation id, actions
take the one that supports them. A label that names several fields is
ambiguous: add --type, --within or --nth. `select` reads items inside groups
and items named after a class by their text; a drop-down that UI Automation
cannot read is stepped through with the keyboard ("method":"keyboard"):
Down to its last entry, Up to its first, then to the item, or back to the
original value when the item is missing. Items named after a class with no
readable text are read with OCR. ITEM matches containing text
("Azure" picks "Azure Cloud Services"): pass --item-exact for the exact item.
Waits retry transient UI Automation errors until their timeout.
`wait element --gone` returns at once ("window_closed":true) when the
window itself closed. Each poll searches the target window: in very large
windows, add --within PANE, --type T or --automation-id to search less.
Multiple matches are ordered top-to-bottom, left-to-right for --nth.
A window's controls include the dialogs it owns
(UI Automation lists them under it): target the dialog's own --window.
Every UI Automation call runs with a deadline: a slow or hung app yields a
timeout, partial results ("partial":true) or app_hung, never a stuck CLI.
`--unique` (or JIFFSHOT_UNIQUE=1) fails with "ambiguous" and the candidates
instead of picking the first of several matches.

LONG RUNS AND LOST REPLIES
- `jiffshot-cli session` keeps one process: write one step per line
  ({"id":1,"command":"focused"} or {"argv":["click","--element","OK"]}) and
  read one JSON reply per line; each reply has the input "line" number.
- From Windows PowerShell 5.1, never pass an empty argument or inline JSON:
  it drops the first and strips the quotes of the second. Use --op-id ID
  rather than --args, and build argument arrays without empty values.
- Input commands carry an op_id. If a reply times out, the error's details
  name it: `jiffshot-cli outcome OP_ID` says whether the input was sent.
- `ring start --title App` keeps the last minute of frames in memory;
  `ring save --out C:\t\fail.mp4` writes them when a test fails.

TIPS
- Target the exact window: list `windows` first and pass `--window HWND`.
  Many apps (Notepad, browsers, Office) open new documents as tabs in an
  existing window, so `--process` alone may pick a window the user is using.
- Windows come to the front when targeted; pass --no-activate to just look.
- OCR text matching ignores case and finds the smallest run of words; use
  --nth to pick among repeats, --word/--exact/--regex to be stricter. When
  plain OCR finds nothing, a contrast-enhanced pass retries (--no-enhance);
  "ocr_pass" says which ran: plain, enhanced or plain+enhanced. Words OCR
  runs together ("QAj11") still match "QA j11". OCR is evidence, not an
  assertion: to check a tree row or label exists, use `wait element`.
- `wait window --new` ignores windows open when the wait starts, so a window
  that opens before the wait is missed: for a race-free wait, list `windows`
  before the action and pass their handles to `--exclude H1,H2`.
  --title-exact avoids "Edit" matching "Edit Entry".
- `status` lists every command the running Jiffshot supports.
- Typed text is sent as Unicode, independent of the keyboard layout.

EDITING AND LIVE ANNOTATIONS
- `doc open screenshot.png` returns an id for a headless editable document.
  Use `doc draw --id ID --tool Arrow --from 10,20 --to 200,80` or other
  tools from `doc tools`: text, callouts, steps, shapes, pen, highlights,
  blur, pixelation, redaction, spotlight and magnification. `--style` is JSON.
  Save .jsd with `doc save`, export with `doc export`, then `doc close`.
- `record annotate --kind JSON --style JSON --duration-ms 3000` renders
  annotations into recorded frames without stealing desktop input. Coordinates
  are recording-local. A zero duration persists until `record clear`.
- `record options --args '{"microphone":false,"webcam":true}'` changes
  live switches. Start with --webcam, --webcam-corner, --webcam-size,
  --webcam-circle and --noise-gate as needed.
- `video info`, `video frame`, `video export` and `video join` edit saved
  recordings without operating the editor GUI. Seconds select trim boundaries.

READING A RECORDING (no ffmpeg needed)
    jiffshot-cli video frames C:\demo\demo.mp4 --sheet C:\demo\sheet.png --out C:\demo\frames
    jiffshot-cli video frames C:\demo\demo.mp4 --from 10 --to 14 --fps 4 --out C:\demo\zoom --force
    jiffshot-cli video audio C:\demo\demo.mp4
- `video frames` keeps the first frame and each frame where the picture
  changed and then settled (`--scenes`, the default; `--scenes 0.02` asks for
  2% of the picture to change instead of 0.5%). Look at the contact sheet
  first: its numbers match `frame-NNNN-<seconds>s.png` and `frames.json`.
  Then zoom in with `--from/--to --fps`, `--at 12.5,13` or `--count N`.
  `brief_changes` lists changes that came and went (flicker, tooltips).
  `--max-width 1280` keeps stills small; `--max` caps the count (100); a
  truncated scene run reports `next_from` to continue from.
- `video audio` says whether there is an audio track and where it has sound
  (`ranges`), so you know when someone narrates. It measures loudness; it
  does not tell speech from music.
- `record clip --window HWND --seconds 5 --out C:\demo\clip.mp4` records a
  short clip of one window and returns it once saved: useful to catch a
  freeze or flicker that single screenshots miss.
- Script steps may use `"save_as":"shot"` to retain a successful result;
  an argument `{"$ref":"shot.path"}` reuses its path with the original JSON
  type. References also work in cleanup. See docs/cli.md for full examples
  and the capability coverage/limitations.
"#;

#[cfg(target_os = "linux")]
const USAGE: &str = r##"jiffshot-cli: drive the running Jiffshot from scripts and AI agents

USAGE
    jiffshot-cli [--pretty] [--timeout SECS] [--no-launch] COMMAND [ARGS]
    jiffshot-cli help agent

AVAILABLE ON LINUX
    status                              server, library, recording and guide
    screenshot [--out FILE] [--cursor]  capture through the desktop portal
    open PATH                           open an image or project in the editor
    ocr --path IMAGE                    recognize text in an image
    library list [--limit N]            newest saved captures
    library search [QUERY] [--filter all|images|videos|pinned|tagged] [--limit N]
    library tag PATH TAGS               replace a capture's tags (comma separated)
    library pin PATH                    toggle a capture's pin
    record start [--audio none|system|microphone|both] [--fps source|15|24|30|60]
                 [--cursor] [--max-seconds N]
    record annotate --kind JSON [--style JSON] [--duration-ms N]
    record clear
    record mark --label NAME | --discard
    record clip --seconds N [record start options]   record N seconds, then stop
    record status | pause | resume | stop | cancel
    steps start [TITLE] [--restart]     begin a manual guide
    steps add X,Y --description TEXT [--right]
    steps status | cancel
    steps finish [--out FILE.png] [--title T] [--open]
    video info PATH [--exact] | verify PATH
    video frame PATH --at SECONDS --out FILE.png
    video frames PATH [--out FOLDER] [--sheet FILE.png] [--max N] [--max-width W] [--force]
                 [--scenes [SHARE]] | [--at S[,S...]] | [--fps N] | [--count N]  [--from S --to S]
                 stills where the picture changed (default), at times, or sampled;
                 frames.json lists each still's time; --sheet makes a numbered contact sheet
    video audio PATH [--threshold-db DB]  audio track present? where is there sound?
    video export PATH --out FILE.mp4|gif [--duration N] [--keep-marked] [--drop-discarded]
                 [--captions-from-recording] [--idle-after N --idle-mode speed|cut] [--overlays JSON]
    video join --segments JSON --out FILE.mp4 [--duration N] [--transition S] [--captions-from-recording]
    video edit PLAN.json                execute an edit plan
    theme status                        current color theme and resolved palette
    theme reload                        reload the active desktop or Omarchy theme
    run FILE.json                       run a scripted sequence
    call COMMAND [JSON]                 send a raw command

Screenshots and recordings use the desktop portal and may need your consent.
Each manual guide step captures a portal-selected image; X,Y are image-local
pixels and --description is required. Steps do not perform clicks.
Input-aware idle editing requires a complete native X11 input history.

EXIT CODES
    0 success, 1 failed, 2 invalid usage, 3 unavailable, 4 timed out
"##;

#[cfg(target_os = "linux")]
const AGENT: &str = r#"jiffshot-cli on Linux prints one JSON object per command:
    {"ok":true,"result":{...}}
    {"ok":false,"error":{"code":"...","message":"..."}}

Use `status` to discover available commands. The control socket lives in
$XDG_RUNTIME_DIR/jiffshot and only the same user can connect to it.
Native X11 recordings can retain input timing for conservative idle edits;
Wayland recordings have incomplete input histories and cannot use idle editing.
Guide steps require image-local coordinates and an explicit description. Each
step opens the desktop portal and does not click or identify UI elements.
"#;

#[cfg(target_os = "macos")]
const USAGE: &str = r##"jiffshot-cli: drive the running Jiffshot from scripts and AI agents

USAGE
    jiffshot-cli [--pretty] [--timeout SECS] [--no-launch] COMMAND [ARGS]
    jiffshot-cli help agent

AVAILABLE ON MACOS
    status                              server and currently available commands
    monitors                            displays and their rectangles
    windows [--title TEXT]              on-screen and identifiable off-screen windows
    elements [TARGET] [--name N] [--type T] [--max N]
    cursor                              current pointer position
    screenshot [TARGET] [--out FILE.png] [--cursor] [--delay-ms N]
    capture scroll [TARGET] [--out FILE.png] [--horizontal] [--max-frames N]
                   [--timeout-ms N] [--settle-ms N] [--notches N]
    ocr [TARGET] [--find TEXT]          recognize visible text
    focus [TARGET]                      bring a window to the front
    wait window | text ...              wait for a window or text
    record start [TARGET] [--out FILE.mp4] [--fps N] [--audio none|system|mic|both]
                 [--clicks] [--highlight] [--no-cursor] [--max-seconds N] [--key ID]
    record clip [TARGET] --seconds N [--out FILE.mp4] [record start options]
    record status | pause | resume
    record stop | cancel [--id ID]
    record options [--id ID] [--args JSON]
    record annotate --kind JSON [--style JSON] [--duration-ms N]
    record mark [--label NAME|--discard]
    record clear [--id ID]
    steps status | start | add | finish | cancel
    click [X,Y] [--text TEXT|--element NAME] [--right|--middle] [--double] [--no-step]
    move [X,Y] [--text TEXT|--element NAME]
    drag X1,Y1 X2,Y2 [--right]         drag with a mouse button
    scroll N [X,Y] [--horizontal]      positive scrolls down (or right)
    type TEXT [TARGET] [--delay-ms N]  type Unicode text
    key COMBO [TARGET] [--repeat N]    e.g. cmd+s, ctrl+shift+a, enter
    video info PATH [--exact] | verify | frame | export | join | edit ...
    video frames PATH [--out FOLDER] [--sheet FILE.png] [--max N] [--max-width W] [--force]
                 [--scenes [SHARE]] | [--at S[,S...]] | [--fps N] | [--count N]  [--from S --to S]
                 stills where the picture changed (default), at times, or sampled;
                 frames.json lists each still's time; --sheet makes a numbered contact sheet
    video audio PATH [--threshold-db DB]  audio track present? where is there sound?
    open [PATH]                         open a file, or show the editor
    quit                                request a graceful exit
    doc tools | list                    discover tools or list document sessions
    doc new --width W --height H [--color "#RRGGBB"]
    doc open PATH                       load an image or editable .jsd
    doc status --id ID                  document size, objects and undo/redo
    doc draw --id ID --tool NAME --from X,Y --to X,Y [--text T] [--style JSON]
    doc add | update | image | select | action | crop | resize | effect --id ID ...
    doc ocr | redact | simplify --id ID
    doc combine --document-ids JSON [--layout vertical|horizontal|grid]
    doc save --id ID --out FILE.jsd     save an editable document
    doc export --id ID --out FILE       export a flattened image or PDF
    doc close --id ID                   release a document session
    run FILE.json                       run a scripted sequence
    call COMMAND [JSON]                 send a raw command and JSON arguments
    sleep MS                            pause on the client

TARGET selects --region X,Y,W,H, --screen INDEX|primary|cursor, --desktop,
or a window using --window ID, --title TEXT, --process NAME or --class NAME.
Without a target, screenshot, capture scroll and record start use the primary
display; OCR, wait text and OCR-based pointer searches use the whole desktop.
Use --screen cursor for the display under the pointer.
Window capture activates the window unless --no-activate is set. Input requires
Accessibility permission; when a window is named, typing stops if it loses focus.
Off-screen windows require Accessibility and unambiguous identity; `windows`
reports omitted candidates. A minimized window is restored before activation;
--no-activate refuses off-screen windows.
For click, move and scroll, explicit coordinates take precedence over a window
selector: that window is not activated or checked. Use --text or --element with
a window to target it instead.
Element targeting requires a named window. Enumeration omits editable text
values and labels, reports `truncated` when bounded, and returns `enabled: null`
when an app does not expose that state. Core Graphics does not acknowledge
whether another app accepted a posted event. `status` lists available commands.

EXIT CODES
    0 success, 1 failed, 2 invalid usage, 3 unavailable, 4 timed out
"##;

#[cfg(target_os = "macos")]
const AGENT: &str = r#"jiffshot-cli on macOS prints one JSON object per command:
    {"ok":true,"result":{...}}
    {"ok":false,"error":{"code":"...","message":"..."}}

Use `status` to discover available commands. Capture, OCR and recording accept
regions, displays, the desktop or windows. Untargeted screenshots, scrolling
captures and recordings use the primary display; OCR, wait text and text-based
pointer searches use the desktop. Use `--screen cursor` for the display under
the pointer. Identifiable minimized and hidden
windows can be activated with Accessibility permission; `windows` reports
omitted off-screen candidates. `record start` waits for
the first frame; `record stop` finalizes the MP4. Pass `--key` to make retries
of a start idempotent. Live annotations use recording-pixel coordinates.
Use `elements --title APP` to inspect Accessibility controls and
`click --title APP --element NAME` to target one. Editable text values and
labels are omitted; `truncated` reports a bounded inventory and `enabled` can
be null. Explicit click, move and scroll coordinates override window selectors;
the window is not activated or checked. Input requires Accessibility permission;
a targeted keyboard sequence stops if its window loses focus. Posted input is
not acknowledged by its target.
Headless `doc` sessions support editable annotations, saving .jsd and flattened
export. `run FILE.json` supports scripted steps, typed result references and a
`finally` section. `capture scroll` stitches overlapping frames and reports
whether it stopped at the end or at a frame, time or pixel limit. It needs both
Screen Recording and Accessibility permission.
"#;

/// Options that take no value.
const FLAGS: &[&str] = &[
    "desktop",
    "no-activate",
    "cursor",
    "no-cursor",
    "clicks",
    "highlight",
    "right",
    "middle",
    "double",
    "open",
    "restart",
    "gone",
    "horizontal",
    "all",
    "step",
    "no-step",
    "canvas",
    "webcam",
    "webcam-circle",
    "noise-gate",
    "mute",
    "optimize-frames",
    "keep-marked",
    "drop-discarded",
    "captions-from-recording",
    "dither",
    "exact",
    "discard",
    "shift",
    "ctrl",
    "alt",
    "captions",
    "numbers",
    "regex",
    "word",
    "unique",
    "enhance",
    "no-enhance",
    "include-offscreen",
    "keyboard",
    "new",
    "title-exact",
    "marks",
    "stdin",
    "private",
    "item-exact",
    "interactive",
    "no-ocr",
    "no-elements",
    "force",
    "no-verify",
];

/// Options holding paths, made absolute against the caller's directory
/// (Jiffshot runs elsewhere).
const PATHS: &[&str] = &["out", "path", "plan", "sheet"];

/// Options that are flags alone but take a number when one follows
/// (`--scenes` or `--scenes 0.02`).
const OPTIONAL_NUMBERS: &[&str] = &["scenes"];
const JSON_OPTIONS: &[&str] = &[
    "kind",
    "style",
    "points",
    "object-ids",
    "document-ids",
    "segments",
    "overlays",
    "outputs",
];

/// What each command's positional arguments mean. A trailing `*` joins the
/// rest with spaces.
const POSITIONALS: &[(&str, &[&str])] = &[
    ("windows", &["title"]),
    ("screenshot", &[]),
    ("record.start", &[]),
    ("record.clip", &[]),
    ("steps.start", &["title*"]),
    ("steps.add", &["at"]),
    ("click", &["at"]),
    ("move", &["at"]),
    ("drag", &["from", "to"]),
    ("scroll", &["amount", "at"]),
    ("type", &["text*"]),
    ("key", &["keys"]),
    ("focus", &["title*"]),
    ("ocr", &[]),
    ("elements", &[]),
    ("wait.window", &["title*"]),
    ("wait.text", &["text*"]),
    ("open", &["path"]),
    ("library.search", &["query"]),
    ("library.tag", &["path", "tags"]),
    ("library.pin", &["path"]),
    ("doc.open", &["path"]),
    ("doc.image", &["path"]),
    ("doc.action", &["name"]),
    ("doc.effect", &["name*"]),
    ("video.info", &["path"]),
    ("video.verify", &["path"]),
    ("video.frame", &["path"]),
    ("video.frames", &["path"]),
    ("video.audio", &["path"]),
    ("video.export", &["path"]),
    ("video.edit", &["plan"]),
    ("invoke", &[]),
    ("set-value", &["value*"]),
    ("select", &["item*"]),
    ("toggle", &[]),
    ("expand", &[]),
    ("collapse", &[]),
    ("clipboard.set", &["text*"]),
    ("clipboard.get", &[]),
    ("focused", &[]),
    ("snapshot", &[]),
    ("wait.element", &["element*"]),
    ("wait.focus", &["element*"]),
    ("wait.stable", &[]),
    ("ring.start", &[]),
    ("ring.status", &[]),
    ("ring.save", &[]),
    ("ring.stop", &[]),
    ("outcome", &["op_id"]),
];

/// Command groups written as two words (`record start`).
const GROUPS: &[&str] = &[
    "record",
    "steps",
    "wait",
    "doc",
    "video",
    "capture",
    "library",
    "theme",
    "clipboard",
    "ring",
];

/// Commands whose text may come from stdin (`--stdin`), and the argument it fills.
const STDIN_TEXT: &[(&str, &str)] = &[
    ("type", "text"),
    ("set-value", "value"),
    ("clipboard.set", "text"),
];

/// Commands that send input: they carry an `op_id` so a lost reply can be
/// followed up with `outcome`.
#[cfg(windows)]
const INPUT_COMMANDS: &[&str] = &[
    "click",
    "move",
    "drag",
    "scroll",
    "type",
    "key",
    "focus",
    "invoke",
    "set-value",
    "select",
    "toggle",
    "expand",
    "collapse",
];

/// Commands that pick one control or text match, where `JIFFSHOT_UNIQUE=1`
/// turns "first match" into "fail when ambiguous".
#[cfg(windows)]
const SELECTING_COMMANDS: &[&str] = &[
    "click",
    "move",
    "scroll",
    "focus",
    "invoke",
    "set-value",
    "select",
    "toggle",
    "expand",
    "collapse",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Globals {
    pretty: bool,
    timeout: Option<Duration>,
    no_launch: bool,
}

#[derive(Debug, PartialEq)]
enum Action {
    Help(String),
    Version,
    Sleep(u64),
    Run(PathBuf),
    Session,
    Call {
        command: String,
        args: Map<String, Value>,
    },
}

fn usage(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidRequest, message)
}

type GlobalArguments = (Globals, Vec<String>, Map<String, Value>);

/// Splits off the global options anywhere on the line.
fn globals(argv: &[String]) -> Result<GlobalArguments, Error> {
    let mut g = Globals::default();
    let mut rest = Vec::new();
    let mut extra = Map::new();
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        // Like every other option, the valued globals also take `--name=value`.
        let (name, inline) = match a.split_once('=') {
            Some((name, v)) if matches!(name, "--timeout" | "--args") => (name, Some(v)),
            _ => (a.as_str(), None),
        };
        match name {
            "--pretty" => g.pretty = true,
            "--no-launch" => g.no_launch = true,
            "--timeout" => {
                let v = inline
                    .or_else(|| it.next().map(String::as_str))
                    .ok_or_else(|| usage("--timeout needs a number of seconds"))?;
                let secs: f64 = v
                    .parse()
                    .ok()
                    .filter(|s: &f64| s.is_finite() && *s > 0.0)
                    .ok_or_else(|| {
                        usage(format!("--timeout must be positive seconds, not {v:?}"))
                    })?;
                g.timeout = Some(
                    Duration::try_from_secs_f64(secs)
                        .map_err(|_| usage("--timeout is outside the supported duration range"))?,
                );
            }
            "--args" => {
                let v = inline
                    .or_else(|| it.next().map(String::as_str))
                    .ok_or_else(|| usage("--args needs a JSON object"))?;
                match serde_json::from_str(v) {
                    Ok(Value::Object(m)) => extra.extend(m),
                    _ => return Err(usage("--args must be a JSON object")),
                }
            }
            _ => rest.push(a.clone()),
        }
    }
    Ok((g, rest, extra))
}

/// Parses a command line (without the global options).
fn parse(words: &[String], cwd: &Path) -> Result<Action, Error> {
    let Some(first) = words.first() else {
        return Ok(Action::Help(String::new()));
    };
    let mut rest = &words[1..];
    let command = match first.as_str() {
        "help" | "--help" | "-h" | "/?" => {
            return Ok(Action::Help(rest.first().cloned().unwrap_or_default()));
        }
        "--help-agent" => return Ok(Action::Help("agent".into())),
        "version" | "--version" | "-V" => {
            if !rest.is_empty() {
                return Err(usage("version takes no arguments"));
            }
            return Ok(Action::Version);
        }
        flag if flag.starts_with('-') => {
            return Err(usage(format!("unknown option {flag:?}; see --help")));
        }
        "sleep" => {
            let ms = rest
                .first()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| usage("sleep needs milliseconds"))?;
            return Ok(Action::Sleep(ms));
        }
        "session" => {
            if !rest.is_empty() {
                return Err(usage(
                    "session takes no arguments; send JSON lines on stdin",
                ));
            }
            return Ok(Action::Session);
        }
        "run" => {
            let [file] = rest else {
                return Err(usage("run needs one script file"));
            };
            return Ok(Action::Run(cwd.join(file)));
        }
        "call" => {
            let command = rest
                .first()
                .ok_or_else(|| usage("call needs a command"))?
                .clone();
            let args = match rest.get(1) {
                None => Map::new(),
                Some(s) => match serde_json::from_str(s) {
                    Ok(Value::Object(m)) => m,
                    _ => return Err(usage("call's arguments must be a JSON object")),
                },
            };
            return Ok(Action::Call { command, args });
        }
        group if GROUPS.contains(&group) => {
            let sub = rest
                .first()
                .filter(|s| !s.starts_with("--"))
                .ok_or_else(|| usage(format!("{group} needs a subcommand; see help")))?;
            rest = &rest[1..];
            format!("{group}.{sub}")
        }
        other => other.to_string(),
    };

    let slots = POSITIONALS
        .iter()
        .find(|(c, _)| *c == command)
        .map_or(&[][..], |(_, s)| *s);
    let mut args = Map::new();
    let mut positional = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let word = &rest[i];
        i += 1;
        let Some(option) = word.strip_prefix("--").filter(|o| !o.is_empty()) else {
            positional.push(word.clone());
            continue;
        };
        let (name, inline) = match option.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (option, None),
        };
        if name == "no-step" {
            args.insert("step".into(), json!(false));
            continue;
        }
        let key = name.replace('-', "_");
        let value = match inline {
            Some(v) => json!(v),
            None if FLAGS.contains(&name) => json!(true),
            None if OPTIONAL_NUMBERS.contains(&name) => {
                match rest.get(i).filter(|v| v.parse::<f64>().is_ok()) {
                    Some(v) => {
                        i += 1;
                        json!(v)
                    }
                    None => json!(true),
                }
            }
            None => {
                let v = rest
                    .get(i)
                    .ok_or_else(|| usage(format!("--{name} needs a value")))?;
                i += 1;
                json!(v)
            }
        };
        let value = if JSON_OPTIONS.contains(&name) {
            serde_json::from_str(
                value
                    .as_str()
                    .ok_or_else(|| usage(format!("--{name} needs JSON")))?,
            )
            .map_err(|e| usage(format!("--{name}: {e}")))?
        } else {
            value
        };
        args.insert(key, value);
    }

    let mut slot = slots.iter();
    let mut words = positional.into_iter();
    while let Some(word) = words.next() {
        let Some(s) = slot.next() else {
            return Err(usage(format!("unexpected argument {word:?} for {command}")));
        };
        let value = match s.strip_suffix('*') {
            Some(_) => std::iter::once(word)
                .chain(words.by_ref())
                .collect::<Vec<_>>()
                .join(" "),
            None => word,
        };
        args.insert(s.trim_end_matches('*').to_string(), json!(value));
    }

    for key in PATHS {
        if let Some(Value::String(p)) = args.get(*key) {
            args.insert(key.to_string(), json!(cwd.join(p).to_string_lossy()));
        }
    }
    Ok(Action::Call { command, args })
}

/// How long to wait for a command's reply by default.
fn default_timeout(command: &str, args: &Map<String, Value>) -> Duration {
    let ms = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
    };
    // UI Automation work is bounded by deadline_ms (15 s by default).
    let deadline = Duration::from_millis(ms("deadline_ms").unwrap_or(15_000.0) as u64);
    match command {
        "wait.window" | "wait.text" | "wait.element" | "wait.focus" => {
            Duration::from_millis(ms("timeout_ms").unwrap_or(10_000.0) as u64)
                + Duration::from_secs(15)
        }
        "wait.stable" => {
            Duration::from_millis(ms("timeout_ms").unwrap_or(15_000.0) as u64)
                + Duration::from_secs(15)
        }
        "elements" | "invoke" | "set-value" | "toggle" | "expand" | "collapse" | "focused"
        | "click" | "move" | "focus" | "scroll" | "ocr" => {
            (deadline + Duration::from_secs(15)).max(Duration::from_secs(60))
        }
        // Selecting may expand a list, or step through a drop-down it cannot read.
        "select" => (deadline + Duration::from_secs(45)).max(Duration::from_secs(60)),
        "snapshot" => deadline + Duration::from_secs(60),
        "ring.save" => Duration::from_secs(300),
        "capture.scroll" => {
            Duration::from_millis(ms("timeout_ms").unwrap_or(30_000.0) as u64)
                + Duration::from_secs(15)
        }
        // The server sleeps the requested delay before capturing.
        "screenshot" => {
            Duration::from_millis(ms("delay_ms").unwrap_or(0.0) as u64) + Duration::from_secs(60)
        }
        // Typing is paced per character (35 ms by default while recording).
        "type" => {
            let characters = args
                .get("text")
                .and_then(Value::as_str)
                .map_or(0, |text| text.chars().count());
            Duration::from_millis(ms("delay_ms").unwrap_or(35.0) as u64)
                .saturating_mul(u32::try_from(characters).unwrap_or(u32::MAX))
                .saturating_add(Duration::from_secs(60))
        }
        "video.info" if args.get("exact").is_some_and(|value| !value.is_null()) => {
            Duration::from_secs(300)
        }
        "record.stop" | "record.cancel" | "steps.finish" | "video.export" | "video.join"
        | "video.edit" | "video.verify" | "video.frames" | "video.audio" => {
            Duration::from_secs(300)
        }
        _ => Duration::from_secs(60),
    }
}

/// The Jiffshot executable to start: `JIFFSHOT_EXE`, or the one beside this.
fn jiffshot_exe() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("JIFFSHOT_EXE") {
        return Some(PathBuf::from(p));
    }
    #[cfg(windows)]
    let name = "jiffshot.exe";
    #[cfg(target_os = "macos")]
    let name = "jiffshot";
    #[cfg(target_os = "linux")]
    let name = "jiffshot";
    let beside = std::env::current_exe().ok()?.with_file_name(name);
    beside.exists().then_some(beside)
}

/// A detached process started without inheriting any of this process's handles.
///
/// `std::process::Command` always lets the child inherit every inheritable handle,
/// including the stdout/stderr pipes this CLI received from its caller. Jiffshot
/// keeps running after the CLI exits, so it would hold those pipes open and a caller
/// reading the CLI's output (`$(jiffshot-cli ...)`, a pipe, `subprocess.run` with
/// captured output) would wait until Jiffshot quits.
#[cfg(windows)]
struct Detached(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
fn resolve_executable(exe: &Path) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::{
        GetSystemDirectoryW, GetWindowsDirectoryW,
    };

    fn windows_directory(
        get_directory: unsafe extern "system" fn(*mut u16, u32) -> u32,
    ) -> std::io::Result<PathBuf> {
        let mut buffer = vec![0u16; 260];
        loop {
            // SAFETY: the buffer is writable and its length fits in a u32.
            let len = unsafe { get_directory(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
            if len == 0 {
                return Err(std::io::Error::last_os_error());
            }
            if len < buffer.len() {
                return Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])));
            }
            buffer.resize(len, 0);
        }
    }

    fn exists(path: &Path) -> bool {
        // As with Command, an inaccessible search candidate does not stop PATH lookup.
        std::fs::symlink_metadata(path).is_ok()
    }

    let name = exe.as_os_str().as_encoded_bytes();
    if name.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "program path has no file name",
        ));
    }
    if exe
        .parent()
        .is_some_and(|parent| parent.as_os_str().is_empty())
    {
        let mut filename = exe.as_os_str().to_os_string();
        if !name.contains(&b'.') {
            filename.push(".exe");
        }
        let mut directories = vec![
            std::env::current_exe()?.with_file_name(""),
            windows_directory(GetSystemDirectoryW)?,
            windows_directory(GetWindowsDirectoryW)?,
        ];
        if let Some(path) = std::env::var_os("PATH") {
            directories
                .extend(std::env::split_paths(&path).filter(|dir| !dir.as_os_str().is_empty()));
        }
        for dir in directories {
            let candidate = dir.join(&filename);
            if exists(&candidate) {
                return Ok(candidate);
            }
        }
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "program not found",
        ));
    }

    if !name
        .get(name.len().saturating_sub(4)..)
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".exe"))
    {
        let mut with_suffix = exe.as_os_str().to_os_string();
        with_suffix.push(".exe");
        let with_suffix = PathBuf::from(with_suffix);
        if exists(&with_suffix) {
            return Ok(with_suffix);
        }
    }
    Ok(exe.to_path_buf())
}

#[cfg(windows)]
impl Detached {
    /// Starts `exe` with `args` (each quoted), detached and in its own process group.
    ///
    /// When `exe` is a signed installation with `uiAccess="true"` in its
    /// manifest, Windows blocks direct `CreateProcessW` from a standard token
    /// with `ERROR_ELEVATION_REQUIRED` (740) and requires `ShellExecuteExW` so
    /// the AppInfo service can verify the signature and path and grant the
    /// UIAccess token without prompting.
    fn spawn(exe: &Path, args: &[&str]) -> std::io::Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ELEVATION_REQUIRED};
        use windows_sys::Win32::System::Threading::{
            CreateProcessW, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, PROCESS_INFORMATION,
            STARTUPINFOW,
        };

        let wide = |text: &std::ffi::OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
        let resolved = resolve_executable(exe)?;
        let application = wide(resolved.as_os_str());
        let mut line = vec![b'"' as u16];
        line.extend(exe.as_os_str().encode_wide());
        line.push(b'"' as u16);
        for arg in args {
            line.extend(format!(" \"{arg}\"").encode_utf16());
        }
        line.push(0);
        // SAFETY: plain data; zero is a valid starting value.
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        // SAFETY: plain data, filled in by CreateProcessW.
        let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: both strings are NUL-terminated and outlive the call; the command
        // line is writable as CreateProcessW requires; bInheritHandles is FALSE.
        let created = unsafe {
            CreateProcessW(
                application.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
                std::ptr::null(),
                std::ptr::null(),
                &startup,
                &mut process,
            )
        };
        if created == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) {
                return Self::spawn_via_shell(&application, args);
            }
            return Err(err);
        }
        // SAFETY: the thread handle was returned to us and is not used.
        unsafe { CloseHandle(process.hThread) };
        Ok(Self(process.hProcess))
    }

    fn spawn_via_shell(application: &[u16], args: &[&str]) -> std::io::Result<Self> {
        use windows_sys::Win32::UI::Shell::{
            ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let params: Vec<u16> = args
            .iter()
            .map(|arg| format!("\"{arg}\""))
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: plain data, zero-initialized with cbSize set.
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI;
        info.lpVerb = verb.as_ptr();
        info.lpFile = application.as_ptr();
        info.lpParameters = if args.is_empty() {
            std::ptr::null()
        } else {
            params.as_ptr()
        };
        info.nShow = SW_SHOWNORMAL as i32;
        // SAFETY: all referenced UTF-16 buffers are NUL-terminated and live across the call.
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(info.hProcess))
    }

    /// How the process ended, once it has.
    fn exit_status(&self) -> Option<String> {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

        if self.0.is_null() {
            return Some("started without process handle".to_string());
        }
        // SAFETY: the process handle is owned by self.
        if unsafe { WaitForSingleObject(self.0, 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: as above; code is a valid out pointer.
        unsafe { GetExitCodeProcess(self.0, &mut code) };
        Some(format!("exit code: {code}"))
    }
}

#[cfg(windows)]
impl Drop for Detached {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the process handle is owned by self and closed once.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

/// Starts Jiffshot and waits until it answers.
fn launch() -> Result<(), Error> {
    let exe = jiffshot_exe().ok_or_else(|| {
        Error::new(ErrorCode::Unavailable, "Jiffshot is not running and its executable was not found beside jiffshot-cli (set JIFFSHOT_EXE)")
    })?;
    eprintln!("jiffshot-cli: starting {}", exe.display());
    let cannot_start = |e: std::io::Error| {
        Error::new(
            ErrorCode::Unavailable,
            format!("cannot start {}: {e}", exe.display()),
        )
    };
    #[cfg(windows)]
    let child = Detached::spawn(&exe, &["--background"]).map_err(cannot_start)?;
    #[cfg(not(windows))]
    let mut child = {
        let mut command = std::process::Command::new(&exe);
        #[cfg(target_os = "macos")]
        command.arg("--background");
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(cannot_start)?
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut exited: Option<Instant> = None;
    loop {
        match jiffshot_control::call("status", json!({}), Duration::from_secs(5)) {
            Ok(_) => return Ok(()),
            Err(e) if e.code != ErrorCode::Unavailable => return Err(e),
            Err(_) => {}
        }
        // An exiting launch may have handed over to an instance that is still
        // starting; give that a moment before giving up.
        #[cfg(windows)]
        let ended = child.exit_status();
        #[cfg(not(windows))]
        let ended = child
            .try_wait()
            .ok()
            .flatten()
            .map(|status| status.to_string());
        if let Some(status) = ended {
            if exited.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) {
                return Err(Error::new(
                    ErrorCode::Unavailable,
                    format!("Jiffshot exited ({status}) without answering"),
                ));
            }
        }
        if Instant::now() > deadline {
            return Err(Error::new(
                ErrorCode::Unavailable,
                "Jiffshot started but did not answer within 30 s",
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Sends one command, starting Jiffshot first when it is not running.
fn call(command: &str, mut args: Map<String, Value>, g: &Globals) -> Result<Value, Error> {
    if command == "record.clip" {
        return record_clip(args, g);
    }
    absolute_paths(
        &mut args,
        &std::env::current_dir().map_err(|e| usage(format!("current directory: {e}")))?,
    );
    #[cfg(windows)]
    let op_id = prepare_windows_call(command, &mut args, std::env::var_os("JIFFSHOT_UNIQUE"));
    let timeout = g.timeout.unwrap_or_else(|| default_timeout(command, &args));
    let result = send(command, args, timeout, g);
    #[cfg(windows)]
    let result = result.map_err(|e| with_op_id(e, op_id));
    result
}

/// `record clip`: records for `--seconds`, then stops and returns the saved
/// clip, in one command. The other options are `record start`'s.
fn record_clip(mut args: Map<String, Value>, g: &Globals) -> Result<Value, Error> {
    let seconds = args
        .remove("seconds")
        .and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()))
        .filter(|s| (0.001..=3600.0).contains(s))
        .ok_or_else(|| usage("record clip needs --seconds between 0.001 and 3600"))?;
    if args.contains_key("max_seconds") {
        return Err(usage("record clip sets its length with --seconds"));
    }
    args.insert("max_seconds".into(), json!(seconds));
    let started = call("record.start", args, g)?;
    let deadline = Instant::now() + Duration::from_secs_f64(seconds + 30.0);
    std::thread::sleep(Duration::from_secs_f64(seconds));
    while Instant::now() < deadline {
        let status = call("record.status", Map::new(), g)?;
        #[cfg(target_os = "linux")]
        if status["id"] != started["id"] {
            break;
        }
        if status["active"] != json!(true) || status["ended"] == json!(true) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let stop = Map::new();
    #[cfg(target_os = "linux")]
    let stop = started
        .get("id")
        .map_or(stop, |id| Map::from_iter([("id".to_owned(), id.clone())]));
    let mut stopped = call("record.stop", stop, g)?;
    if let Value::Object(fields) = &mut stopped {
        fields.insert("requested_seconds".into(), json!(seconds));
        if let Some(target) = started.get("target") {
            fields.entry("target").or_insert_with(|| target.clone());
        }
    }
    Ok(stopped)
}

/// Adds an `op_id` to input commands (returned so a lost reply can be
/// traced) and, when `unique` is 1, asks selecting commands to fail on
/// ambiguous matches.
#[cfg(windows)]
fn prepare_windows_call(
    command: &str,
    args: &mut Map<String, Value>,
    unique: Option<std::ffi::OsString>,
) -> Option<String> {
    let names_one = ["element", "automation_id", "labeled_by", "text"]
        .iter()
        .any(|k| args.contains_key(*k));
    if unique.is_some_and(|v| v == "1")
        && SELECTING_COMMANDS.contains(&command)
        && names_one
        && !args.contains_key("nth")
        && !args.contains_key("unique")
    {
        args.insert("unique".into(), json!(true));
    }
    if !INPUT_COMMANDS.contains(&command) {
        return None;
    }
    if let Some(Value::String(id)) = args.get("op_id") {
        return Some(id.clone());
    }
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let id = format!(
        "cli-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    args.insert("op_id".into(), json!(id));
    Some(id)
}

/// When an input command's reply was lost, says how to learn what happened.
#[cfg(windows)]
fn with_op_id(e: Error, op_id: Option<String>) -> Error {
    match op_id {
        Some(id)
            if matches!(e.code, ErrorCode::Timeout | ErrorCode::Transport)
                && e.details.is_none() =>
        {
            let hint = format!("the input may have been sent; run `jiffshot-cli outcome {id}`");
            e.with_details(json!({ "op_id": id, "hint": hint }))
        }
        _ => e,
    }
}

fn send(
    command: &str,
    args: Map<String, Value>,
    timeout: Duration,
    g: &Globals,
) -> Result<Value, Error> {
    let args = Value::Object(args);
    match jiffshot_control::call(command, args.clone(), timeout) {
        Err(e) if e.code == ErrorCode::Unavailable && command == "quit" => {
            Ok(json!({ "running": false }))
        }
        Err(e) if e.code == ErrorCode::Unavailable && !g.no_launch => {
            launch()?;
            jiffshot_control::call(command, args, timeout)
        }
        other => other,
    }
}
fn absolute_paths(args: &mut Map<String, Value>, cwd: &Path) {
    for key in PATHS {
        if let Some(Value::String(p)) = args.get(*key) {
            args.insert((*key).to_string(), json!(cwd.join(p)));
        }
    }
    for key in ["segments", "overlays", "outputs"] {
        if let Some(Value::Array(items)) = args.get_mut(key) {
            for item in items {
                if let Some(fields) = item.as_object_mut() {
                    absolute_paths(fields, cwd);
                }
            }
        }
    }
}

/// Exact reference objects preserve JSON types and never interpolate code.
fn resolve_refs(value: &Value, bindings: &Map<String, Value>) -> Result<Value, Error> {
    match value {
        Value::Object(fields) if fields.contains_key("$ref") => {
            if fields.len() != 1 {
                return Err(usage("a $ref object must have exactly one field"));
            }
            let reference = fields["$ref"]
                .as_str()
                .ok_or_else(|| usage("$ref must be text"))?;
            let mut parts = reference.split('.');
            let name = parts.next().ok_or_else(|| usage("empty reference"))?;
            let mut result = bindings
                .get(name)
                .ok_or_else(|| usage(format!("no saved result {name:?}")))?;
            for field in parts {
                result = match result {
                    Value::Array(items) => field.parse::<usize>().ok().and_then(|i| items.get(i)),
                    Value::Object(fields) => fields.get(field),
                    _ => None,
                }
                .ok_or_else(|| usage(format!("reference {reference:?} does not exist")))?;
            }
            Ok(result.clone())
        }
        Value::Object(fields) => fields
            .iter()
            .map(|(k, v)| Ok((k.clone(), resolve_refs(v, bindings)?)))
            .collect::<Result<Map<String, Value>, Error>>()
            .map(Value::Object),
        Value::Array(items) => items
            .iter()
            .map(|v| resolve_refs(v, bindings))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        _ => Ok(value.clone()),
    }
}

fn bound_step(
    step: &Value,
    bindings: &mut Map<String, Value>,
    g: &Globals,
    cwd: &Path,
) -> (Value, Option<Error>) {
    let resolved = match resolve_refs(step, bindings) {
        Ok(step) => step,
        Err(error) => {
            return (
                json!({"command":step.get("command"),"ok":false,"error":error_json(&error),"ms":0}),
                Some(error),
            );
        }
    };
    let (entry, error) = run_step(&resolved, g, cwd);
    if error.is_none() {
        if let Some(name) = step.get("save_as").and_then(Value::as_str) {
            bindings.insert(name.to_owned(), entry["result"].clone());
        }
    }
    (entry, error)
}
fn error_json(e: &Error) -> Value {
    let mut out = json!({ "code": e.code.as_str(), "message": e.message });
    if let Some(details) = &e.details {
        out["details"] = details.clone();
    }
    out
}

/// Parses a script step's `argv` exactly like a command line: its global
/// options apply to this step (on top of the script's) and `--args` merges.
fn argv_action(words: &[String], g: &Globals, cwd: &Path) -> Result<(Action, Globals), Error> {
    let (step, words, extra) = globals(words)?;
    let mut action = parse(&words, cwd)?;
    if let Action::Call { args, .. } = &mut action {
        args.extend(extra);
    }
    let g = Globals {
        pretty: g.pretty,
        timeout: step.timeout.or(g.timeout),
        no_launch: g.no_launch || step.no_launch,
    };
    Ok((action, g))
}

/// Runs one step of a script: its result (or error) and elapsed time.
fn run_step(step: &Value, g: &Globals, cwd: &Path) -> (Value, Option<Error>) {
    let started = Instant::now();
    let outcome = (|| -> Result<(String, Value), (String, Error)> {
        if let Some(ms) = step.get("sleep_ms") {
            let ms = ms
                .as_u64()
                .ok_or_else(|| ("sleep".to_string(), usage("sleep_ms must be milliseconds")))?;
            std::thread::sleep(Duration::from_millis(ms));
            return Ok(("sleep".into(), json!({ "slept_ms": ms })));
        }
        let (action, g) = if let Some(argv) = step.get("argv") {
            let words: Option<Vec<String>> = argv
                .as_array()
                .and_then(|a| a.iter().map(|w| w.as_str().map(str::to_owned)).collect());
            let words = words.ok_or_else(|| {
                (
                    "argv".to_string(),
                    usage("argv must be an array of strings"),
                )
            })?;
            argv_action(&words, g, cwd).map_err(|e| (words.join(" "), e))?
        } else if let Some(command) = step.get("command").and_then(Value::as_str) {
            let args = match step.get("args") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(m)) => m.clone(),
                Some(_) => return Err((command.to_string(), usage("args must be an object"))),
            };
            (
                Action::Call {
                    command: command.to_string(),
                    args,
                },
                *g,
            )
        } else {
            return Err((
                String::new(),
                usage("a step needs command, argv or sleep_ms"),
            ));
        };
        match action {
            Action::Call { command, args } => call(&command, args, &g)
                .map(|r| (command.clone(), r))
                .map_err(|e| (command, e)),
            Action::Sleep(ms) => {
                std::thread::sleep(Duration::from_millis(ms));
                Ok(("sleep".into(), json!({ "slept_ms": ms })))
            }
            Action::Version => Ok((
                "version".into(),
                json!({ "version": env!("CARGO_PKG_VERSION") }),
            )),
            Action::Help(_) | Action::Run(_) | Action::Session => Err((
                String::new(),
                usage("help, run and session cannot be script steps"),
            )),
        }
    })();
    let ms = started.elapsed().as_millis() as u64;
    match outcome {
        Ok((command, result)) => (
            json!({ "command": command, "ok": true, "result": result, "ms": ms }),
            None,
        ),
        Err((command, e)) => (
            json!({ "command": command, "ok": false, "error": error_json(&e), "ms": ms }),
            Some(e),
        ),
    }
}

/// Runs a script: its steps until one fails, then its `finally` steps. The
/// report of every step, and the first failure.
fn run(file: &Path, g: &Globals, cwd: &Path) -> Result<(Value, Option<Error>), Error> {
    let text = std::fs::read_to_string(file)
        .map_err(|e| usage(format!("cannot read {}: {e}", file.display())))?;
    let script: Value = serde_json::from_str(&text)
        .map_err(|e| usage(format!("{} is not valid JSON: {e}", file.display())))?;
    let (steps, finally, keep_going) = match &script {
        Value::Array(steps) => (steps.clone(), Vec::new(), false),
        Value::Object(o) => (
            o.get("steps")
                .and_then(Value::as_array)
                .cloned()
                .ok_or_else(|| usage("the script needs a steps array"))?,
            o.get("finally")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            o.get("continue_on_error")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        _ => {
            return Err(usage(
                "the script must be a steps array or an object with steps",
            ));
        }
    };
    if let Some(version) = script.get("version") {
        if version.as_u64() != Some(1) {
            return Err(usage("only script version 1 is supported"));
        }
    }
    if script.get("finally").is_some_and(|v| !v.is_array()) {
        return Err(usage("finally must be an array"));
    }
    let mut names = std::collections::HashSet::new();
    for step in steps.iter().chain(&finally) {
        if let Some(name) = step.get("save_as") {
            let name = name
                .as_str()
                .filter(|s| {
                    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                })
                .ok_or_else(|| usage("save_as must be a nonempty alphanumeric/underscore name"))?;
            if !names.insert(name) {
                return Err(usage(format!("duplicate save_as name {name:?}")));
            }
        }
    }

    let mut first_error: Option<Error> = None;
    let mut bindings = Map::new();
    let mut report = Vec::new();
    let mut stopped = false;
    for (index, step) in steps.iter().enumerate() {
        let (mut entry, error) = bound_step(step, &mut bindings, g, cwd);
        entry["index"] = json!(index);
        eprintln!(
            "jiffshot-cli: step {index} {} {}",
            entry["command"].as_str().unwrap_or(""),
            if error.is_some() { "failed" } else { "ok" }
        );
        report.push(entry);
        if let Some(e) = error {
            let tolerate = step
                .get("continue_on_error")
                .and_then(Value::as_bool)
                .unwrap_or(keep_going);
            first_error.get_or_insert(e);
            if !tolerate {
                stopped = true;
                break;
            }
        }
    }
    let mut cleanup = Vec::new();
    for (index, step) in finally.iter().enumerate() {
        let (mut entry, error) = bound_step(step, &mut bindings, g, cwd);
        entry["index"] = json!(index);
        cleanup.push(entry);
        if let Some(e) = error {
            first_error.get_or_insert(e);
        }
    }
    let summary = json!({ "steps": report, "finally": cleanup, "stopped_early": stopped, "failed": first_error.as_ref().map(error_json) });
    Ok((summary, first_error))
}

/// Fills a command's text from stdin for `--stdin` (one trailing newline is
/// dropped), so secrets never appear on a command line.
fn stdin_text(
    command: &str,
    args: &mut Map<String, Value>,
    read: impl FnOnce() -> std::io::Result<String>,
) -> Result<(), Error> {
    match args.remove("stdin") {
        None | Some(Value::Bool(false)) => return Ok(()),
        Some(_) => {}
    }
    let key = STDIN_TEXT
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, k)| *k)
        .ok_or_else(|| usage(format!("--stdin does not apply to {command}")))?;
    if args.contains_key(key) {
        return Err(usage(format!(
            "give the {key} either on the command line or with --stdin, not both"
        )));
    }
    let mut text = read().map_err(|e| usage(format!("cannot read stdin: {e}")))?;
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    args.insert(key.into(), json!(text));
    Ok(())
}

/// A long-lived session: one JSON request per stdin line (a script step:
/// command and args, argv, or sleep_ms, plus an optional id echoed back), one
/// JSON reply per stdout line, flushed at once. Ends at end of input.
fn session(g: &Globals, cwd: &Path) {
    use std::io::{BufRead, Write};
    let mut bindings = Map::new();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for (number, line) in stdin.lock().lines().enumerate() {
        let Ok(line) = line else { break };
        // Windows PowerShell may start piped text with a byte order mark.
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let mut entry = match serde_json::from_str::<Value>(line) {
            Ok(step @ Value::Object(_)) => {
                let (mut entry, _) = bound_step(&step, &mut bindings, g, cwd);
                if let Some(id) = step.get("id") {
                    entry["id"] = id.clone();
                }
                entry
            }
            _ => {
                let e = usage("each line must be a JSON object (a script step)");
                json!({ "ok": false, "error": error_json(&e), "ms": 0 })
            }
        };
        // Every reply says which input line it answers; stop cleanly if stdout closes.
        entry["line"] = json!(number + 1);
        if serde_json::to_writer(&mut out, &entry).is_err()
            || writeln!(out).is_err()
            || out.flush().is_err()
        {
            break;
        }
    }
}

fn print(value: &Value, pretty: bool) {
    let text = if pretty {
        serde_json::to_string_pretty(value)
    } else {
        serde_json::to_string(value)
    };
    println!("{}", text.unwrap_or_default());
}

pub(super) fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    let outcome = globals(&argv).and_then(|(g, words, extra)| {
        let action = parse(&words, &cwd)?;
        Ok((g, action, extra))
    });
    let (g, action, extra) = match outcome {
        Ok(v) => v,
        Err(e) => {
            print(&json!({ "ok": false, "error": error_json(&e) }), false);
            eprintln!("jiffshot-cli: {}; see `jiffshot-cli help`", e.message);
            return ExitCode::from(2);
        }
    };

    // Jiffshot brings target windows to the front; let it.
    // SAFETY: plain Win32 call.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX)
    };

    let result = match action {
        Action::Help(topic) => {
            print!(
                "{}",
                if topic.eq_ignore_ascii_case("agent") {
                    AGENT
                } else {
                    USAGE
                }
            );
            return ExitCode::SUCCESS;
        }
        Action::Version => Ok(json!({ "version": env!("CARGO_PKG_VERSION") })),
        Action::Sleep(ms) => {
            std::thread::sleep(Duration::from_millis(ms));
            Ok(json!({ "slept_ms": ms }))
        }
        // A failed script still reports every step it ran.
        Action::Run(file) => match run(&file, &g, &cwd) {
            Ok((report, None)) => Ok(report),
            Ok((report, Some(e))) => Err((e, report)),
            Err(e) => Err((e, Value::Null)),
        },
        Action::Session => {
            session(&g, &cwd);
            return ExitCode::SUCCESS;
        }
        Action::Call { command, mut args } => {
            args.extend(extra);
            match stdin_text(&command, &mut args, || {
                std::io::read_to_string(std::io::stdin())
            }) {
                Ok(()) => call(&command, args, &g).map_err(|e| (e, Value::Null)),
                Err(e) => Err((e, Value::Null)),
            }
        }
    };

    match result {
        Ok(value) => {
            print(&json!({ "ok": true, "result": value }), g.pretty);
            ExitCode::SUCCESS
        }
        Err((e, report)) => {
            let mut out = json!({ "ok": false, "error": error_json(&e) });
            if !report.is_null() {
                out["result"] = report;
            }
            print(&out, g.pretty);
            eprintln!("jiffshot-cli: {}", e.message);
            ExitCode::from(e.code.exit_code().clamp(1, 255) as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_control_commands() {
        let cwd = Path::new(".");
        let Action::Call { command, args } = parse(
            &words("set-value Server 01 --title App --labeled-by Name --unique"),
            cwd,
        )
        .unwrap() else {
            panic!("not a call")
        };
        assert_eq!(command, "set-value");
        assert_eq!(args["value"], "Server 01");
        assert_eq!(args["labeled_by"], "Name");
        assert_eq!(args["unique"], true);
        let Action::Call { command, args } =
            parse(&words("clipboard set hello --private"), cwd).unwrap()
        else {
            panic!("not a call")
        };
        assert_eq!(command, "clipboard.set");
        assert_eq!(args["text"], "hello");
        assert_eq!(args["private"], true);
        let Action::Call { command, args } = parse(
            &words("wait focus --automation-id Password --title-exact"),
            cwd,
        )
        .unwrap() else {
            panic!("not a call")
        };
        assert_eq!(command, "wait.focus");
        assert_eq!(args["automation_id"], "Password");
        assert_eq!(args["title_exact"], true);
        assert_eq!(parse(&words("session"), cwd).unwrap(), Action::Session);
        assert!(parse(&words("session extra"), cwd).is_err());
        assert_eq!(parse(&words("--version"), cwd).unwrap(), Action::Version);
        assert_eq!(parse(&words("-V"), cwd).unwrap(), Action::Version);
        assert_eq!(parse(&words("version"), cwd).unwrap(), Action::Version);
        assert!(parse(&words("--unknown-flag"), cwd).is_err());
    }

    #[test]
    fn stdin_fills_the_text_and_drops_one_newline() {
        let mut args = Map::new();
        args.insert("stdin".into(), json!(true));
        stdin_text("set-value", &mut args, || Ok("s3cret\r\n".into())).unwrap();
        assert_eq!(args.get("stdin"), None);
        assert_eq!(args["value"], "s3cret");
        let mut args = Map::new();
        args.insert("stdin".into(), json!(true));
        stdin_text("type", &mut args, || Ok("a\n\n".into())).unwrap();
        assert_eq!(args["text"], "a\n");
        let mut args = Map::new();
        args.insert("stdin".into(), json!(true));
        args.insert("text".into(), json!("x"));
        assert!(stdin_text("type", &mut args, || Ok(String::new())).is_err());
        let mut args = Map::new();
        args.insert("stdin".into(), json!(true));
        assert!(stdin_text("click", &mut args, || Ok(String::new())).is_err());
        let mut args = Map::new();
        stdin_text("type", &mut args, || panic!("stdin read without --stdin")).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn input_commands_get_an_op_id_and_unique_is_opt_in() {
        let mut args = Map::new();
        args.insert("element".into(), json!("OK"));
        let id = prepare_windows_call("invoke", &mut args, Some("1".into())).unwrap();
        assert_eq!(args["op_id"], id.as_str());
        assert_eq!(args["unique"], true);
        let mut args = Map::new();
        args.insert("element".into(), json!("OK"));
        args.insert("nth".into(), json!(2));
        prepare_windows_call("click", &mut args, Some("1".into()));
        assert!(!args.contains_key("unique"));
        let mut args = Map::new();
        args.insert("element".into(), json!("OK"));
        prepare_windows_call("click", &mut args, None);
        assert!(!args.contains_key("unique"));
        let mut args = Map::new();
        assert_eq!(prepare_windows_call("elements", &mut args, None), None);
        assert!(args.is_empty());
        let lost = with_op_id(Error::new(ErrorCode::Timeout, "slow"), Some("x".into()));
        assert_eq!(lost.details.unwrap()["op_id"], "x");
        let failed = with_op_id(Error::new(ErrorCode::NotFound, "no"), Some("x".into()));
        assert!(failed.details.is_none());
    }

    #[test]
    fn parses_theme_reload_and_status_commands() {
        let cwd = Path::new(".");
        assert_eq!(
            parse(&["theme".into(), "reload".into()], cwd).expect("parse theme reload"),
            Action::Call {
                command: "theme.reload".into(),
                args: Map::new(),
            }
        );
        assert_eq!(
            parse(&["theme".into(), "status".into()], cwd).expect("parse theme status"),
            Action::Call {
                command: "theme.status".into(),
                args: Map::new(),
            }
        );
    }

    #[cfg(windows)]
    #[test]
    fn detached_spawn_resolves_executable_names_and_paths() {
        use std::process::Command;

        const MARKER: &str = "JIFFSHOT_CLI_TEST_EXECUTABLE_LOOKUP";
        if let Some(dir) = std::env::var_os(MARKER) {
            let dir = PathBuf::from(dir);
            let paths = [
                PathBuf::from("lookup-target"),
                PathBuf::from("lookup-target.exe"),
                dir.join("lookup-target"),
            ];
            for path in paths {
                let child = Detached::spawn(&path, &["--exact", "no_such_test"])
                    .unwrap_or_else(|error| panic!("starting {}: {error}", path.display()));
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    if let Some(status) = child.exit_status() {
                        assert_eq!(status, "exit code: 0", "starting {}", path.display());
                        break;
                    }
                    assert!(
                        Instant::now() < deadline,
                        "timed out waiting for {}",
                        path.display()
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            assert!(Detached::spawn(Path::new("missing-lookup-target"), &[]).is_err());
            return;
        }

        let dir = std::env::temp_dir().join(format!(
            "jiffshot cli executable lookup {}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).expect("create lookup test directory");
        let executable = dir.join("lookup-target.exe");
        let current_dir = dir.join("current directory");
        std::fs::create_dir(&current_dir).expect("create working directory");
        let shadow = current_dir.join("lookup-target.exe");
        std::fs::write(&shadow, b"not an executable").expect("create shadow executable");
        let current = std::env::current_exe().expect("locate test executable");
        std::fs::copy(&current, &executable).expect("copy test executable");
        let output = Command::new(current)
            .args([
                "--exact",
                "desktop::tests::detached_spawn_resolves_executable_names_and_paths",
                "--nocapture",
            ])
            .env("PATH", &dir)
            .env(MARKER, &dir)
            .current_dir(&current_dir)
            .output()
            .expect("run lookup test subprocess");
        std::fs::remove_file(executable).expect("remove copied test executable");
        std::fs::remove_file(shadow).expect("remove shadow executable");
        std::fs::remove_dir(current_dir).expect("remove working directory");
        std::fs::remove_dir(dir).expect("remove lookup test directory");
        assert!(
            output.status.success(),
            "lookup subprocess failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// The launched Jiffshot must not keep the caller's output pipe open: with an
    /// inherited pipe, `$(jiffshot-cli ...)` waits until Jiffshot quits.
    #[cfg(windows)]
    #[test]
    fn launched_process_does_not_inherit_the_callers_pipes() {
        use std::io::Read;
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, TRUE};
        use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
        use windows_sys::Win32::System::Pipes::CreatePipe;
        use windows_sys::Win32::System::Threading::TerminateProcess;

        // An inheritable pipe, like the stdout a caller hands to jiffshot-cli.
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: TRUE,
        };
        let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: both out pointers are valid; the attributes outlive the call.
        assert_ne!(
            unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) },
            0
        );

        // A stand-in for Jiffshot that keeps running.
        let system = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let ping = Path::new(&system).join(r"System32\PING.EXE");
        let child = Detached::spawn(&ping, &["-n", "30", "127.0.0.1"]).expect("start the stand-in");
        assert!(
            child.exit_status().is_none(),
            "the stand-in must still be running"
        );

        // SAFETY: this test owns the write handle and closes it once.
        unsafe { CloseHandle(write) };
        // SAFETY: this test owns the read handle; File takes it over.
        let mut reader = unsafe { std::fs::File::from_raw_handle(read as _) };
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut rest = Vec::new();
            let _ = sender.send(reader.read_to_end(&mut rest).map(|_| rest.len()));
        });
        let eof = receiver.recv_timeout(Duration::from_secs(5));
        // SAFETY: the process handle is owned by `child`, which is still alive.
        unsafe { TerminateProcess(child.0, 1) };
        assert!(
            eof.is_ok(),
            "the launched process inherited the caller's pipe and kept it open"
        );
    }

    #[cfg(windows)]
    #[test]
    fn detached_null_handle_reports_started_and_drops_cleanly() {
        let detached = Detached(std::ptr::null_mut());
        assert_eq!(
            detached.exit_status().as_deref(),
            Some("started without process handle")
        );
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    fn test_cwd() -> &'static Path {
        if cfg!(windows) {
            Path::new(r"C:\work")
        } else {
            Path::new("/work")
        }
    }

    fn test_path(name: &str) -> PathBuf {
        test_cwd().join(name)
    }

    fn call_of(s: &str) -> (String, Value) {
        match parse(&words(s), test_cwd()).unwrap() {
            Action::Call { command, args } => (command, Value::Object(args)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn video_frames_take_an_optional_scene_threshold_and_absolute_paths() {
        assert_eq!(
            call_of("video frames rec.mp4 --scenes --out frames"),
            (
                "video.frames".into(),
                json!({
                    "path": test_path("rec.mp4").to_string_lossy(),
                    "scenes": true,
                    "out": test_path("frames").to_string_lossy(),
                })
            )
        );
        assert_eq!(
            call_of("video frames rec.mp4 --scenes 0.02 --sheet sheet.png"),
            (
                "video.frames".into(),
                json!({
                    "path": test_path("rec.mp4").to_string_lossy(),
                    "scenes": "0.02",
                    "sheet": test_path("sheet.png").to_string_lossy(),
                })
            )
        );
        assert_eq!(
            call_of("video frames rec.mp4 --from 10 --to 14 --fps 4 --max-width 640"),
            (
                "video.frames".into(),
                json!({
                    "path": test_path("rec.mp4").to_string_lossy(),
                    "from": "10", "to": "14", "fps": "4", "max_width": "640",
                })
            )
        );
        // A positional after a bare --scenes is still the source path.
        assert_eq!(
            call_of("video frames --scenes rec.mp4").1["path"],
            json!(test_path("rec.mp4").to_string_lossy())
        );
        assert_eq!(
            call_of("video audio rec.mp4 --threshold-db -45"),
            (
                "video.audio".into(),
                json!({
                    "path": test_path("rec.mp4").to_string_lossy(),
                    "threshold_db": "-45",
                })
            )
        );
        assert_eq!(
            call_of("record clip --window 0x1234 --seconds 5"),
            (
                "record.clip".into(),
                json!({ "window": "0x1234", "seconds": "5" })
            )
        );
        assert!(default_timeout("video.frames", &Map::new()) >= Duration::from_secs(300));
    }

    #[test]
    fn record_clip_requires_a_length() {
        let g = Globals {
            no_launch: true,
            ..Globals::default()
        };
        for args in [
            json!({}),
            json!({"seconds": "0"}),
            json!({"seconds": "0.0001"}),
            json!({"seconds": 5, "max_seconds": 9}),
        ] {
            let Value::Object(args) = args else {
                unreachable!()
            };
            assert_eq!(
                call("record.clip", args, &g).unwrap_err().code,
                ErrorCode::InvalidRequest
            );
        }
    }

    #[test]
    #[cfg(not(target_os = "linux"))]
    fn help_describes_the_actual_default_targets() {
        let usage = USAGE.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            usage.contains("screenshot, capture scroll and record start use the primary display")
        );
        assert!(
            usage.contains("OCR, wait text and OCR-based pointer searches use the whole desktop")
        );
        assert!(usage.contains("--screen"));
        assert!(usage.contains("cursor"));
    }

    #[test]
    fn groups_become_dotted_commands() {
        assert_eq!(
            call_of("record start --process notepad --fps 30"),
            (
                "record.start".into(),
                json!({ "process": "notepad", "fps": "30" })
            )
        );
        assert_eq!(
            call_of("wait text Saved file --gone"),
            (
                "wait.text".into(),
                json!({ "text": "Saved file", "gone": true })
            )
        );
        assert_eq!(
            call_of("steps start How to save"),
            ("steps.start".into(), json!({ "title": "How to save" }))
        );
        assert_eq!(
            call_of("capture scroll --region 1,2,300,400 --horizontal --max-frames 2 --notches 1"),
            (
                "capture.scroll".into(),
                json!({ "region": "1,2,300,400", "horizontal": true, "max_frames": "2", "notches": "1" })
            )
        );
        assert!(parse(&words("record"), Path::new(".")).is_err());
    }

    #[test]
    fn positionals_options_and_flags() {
        assert_eq!(
            call_of("click 10,20 --double --no-step"),
            (
                "click".into(),
                json!({ "at": "10,20", "double": true, "step": false })
            )
        );
        assert_eq!(
            call_of("drag 1,2 3,4"),
            ("drag".into(), json!({ "from": "1,2", "to": "3,4" }))
        );
        assert_eq!(
            call_of("scroll -3 --text=Docs"),
            ("scroll".into(), json!({ "amount": "-3", "text": "Docs" }))
        );
        assert_eq!(
            call_of("click --element Save --no-activate --title App"),
            (
                "click".into(),
                json!({ "element": "Save", "no_activate": true, "title": "App" })
            )
        );
        assert!(parse(&words("key ctrl+s extra"), Path::new(".")).is_err());
        assert!(parse(&words("type --delay-ms"), Path::new(".")).is_err());
    }

    #[test]
    fn video_export_and_edit_options_are_forwarded() {
        assert_eq!(
            call_of("video info source.mp4 --exact"),
            (
                "video.info".into(),
                json!({"path": test_path("source.mp4"), "exact": true})
            )
        );
        assert_eq!(
            call_of(
                "video export source.mp4 --out out.gif --palette-size 32 --dither-mode floyd-steinberg --optimize-frames --max-bytes 500000"
            ),
            (
                "video.export".into(),
                json!({
                    "path": test_path("source.mp4"),
                    "out": test_path("out.gif"),
                    "palette_size": "32",
                    "dither_mode": "floyd-steinberg",
                    "optimize_frames": true,
                    "max_bytes": "500000"
                })
            )
        );
        assert_eq!(
            call_of("video edit plan.json"),
            (
                "video.edit".into(),
                json!({ "plan": test_path("plan.json") })
            )
        );
        assert_eq!(
            call_of("record mark --label demo"),
            ("record.mark".into(), json!({"label":"demo"}))
        );
        assert_eq!(
            call_of("record mark --discard"),
            ("record.mark".into(), json!({"discard":true}))
        );
        assert_eq!(
            call_of(
                "video export source.mp4 --out kept.mp4 --keep-marked --drop-discarded --captions-from-recording"
            ),
            (
                "video.export".into(),
                json!({
                    "path": test_path("source.mp4"),
                    "out": test_path("kept.mp4"),
                    "keep_marked": true,
                    "drop_discarded": true,
                    "captions_from_recording": true
                })
            )
        );
        assert_eq!(
            call_of(
                "video export source.mp4 --out edited.mp4 --idle-after 2 --idle-mode speed --idle-speed 6 --min-pause 0.75"
            ),
            (
                "video.export".into(),
                json!({
                    "path": test_path("source.mp4"),
                    "out": test_path("edited.mp4"),
                    "idle_after": "2",
                    "idle_mode": "speed",
                    "idle_speed": "6",
                    "min_pause": "0.75"
                })
            )
        );
        assert_eq!(
            call_of(
                r#"video join --segments [{"path":"first.mp4"},{"path":"second.mp4"}] --out joined.mp4 --transition 0.3"#
            ),
            (
                "video.join".into(),
                json!({
                    "segments": [{"path": "first.mp4"}, {"path": "second.mp4"}],
                    "out": test_path("joined.mp4"),
                    "transition": "0.3"
                })
            )
        );
    }

    #[test]
    fn bare_dither_option_is_a_true_flag() {
        assert_eq!(
            call_of("video export source.mp4 --out out.gif --dither"),
            (
                "video.export".into(),
                json!({
                    "path": test_path("source.mp4"),
                    "out": test_path("out.gif"),
                    "dither": true
                })
            )
        );
    }

    #[test]
    #[cfg(windows)]
    fn paths_are_made_absolute() {
        let (_, args) = call_of(r"screenshot --out shots\a.png");
        assert_eq!(args["out"], json!(r"C:\work\shots\a.png"));
        let (_, args) = call_of(r"screenshot --out D:\b.png");
        assert_eq!(args["out"], json!(r"D:\b.png"));
    }

    #[test]
    #[cfg(not(windows))]
    fn paths_are_made_absolute() {
        let Action::Call { args, .. } =
            parse(&words("screenshot --out shots/a.png"), Path::new("/work")).unwrap()
        else {
            panic!()
        };
        assert_eq!(args["out"], json!("/work/shots/a.png"));
        let Action::Call { args, .. } =
            parse(&words("screenshot --out /other/b.png"), Path::new("/work")).unwrap()
        else {
            panic!()
        };
        assert_eq!(args["out"], json!("/other/b.png"));
    }

    #[test]
    fn globals_anywhere() {
        let (g, rest, extra) = globals(&words(
            r#"--pretty click --timeout 5 1,1 --no-launch --args {"glide_ms":0}"#,
        ))
        .unwrap();
        assert_eq!(
            g,
            Globals {
                pretty: true,
                timeout: Some(Duration::from_secs(5)),
                no_launch: true
            }
        );
        assert_eq!(rest, words("click 1,1"));
        assert_eq!(Value::Object(extra), json!({ "glide_ms": 0 }));
        assert!(globals(&words("--timeout 0")).is_err());
        assert!(globals(&words("--timeout inf")).is_err());
        assert!(globals(&words("--timeout NaN")).is_err());
        assert!(globals(&words("--timeout 1e300")).is_err());
    }

    #[test]
    fn client_side_actions() {
        assert_eq!(
            parse(&[], Path::new(".")).unwrap(),
            Action::Help(String::new())
        );
        assert_eq!(
            parse(&words("help agent"), Path::new(".")).unwrap(),
            Action::Help("agent".into())
        );
        assert_eq!(
            parse(&words("sleep 250"), Path::new(".")).unwrap(),
            Action::Sleep(250)
        );
        #[cfg(windows)]
        let cwd = Path::new(r"C:\w");
        #[cfg(not(windows))]
        let cwd = Path::new("/work");
        assert_eq!(
            parse(&words("run a.json"), cwd).unwrap(),
            Action::Run(cwd.join("a.json"))
        );
        let Action::Call { command, args } = parse(
            &[
                String::from("call"),
                "record.stop".into(),
                r#"{"id":"r1"}"#.into(),
            ],
            Path::new("."),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            (command.as_str(), Value::Object(args)),
            ("record.stop", json!({ "id": "r1" }))
        );
    }

    #[test]
    fn wait_timeouts_cover_the_wait() {
        let args = json!({ "timeout_ms": "60000" })
            .as_object()
            .unwrap()
            .clone();
        assert_eq!(default_timeout("wait.text", &args), Duration::from_secs(75));
        assert_eq!(
            default_timeout("click", &Map::new()),
            Duration::from_secs(60)
        );
        assert_eq!(
            default_timeout("video.export", &Map::new()),
            Duration::from_secs(300)
        );
        assert_eq!(
            default_timeout("video.info", &Map::new()),
            Duration::from_secs(60)
        );
        let exact = json!({ "exact": true }).as_object().unwrap().clone();
        assert_eq!(
            default_timeout("video.info", &exact),
            Duration::from_secs(300)
        );
    }

    #[test]
    fn client_side_waits_extend_the_default_timeout() {
        let delayed = json!({ "delay_ms": "90000" }).as_object().unwrap().clone();
        assert_eq!(
            default_timeout("screenshot", &delayed),
            Duration::from_secs(150)
        );
        assert_eq!(
            default_timeout("screenshot", &Map::new()),
            Duration::from_secs(60)
        );
        let typed = json!({ "text": "abcé", "delay_ms": 1000 })
            .as_object()
            .unwrap()
            .clone();
        assert_eq!(default_timeout("type", &typed), Duration::from_secs(64));
    }

    #[test]
    fn scroll_takes_an_optional_point() {
        assert_eq!(
            call_of("scroll -3 100,200 --horizontal"),
            (
                "scroll".into(),
                json!({ "amount": "-3", "at": "100,200", "horizontal": true })
            )
        );
    }

    #[test]
    fn global_options_take_inline_values() {
        let (g, rest, extra) = globals(&words(r#"--timeout=2.5 status --args={"a":1}"#)).unwrap();
        assert_eq!(g.timeout, Some(Duration::from_millis(2500)));
        assert_eq!(rest, words("status"));
        assert_eq!(Value::Object(extra), json!({ "a": 1 }));
        assert!(globals(&words("--timeout=")).is_err());
        assert!(globals(&words("--args=[1]")).is_err());
    }

    #[test]
    fn script_argv_steps_honor_global_options() {
        let base = Globals {
            pretty: true,
            timeout: Some(Duration::from_secs(1)),
            no_launch: false,
        };
        let argv = [
            "record",
            "options",
            "--args",
            r#"{"microphone":false}"#,
            "--timeout",
            "5",
            "--no-launch",
        ]
        .map(str::to_owned);
        let (action, g) = argv_action(&argv, &base, test_cwd()).unwrap();
        assert_eq!(
            action,
            Action::Call {
                command: "record.options".into(),
                args: json!({ "microphone": false }).as_object().unwrap().clone(),
            }
        );
        assert_eq!(
            g,
            Globals {
                pretty: true,
                timeout: Some(Duration::from_secs(5)),
                no_launch: true,
            }
        );
        let (_, g) = argv_action(&words("status"), &base, test_cwd()).unwrap();
        assert_eq!(g, base);
    }

    #[test]
    fn editor_json_options_preserve_structure() {
        let argv = vec![
            "doc",
            "add",
            "--id",
            "d1",
            "--kind",
            r#"{"type":"Pen","points":[{"x":1,"y":2},{"x":3,"y":4}]}"#,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        let Action::Call { command, args } =
            parse(&argv, Path::new(r"C:\work")).expect("parse annotation")
        else {
            panic!("expected call")
        };
        assert_eq!(command, "doc.add");
        assert_eq!(args["kind"]["points"][1]["y"], 4);
        assert!(args["kind"].is_object());
        assert_eq!(
            call_of("doc resize --id d1 --width 20 --height 30 --canvas").1["canvas"],
            true
        );
    }

    #[test]
    fn references_reuse_typed_results_and_reject_missing_fields() {
        let bindings = json!({"capture":{"id":"d1","width":100,"objects":[{"id":7}]}})
            .as_object()
            .expect("bindings")
            .clone();
        let result = resolve_refs(&json!({"id":{"$ref":"capture.id"},"width":{"$ref":"capture.width"},"ids":[{"$ref":"capture.objects.0.id"}]}), &bindings).expect("resolve");
        assert_eq!(result, json!({"id":"d1","width":100,"ids":[7]}));
        assert!(resolve_refs(&json!({"$ref":"capture.missing"}), &bindings).is_err());
        assert!(resolve_refs(&json!({"$ref":"capture.id","extra":1}), &bindings).is_err());
        assert!(resolve_refs(&json!({"$ref":"missing.id"}), &bindings).is_err());
    }

    #[test]
    fn segment_paths_are_absolute_in_raw_commands() {
        let mut args =
            json!({"path":"in.mp4","out":"out.mp4","segments":[{"path":"a.mp4","from":1}]})
                .as_object()
                .expect("args")
                .clone();
        #[cfg(windows)]
        let cwd = Path::new(r"C:\demo");
        #[cfg(not(windows))]
        let cwd = Path::new("/demo");
        absolute_paths(&mut args, cwd);
        assert_eq!(args["path"], json!(cwd.join("in.mp4")));
        assert_eq!(args["segments"][0]["path"], json!(cwd.join("a.mp4")));
        assert_eq!(args["segments"][0]["from"], 1);
    }

    #[test]
    fn script_steps_report_errors() {
        let g = Globals {
            no_launch: true,
            ..Globals::default()
        };
        let (entry, error) = run_step(&json!({ "sleep_ms": 1 }), &g, Path::new("."));
        assert!(error.is_none() && entry["ok"] == json!(true));
        let (entry, error) = run_step(&json!({ "nothing": 1 }), &g, Path::new("."));
        assert_eq!(error.unwrap().code, ErrorCode::InvalidRequest);
        assert_eq!(entry["error"]["code"], json!("invalid_request"));
    }
}
