# Crabshot — Architecture

Crabshot is a screenshot and annotation tool in the spirit of Lightshot and
Spectacle, built with GPUI.

- **Long-term:** Linux, Windows and macOS.
- **Now:** Linux, on Wayland (KDE Plasma first), with an X11 fallback.

The project has three platform-shaped components:

1. **Screen grabber.** Differs per platform, including Wayland vs X11.
2. **Hotkey system.** Differs per platform. Triggers actions while the app is running.
3. **Frontend.** A GPUI overlay: region selection, annotation, copy, save and, later, upload.

---

## Linux portability

**Rule: generic first.** On Linux, Crabshot uses generic libraries and
mechanisms wherever they exist: xdg-desktop-portal, standard and `ext` Wayland
protocols, freedesktop specs and cross-desktop crates.

- It must run properly on as many Wayland distros as possible, with an X11
  fallback.
- The best support goes to the popular desktops: **KDE, GNOME, Hyprland and
  MATE**.
- The generic path is the baseline.
- Desktop-specific code is allowed only as an optional fast path, behind a
  trait and runtime detection, as `crabshot-capture`'s `Backend` does. It is
  never the only implementation.

**Current state: KDE Plasma (Wayland) is the only desktop anything has been
run on.** Capture now has its generic path (the portal), so GNOME is blocked
only by the overlay and clipboard rows below, and Hyprland should work
untested. Closing the remaining gaps comes before new features.

| Component | Generic mechanism (baseline) | KDE | GNOME | Hyprland | MATE (X11) | Built? |
|---|---|---|---|---|---|---|
| Capture | Portal `Screenshot` | ✓ | ✓ | ✓ | via X11 | Yes; run only on KDE so far |
| Capture, fast path | `ext-image-copy-capture` / wlr-screencopy | ✗ | ✗ | ✓ | n/a | No |
| Capture, fast path | KWin `ScreenShot2` | ✓ | n/a | n/a | n/a | Yes |
| Capture | X11 (`x11rb`, SHM, RandR) | n/a | n/a | n/a | ✓ | **No** |
| Monitor layout | `xdg_output` | ✓ | ✓ | ✓ | n/a | Yes |
| Monitor layout | RandR | n/a | n/a | n/a | ✓ | No |
| Overlay window | wlr-layer-shell | ✓ | ✗ | ✓ | n/a | Yes |
| Overlay window | Fullscreen `xdg_toplevel` | ✓ | ✓ | ✓ | n/a | **No** (GNOME needs it) |
| Overlay window | X11 override-redirect | n/a | n/a | n/a | ✓ | No |
| Global shortcut | Portal `GlobalShortcuts` | ✓ | ✓ (48+) | ✓ | ✗ | Yes |
| Global shortcut | X11 `XGrabKey` | n/a | n/a | n/a | ✓ | No |
| Global shortcut | `crabshot capture`, bound in the desktop's settings | ✓ | ✓ | ✓ | ✓ | Yes; works everywhere |
| Clipboard image | data-control (`ext` / wlr) | ✓ | ✗ | ✓ | n/a | Yes |
| Clipboard image | `wl_data_device` | ✓ | ✓ | ✓ | n/a | **No** (GNOME needs it; GPUI's is text-only) |
| Clipboard image | X11 selections | n/a | n/a | n/a | ✓ | No |
| Tray | StatusNotifierItem (`ksni`) | ✓ | needs an extension | via the bar | to verify | Yes |
| File dialogs | Portal `FileChooser` | ✓ | ✓ | ✓ | ✓ | Yes |

The support columns for GNOME, Hyprland and MATE come from protocol and portal
documentation, not from running Crabshot there.

**Order of work** to honor the rule:

1. ✅ A portal `Screenshot` capture backend (`crabshot-capture/src/portal.rs`).
   It unlocks capture on GNOME and Hyprland, and is the fallback on KDE.
   - On KDE it matches the KWin backend on a static monitor (99.998% of
     pixels identical).
   - It takes ~230 ms for two 1080p monitors, against ~14 ms for KWin. The
     image travels as a PNG file, which Crabshot deletes after reading.
   - The first use showed KDE's one-time permission prompt.
   - `CRABSHOT_CAPTURE_BACKEND=kwin|portal` forces a backend.
   - `cargo run --release -p crabshot-capture --example compare_backends`
     compares two backends on a live desktop.
2. The fullscreen-toplevel overlay and a `wl_data_device` clipboard path, for
   GNOME.
3. The X11 path, for MATE and other X11 desktops: capture, overlay window,
   `XGrabKey` and clipboard.
4. The wlroots capture fast path.

---

## 1. Process model

Crabshot is one long-lived **daemon** process. It holds the tray icon, the
hotkey listener and an idle GPUI application with no windows. A capture opens
overlay windows and closes them when done; the process stays up.

It stays resident for three reasons:

- **Latency.** The GPU context and fonts stay loaded, so the overlay appears in
  under ~150 ms after the hotkey.
- **Clipboard.** On Wayland, the app that owns a copied selection must stay
  alive to serve it. Exiting after a copy would empty the clipboard.
- **Hotkeys.** Global shortcut registrations belong to a live session.

```
┌──────────────────────────── crabshot (daemon) ────────────────────────────┐
│                                                                            │
│  ┌─────────────┐   ┌──────────────┐   ┌──────────────┐                     │
│  │ Tray (SNI)  │   │ Hotkey       │   │ IPC (D-Bus)  │◄── `crabshot capture`│
│  │             │   │ backend      │   │              │    (CLI / compositor │
│  └──────┬──────┘   └──────┬───────┘   └──────┬───────┘     keybind)         │
│         └────────── Action events ───────────┘                             │
│                           ▼                                                │
│                  ┌──────────────────┐   capture first,   ┌──────────────┐  │
│                  │ App controller   │──── then show ────►│ Capture      │  │
│                  │ (state machine)  │◄── CaptureSet ─────│ backend      │  │
│                  └────────┬─────────┘                    └──────────────┘  │
│                           ▼                                                │
│        ┌──────── GPUI overlay: one window per monitor ────────┐            │
│        │  shared Session entity (selection, document, tools)  │            │
│        └───────────────────────────┬──────────────────────────┘            │
│                                    ▼                                       │
│           core renderer (CPU) → clipboard / file / (upload, reserved)      │
└────────────────────────────────────────────────────────────────────────────┘
```

**Async boundary.** The D-Bus and portal libraries (zbus, ashpd) need an
async runtime. One dedicated **platform thread** runs a `smol` (async-io)
executor for the tray, hotkeys, IPC, portal capture and, later, uploads. It
talks to the GPUI main thread over channels.

This can't be Tokio. GPUI enables ashpd's `async-io` feature, and ashpd fails
to compile if `tokio` is also enabled in the same build (found in Spike C).
A separate, standalone Tokio runtime for uploads is still possible later.

**Single instance.** The daemon owns a well-known D-Bus name (e.g.
`dev.crabshot.Crabshot`) with methods such as `Capture()`.

- `crabshot capture` calls that method, or starts the daemon if it isn't running.
- This is also the universal hotkey fallback: users bind the command in their
  compositor's shortcut settings.

---

## 2. Workspace layout

```
crabshot/                 (bin) CLI, daemon wiring, config
  src/platform/{linux,windows}/
                          ipc, hotkey, tray, clipboard: same API per platform
crates/
  crabshot-core/          no GPUI, no platform code — fully unit-testable
    geometry              Rect/Point, coordinate spaces, toolbar placement
    document              Shape, Document, hit-testing, History (undo/redo)
    render                CPU rasterizer (tiny-skia + cosmic-text), blur/obfuscate
    export                PNG/JPEG encoding, filename templating
    upload                Uploader trait only (reserved, no implementations yet)
  crabshot-capture/       Capture trait + backends (cfg/feature-gated)
  crabshot-hotkey/        Hotkey trait + backends
  crabshot-ui/            GPUI overlay, selection, toolbars, tools, theme
```

All logic with real rules lives in `core` and can be tested headlessly. That
covers placement, hit-testing, step numbering, undo and rendering.

---

## 3. Screen grabber (`crabshot-capture`)

### Contract

`capture_all()` returns a **CaptureSet**: a list of per-monitor captures. Each
capture has:

- an id and a name
- its logical rect in the global layout
- its scale factor
- an RGBA image in physical pixels

Each backend also has a `probe()` that reports whether it's usable in the
current session, plus a priority. At runtime the first backend that works is
used. Config can override the choice.

Captures stay **per monitor, never pre-stitched**. That lets each overlay
window show its own monitor's pixels 1:1, so nothing visibly shifts when the
overlay appears, even with mixed or fractional scaling.

### Backends

| Priority | Backend | Where | Notes |
|---|---|---|---|
| 1 | **KWin `org.kde.KWin.ScreenShot2`** (D-Bus) | KDE Wayland | Spectacle uses this. Per-screen captures, raw pixels over a pipe, exact scale, no dialog, ~7 ms for two monitors. KWin ≤ 6.7 requires an installed `.desktop` file with `X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2`; KWin 6.8 removed that check. KWin offers neither wlr-screencopy nor ext-image-copy-capture, so on KDE this backend is the only fast path. |
| 2 | **`ext-image-copy-capture-v1`** | Newer wlroots, niri, others | The standardized successor to wlr-screencopy. |
| 3 | **`zwlr_screencopy_manager_v1`** | Sway, Hyprland, older wlroots | |
| 4 | **xdg-desktop-portal Screenshot** (ashpd) | Universal, including GNOME | **Built.** The generic baseline: it returns one stitched image, which `split_desktop_image` cuts up using the `xdg_output` layout (exact when all monitors share a scale). It may show a one-time permission prompt and is slower (~230 ms). |
| X11 | **x11rb + MIT-SHM + RandR** | X11 sessions | `GetImage` on the root window, sliced into monitors by CRTC geometry. |
| Windows | **GDI `BitBlt`** | Every Windows version, RDP | **Written, not yet run on Windows.** One `BitBlt` (with `CAPTUREBLT`, so translucent windows are included) per monitor into a 32-bit DIB section. DXGI desktop duplication is the candidate fast path once timings on Windows show it's needed. |

**Monitors on Windows.** Windows has no shared logical space: monitors sit at
physical-pixel positions and each has its own scale. A monitor's logical size
is physical / own scale, which is what an overlay window on it measures in.
Positions are physical / the *smallest* scale, which can leave gaps between
monitors of different scales but never overlaps them. GPUI identifies Windows
displays by a UUIDv5 of the GDI device name (`\\.\DISPLAY1`) as its
zero-padded UTF-16 array, and `display_uuid` reproduces that. The process
declares per-monitor DPI awareness (v2) before any window exists; otherwise
Windows reports scaled coordinates and captures are blurry.

### Details

- The capture always happens **before** the overlay is shown.
- A tray-triggered capture waits ~150–250 ms first so the tray menu's close
  animation isn't captured.
- Including the cursor is a backend flag, off by default.

---

## 4. Hotkeys (`crabshot-hotkey`)

### Contract

The app registers a list of actions (`Capture`, and later others such as
`CaptureFullscreen`), each with a *preferred* trigger. The backend:

- sends `Action` events on a channel
- reports when the user rebinds or declines a shortcut

### Backends

| Backend | Where | Notes |
|---|---|---|
| **Portal `GlobalShortcuts`** (ashpd) | KDE ≥ 5.27, GNOME ≥ 48, Hyprland | The only sanctioned way on Wayland. The user confirms or edits the binding in a system dialog: we suggest a key but can't force one. Needs a stable app ID from the `.desktop` file plus the host portal registry or a systemd scope. |
| **X11 `XGrabKey`** (x11rb) | X11 | Grab on the root window, including NumLock/CapsLock modifier variants. |
| **External command** | Always | `crabshot capture` via IPC. The documented fallback for compositors without the portal. |
| **`RegisterHotKey`** | Windows | **Written, not yet run on Windows.** Unlike the portal, the app chooses the key. The settings page records it like an overlay shortcut (`GlobalHotkey::editable`) and stores it as `capture_key` (default Ctrl+Shift+PrtSc). A key another app holds is reported in settings. GPUI on Windows has no name for PrtSc or Pause, and Windows sends only PrtSc's key-up, so GPUI never reports either. While the capture key is being recorded, a `WH_KEYBOARD_LL` hook (`win32::hook_unnamed_keys`) catches them when the settings window is in front and swallows the press, so it doesn't also open the Snipping Tool or fire the current shortcut. |

On KDE, **Print** is bound to Spectacle by default. Onboarding must tell users
to unbind it.

### Tray

GPUI has no tray support.

- **Linux:** `ksni` (StatusNotifierItem over D-Bus, pure Rust).
- **Windows:** `Shell_NotifyIconW` with the icon rendered from `icon.svg` at the
  system's small-icon size. The icon is re-added when Explorer restarts
  (`TaskbarCreated`) and removed on quit.
- Clicking the icon triggers `Capture`.
- The menu has Capture, Settings and Quit.

### Windows integration

The Windows pieces talk to the system through window messages. Each one runs
a hidden top-level window on its own thread (`platform/windows/window.rs`):

- **Hotkey:** receives `WM_HOTKEY`.
- **Tray:** receives the icon's callbacks and `TaskbarCreated`.
- **IPC:** has a fixed class name, so the CLI finds it with `FindWindowW` and
  posts commands. A named mutex (`Local\dev.crabshot.Crabshot`) keeps it to
  one daemon per session.

The clipboard gets both `PNG` and `CF_DIB`. GPUI's own Windows clipboard only
writes `PNG`, which many apps can't paste. Overlay windows are GPUI `PopUp`
windows (topmost, no frame) sized to their monitor's bounds. Release builds
use the GUI subsystem, so no console window opens.

> In-overlay keyboard shortcuts (Ctrl+C, Ctrl+S, …) are **not** global
> hotkeys. They are ordinary GPUI key bindings on the overlay windows (see §7).

---

## 5. Frontend (`crabshot-ui`, GPUI)

### 5.1 Overlay windows

Wayland doesn't let one window span outputs or position itself globally, so
there is **one overlay window per monitor**.

- **Wayland, preferred.** A `wlr-layer-shell` surface on the *overlay* layer,
  anchored to all edges and bound to its output, with exclusive keyboard
  interactivity. KWin, wlroots and Hyprland support this, and GPUI supports
  it at the pinned rev (verified in Spike A, §12).
  - **No open/close animation.** KWin types layer surfaces by namespace and
    runs its open/close effects on any namespace it doesn't recognise. On KDE
    the overlay uses `critical-notification`, which no effect animates.
    Elsewhere it uses `crabshot`, which Hyprland users can target with
    `layerrule = noanim, crabshot`.
  - **Measured latency.** From request to first frame takes ~40–50 ms on a
    warm daemon with two 1080p monitors: capture ~14 ms, session ~4 ms,
    windows and first frame ~27 ms. Run `CRABSHOT_SELFTEST=latency crabshot
    capture` to reproduce.
- **Wayland fallback** (GNOME has no layer-shell). A fullscreen
  `xdg_toplevel` per output. Open animations or flicker are acceptable here.
- **X11.** One override-redirect fullscreen window per monitor. The
  per-monitor model stays the same on X11 so the UI code has a single shape.

All windows render views of **one shared `Session` entity**. There is no
per-window state besides the window's monitor geometry.

### 5.2 Coordinate spaces

Defined once in `core::geometry`:

1. **Monitor physical px.** The captured image of one monitor.
2. **Global logical.** The compositor's layout space, shared by all windows.
3. **Canvas px.** The document space: global logical × **S**, where S is the
   highest scale factor among all captured monitors.
   - The selection and **all annotations are stored in canvas px**.
   - Exports come out at full resolution.

Each window maps canvas px to its local logical px, and GPUI handles device px.
On lower-DPI monitors, downsampling happens for display only.

**Cross-monitor selection** is supported. While a pointer button is held,
Wayland keeps delivering pointer events to the surface where the press
started, even outside its bounds. The originating window converts those events
to global coordinates and every window redraws its slice of the selection.

### 5.3 Interaction state machine

```
             ┌─────────────── Re-select (annotations kept) ───────────────┐
             ▼                                                            │
        Selecting ── drag ──────────────► Selected ◄──────► Editing ──────┘
         │  double-click         → selection = monitor under cursor
         │  Shift+double-click   → selection = entire capture (all monitors)
         └─ Esc → close
        Selected / Editing ── Copy / Save / (Upload) / Close ──► daemon idle
```

- **Selecting.** A crosshair over the dimmed, frozen capture, with a live size
  readout. Selections cover whole pixels and include the pixel under the
  cursor (`core::selection`), so dragging corner to corner selects the entire
  screen. A magnifier loupe is optional and comes later.
- **Selected.** The selection has resize handles and can be dragged to move
  it. The toolbars appear.
- **Editing.** The active tool receives pointer events inside the selection.
  Annotations are clipped to the selection when rendered.
- **Re-select keeps annotations.** Annotations live in canvas space, so they
  stay where they are on screen.
  - Parts outside the new selection are hidden and left out of exports, but
    still exist.
  - They reappear if the selection grows over them again.

### 5.4 Toolbars

There are two floating bars.

**Right vertical bar: annotation tools.** Each tool has an options popover.

| Tool | Options |
|---|---|
| Rectangle | stroke on/off + color; fill on/off + color; stroke width |
| Ellipse | stroke on/off + color; fill on/off + color; stroke width |
| Line | arrowhead on start/end; solid or dashed; width; color |
| Pen | width; color; solid, dashed or dotted |
| Highlighter | size; one of five translucent preset colors |
| Text | size; color; background on/off + color |
| Blur | strength |
| Obfuscate | block size |
| Step | appearance: size, color, shape |

Every tool has a size slider covering a fixed range in logical px (`Tool::size_range`),
not presets; the value is shown beside it and snaps to whole pixels. Line, rect, ellipse
and pen share one stroke width.

**Bottom horizontal bar: actions.**

- Undo and Redo
- Save
- Copy
- **Upload** (reserved: hidden until an upload provider exists, see §9)
- Re-select
- Close

**Both bars** have a drag grip that repositions the bar.

**Tool options panel.** The panel is **hidden by default**, so it never
covers the canvas uninvited.

- Clicking the active tool again, or pressing its key again, shows or hides
  it.
- So does the settings toggle at the bottom of the tools bar.
- Once shown, it stays shown across tool switches until hidden again.
- It shows the options of the active tool, or of the selected annotation.

- **Layout.** The panel is a two-column grid: a label or toggle on the left,
  controls on the right.
- **Colors.** Every color row has five standard swatches (red, yellow,
  orange, blue, green) and then a picker button. The picker opens under its
  rows and has three parts:
  - a hue/saturation **wheel**;
  - a **brightness** slider;
  - a **hex field** that takes `#RGB` or `#RRGGBB`. Hex carries no alpha.
- **Opacity.** Every color row has its own opacity slider underneath, from 0
  on the left to full on the right. Alpha is honored by both renderers.
- **Highlighter colors** are presets only (yellow, green, pink, blue, orange
  at 40% opacity), with no picker or opacity row.
- **Dragging.** The wheel and sliders are canvas elements that start a
  *control drag* in the session. The annotation being restyled updates live,
  and the whole drag is one undo step.
- **Stroke and fill.** They are independent toggles with independent colors.
  At least one stays on, so a shape is never invisible. Text has a color row
  and a toggleable background row.
- **Which colors are shared.** The main color (stroke, line, pen, text, step)
  is shared across tools. Shape fill, text background and the highlighter
  each keep their own.
- **Selected annotations.** Selecting an annotation loads its style into the
  panel (`ToolSettings::adopt`), so changing one option leaves its other
  properties alone.
- **Alignment.** Beside the tools bar, the panel's top lines up with the
  button of the tool it belongs to. It shifts up only as far as needed to stay
  on screen.

- `core::placement::place_panel` puts it in the first spot that is on screen,
  outside the selection and clear of both bars. It tries, in order:
  1. right of the tools bar;
  2. above the tools bar;
  3. beside or below the actions bar;
  4. the other sides of the selection.
- If no such spot exists (a full-screen selection, say), it sits beside the
  tools bar, inside the selection.
- Esc deselects the active tool. Clicking the active tool no longer does,
  since that now toggles the panel.

**Placement** is a pure function in `core::geometry`, unit-tested. Its inputs
are:

- the selection rect
- the bounds of the monitor that contains the selection's bottom-right corner
- the bar sizes and a margin
- any position the user has dragged a bar to

The algorithm:

1. **Right bar's preferred spot:** just outside the selection's right edge,
   bottom-aligned with it.
2. **Bottom bar's preferred spot:** just below the selection, right-aligned
   with it.
3. **Clamp** each bar into the monitor bounds. If there isn't room outside the
   selection, the bar is pushed inward over it.
4. **Separate** the bars if clamping made them overlap, keeping the corner
   arrangement.
5. **User drag** overrides the computed position. The bar is still clamped to
   its monitor and keeps its position until the next Re-select.

In v1 a bar stays on one monitor. Dragging bars between monitors would mean
handing them between windows, and is deferred.

### 5.5 Settings window

The settings window (`crabshot-ui/src/settings.rs`) opens from the tray menu
or with `crabshot settings`. Changes apply and save immediately.

- **Custom chrome.** The window uses client-side decorations and draws
  everything itself, with the same surface, border, radius and shadow as the
  toolbars:
  - a title bar, which is the drag handle (`start_window_move`);
  - a close button. Esc also closes the window.
  - The frame sits inside a transparent margin that holds its shadow.
    `set_client_inset` tells the compositor where the visible frame is.
- **Compact.** It's a fixed 400 × ~360 px window with the density of the tool
  options panel: 22 px rows and extra-small text. The shortcuts are in two
  columns, actions on the left and tools on the right, so nothing scrolls.

- **Appearance.** Theme: Dark, Light or System.
- **Saving.** The default save location, chosen with the portal's folder
  picker. This is where the Save dialog starts.
- **Shortcuts.**
  - *Global capture shortcut.* On Wayland an app can't set its own global
    shortcut. The page shows the trigger the desktop reports, and "Change…"
    calls the portal's `ConfigureShortcuts`, which opens the desktop's own
    editor. This was verified on KDE. `ShortcutsChanged` updates the display.
  - *In-overlay shortcuts.* Copy, save, undo, redo, delete and the nine tools
    can be rebound: click one, then press the new key. A key can do only one
    thing, so taking a key unbinds whatever had it. Esc, Enter and the
    text-editing keys are fixed.
- **About.** The version and build number.

The UI crate owns the `Config` model and applies it (`apply_config` sets the
theme and rebinds keys). The binary owns the file.

---

## 6. Document model, editing and undo (`core::document`)

### 6.1 Shapes

A **Document** is the selection rect plus an **ordered list of shapes**. Each
shape has a stable `ShapeId` and a style. List order is both the z-order and
the **placement order**.

| Shape | Data |
|---|---|
| Rect | rect; stroke, fill or both |
| Ellipse | bounding rect; stroke, fill or both |
| Line | start and end points; arrowhead on start/end; dash pattern |
| Freehand | smoothed pointer samples; width, color, pattern; whether it's a highlighter |
| Text | anchor point, string, size |
| Blur | rect, strength |
| Obfuscate | rect, block size, random seed (stable across re-renders) |
| Step | center point, appearance. **No stored number.** |

Tool *defaults* (last-used color, width, …) live in config, not in the
document. Each placed shape carries its own copy of its style.

**Freehand strokes** (pen and highlighter) keep the pointer samples (at least
0.5 logical px apart) while drawing and store them smoothed: each sample is
averaged with its neighbours within 3.5 px of stroke length, twice
(`smooth_stroke`). The stroke's ends stay put. Without this, pixel-snapped or
jittery input shows as stair-steps along the edges, however well the edges are
anti-aliased; the preview's coverage already matches tiny-skia's to within one
16th. When the stroke ends the samples are simplified
(Ramer–Douglas–Peucker, 0.35 logical px), which cuts a typical stroke by
about 4×. That matters because GPUI redraws every visible stroke each frame. Both
renderers draw the samples as quadratic curves through their midpoints (shared
`render::freehand_geometry`), with round caps and joins. Dashes are sized so that, caps included, they show 3 widths long with gaps of 2, like dashed lines. Dots are near-zero
dashes that the round caps turn into circles. GPUI strokes paths with
tiny-skia's stroker and fills them non-zero, exactly as the export does, so a
translucent stroke never darkens where it crosses itself. Shift makes the
stroke a straight line snapped to 45°. Freehand strokes are move-only.

### 6.2 Step numbering

A step's number is derived: it equals the step's **1-based position among the
Step shapes in placement order**.

- Remove step 2 of 3, and the old step 3 now reads **2**.
- Undo the removal, and it reads **3** again.
- The next step placed is always (current step count + 1).

Moving a step doesn't change its number, because moving doesn't change
placement order.

If z-order controls (bring to front, send to back) are added later, z-order
and placement order separate. Shapes would then need an explicit placement
sequence for numbering. v1 has no z-order controls.

### 6.3 Moving and editing placed annotations

Placed annotations stay editable, so the user isn't forced to rely on undo.

- **Hit-testing** is a `core` function: given a point in canvas px, return
  the topmost shape hit plus the hit part (body, edge or a specific handle).
  The tolerance scales with zoom and DPI.
  - **Unfilled** rects, ellipses, lines and arrows hit on their stroke only.
    That way you can still draw *inside* an outlined box.
  - **Filled** shapes, text and steps hit on their body.
  - **Blur and obfuscate** hit only on their edges and handles, so you can
    draw a new blur region over an existing one.
  - **With the pen or highlighter active**, nothing is grabbed except the
    selected shape's handles, so a stroke can start on top of another
    annotation. Without a tool, strokes are grabbed along their width.
- **Hover-to-move works with any tool but the pen and highlighter.** Hovering a shape shows a move
  cursor:
  - click selects it (handles appear);
  - dragging moves it;
  - pressing on empty canvas draws with the current tool.
- **A selected shape** offers:
  - resize or endpoint handles;
  - Delete or Backspace to remove it;
  - Ctrl+D to duplicate it (later);
  - restyling: changing color or width in the tool options applies to the
    selected shape;
  - in-place re-editing of text with a double-click.
- **Esc** first deselects a selected shape. A second Esc closes the overlay.

### 6.4 History

Undo and redo use **snapshots**, not a command pattern.

- Each committed edit pushes an immutable snapshot of (selection, shapes),
  shared via `Arc`. Edits include placing, moving, resizing, restyling,
  deleting and changing the selection.
- Undo and redo move a cursor through the snapshots.
- A move or resize drag is **one** history entry, committed on mouse-up.
- Shape lists are tiny, so snapshots are cheap. Unlike inverse commands, they
  can't drift out of sync.

Step numbering is derived from the snapshot, so undo and redo always show
correct numbers.

---

## 7. Keyboard shortcuts (overlay)

| Keys | Action |
|---|---|
| Ctrl+C | Copy the image to the clipboard and close |
| Ctrl+S | Save to disk |
| Ctrl+U | **Reserved:** upload (no provider yet; shows "not configured") |
| Enter | Same as Ctrl+C |
| Ctrl+Z | Undo |
| Ctrl+Shift+Z, Ctrl+Y | Redo |
| Delete, Backspace | Delete the selected annotation |
| Ctrl+V | Paste text into the text annotation or color field being edited |
| Esc | Step back: close the color picker, finish text, deselect the annotation, deselect the tool, then close the overlay |
| Double-click (Selecting) | Select the monitor under the cursor |
| Shift+double-click (Selecting) | Select the entire capture |
| R, E, L, P, H, T, B, O, N | Switch tool; pressing the active tool's key again toggles its options |

Shortcuts are GPUI actions bound in a keymap. Copy, save, undo, redo, delete
and the tool keys are user-configurable in Settings (§5.5).

---

## 8. Rendering

**Requirement:** the overlay must stay smooth on low-powered devices. Frame
cost during a gesture must not depend on the size of the selection.

Two renderers share one set of geometry functions:

- **Live preview: GPU.** Every frame, vector annotations are drawn as GPUI
  primitives (`crabshot-ui/src/paint.rs`), clipped to the selection:
  - rectangles and steps as quads;
  - ellipses, lines and arrowheads as paths;
  - text through GPUI's text system.

  Nothing is rasterized on the CPU for these, so their cost doesn't change
  with region size.
- **Export: CPU.** Copy and save use tiny-skia and cosmic-text
  (`core::render`), which gives a deterministic, testable result.
- **Shared geometry.** Both renderers take line and arrow geometry, text
  padding, line heights and step label sizing from `core::render`
  (`line_geometry`, `text_padding`, and the constants). GPUI's Linux text
  stack is also cosmic-text. Preview and export can differ only in
  antialiasing: measured on a test scene, 97% of pixels are identical and the
  mean difference is 0.2/255.

### Effect tiles

GPUI has no custom shaders, so blur and obfuscate are the only parts of the
preview rendered on the CPU. Each effect shape gets its **own tile**, cached
in the session:

- A tile covers only the effect's rect (clipped to the selection), not the
  whole selection.
- A tile is re-rendered only when the effect, or a shape beneath it that
  overlaps it, changes. `core::render::effect_plan` computes exactly which
  shapes and which region feed a tile, including lower effects it depends on.
- **Exact tiles are pixel-identical to the export** (tested), because they run
  the same code over the same pixels.
- **Draft tiles** are used while a gesture is in progress and replaced by an
  exact tile on release:
  - blur is computed at reduced resolution;
  - obfuscate is computed at 4 px per block;
  - the GPU scales both up.
- The box blur runs across threads for large tiles. The result is identical
  to the single-threaded one.

UI chrome is also native GPUI: the dim mask, selection border and handles, the
bounds and handles of the selected annotation, toolbars, and the text caret.

### Measured performance

Release build, 2× 1080p (one at 240 Hz), whole-desktop selection with 12
lines underneath, one simulated pointer move per frame:

| Gesture | Frame time |
|---|---|
| Rectangle or ellipse dragged across a monitor | 4.17 ms (display-limited) |
| Blur growing to 600×400 | 4.16 ms (display-limited) |
| Blur growing to a full monitor | 5.1 ms |
| Obfuscate growing to a full monitor | 10.1 ms |

Notes:

- The first design composited the whole selection on the CPU and re-uploaded
  it on every pointer move: 8 ms plus an 8 MB texture upload at 1080p, and
  380 ms in an unoptimized debug build.
- To reproduce: `CRABSHOT_SELFTEST=bench crabshot capture`.
  `CRABSHOT_SELFTEST=scene` draws one of everything and writes the export to
  `target/selftest-export.png` for comparing against the screen. Both live in
  `src/selftest.rs`.
- For CPU-only tile timings:
  `cargo run --release -p crabshot-core --example preview_cost`.
- Overlay windows set `inactive_frame_interval: None`. GPUI otherwise caps
  inactive windows at ~30 fps, and with one overlay per monitor only one
  window is ever active.
- The dev profile optimizes dependencies and `crabshot-core`, so `cargo run`
  builds are usable.

### Effects

Blur and obfuscate apply to the composite of **everything below them** in
order, the same as in any layer editor.

- **Blur:** three-pass box blur (a fast Gaussian approximation) with a
  configurable radius.
- **Obfuscate:** content-aware and irreversible, in three steps:
  1. The region is averaged into blocks.
  2. Each block becomes a seeded random mix of three blocks from its 5×5
     neighbourhood.
  3. A blur of half a block melts the grid into soft splotches.

  Every output color is a blend of colors from the content, as with a blur.
  But which neighbours went where can't be recovered, so the content can't
  either. Plain pixelation and weak blur can be partly reversed on text;
  obfuscate exists to prevent that. The seed is random per shape and is never
  exported.
- Exports always bake effects into the pixels. Nothing layered or reversible
  leaves the app.

### Output

- **Copy.** PNG-encode on a background thread, then serve it with
  `wl-clipboard-rs` over `ext-data-control-v1` on a dedicated thread. Serving
  continues until another app takes the clipboard.
  - GPUI's Wayland clipboard can't be used for this: it only offers text MIME
    types.
  - Data-control needs no focus or input serial, so a copy keeps working after
    the overlay closes.
  - GNOME has no data-control. The fallback there is to patch GPUI to offer
    `image/png`; deferred.
  - On X11, use `arboard` or x11rb selections.
- **Save.** The portal file chooser (GPUI's `prompt_for_new_path` uses it on
  Linux), plus an optional quick-save to a configured folder using a filename
  template such as `Screenshot_%Y-%m-%d_%H-%M-%S.png`.
- **Upload.** See §9.

---

## 9. Upload (reserved)

No implementation for now. The design only leaves room for it.

- **The `Uploader` trait** lives in `core::upload`. It takes encoded image
  bytes and returns either a URL (plus an optional delete URL) or an error.
  The platform thread runs it.
- **Providers** come from config. With no provider configured:
  - the Upload button is hidden;
  - Ctrl+U shows a short "no upload provider configured" notice.
- **On success:** copy the URL to the clipboard and show a toast.
- **Privacy rule:** nothing is ever uploaded without an explicit user action.
  There is no auto-upload by default.

---

## 10. Theme

The UI chrome uses **Tailwind's Stone (warm gray)** with **Ferris orange** as
the only accent.

- Components use **semantic tokens** from `crabshot-ui/src/theme.rs`, never
  raw hex values.
- There is a **dark** and a **light** variant. Settings chooses Dark, Light
  or System (follow the desktop). Dark is the default.
- Colors drawn over the screenshot itself are the **same in both themes**,
  because the content underneath isn't ours to theme. That covers the dimming,
  the selection border and the handles.

**Stone** is used for surfaces, text and everything neutral. **Ferris orange**
(`#F74C00`, the color of Rust's mascot) marks everything active or
highlighted. Slate is not used.

| Token | Dark | Light |
|---|---|---|
| `surface` (toolbars, panel, settings window) | stone-900 @ 95% | stone-50 @ 95% |
| `surface_raised` | stone-800 `#292524` | stone-200 `#e7e5e4` |
| `surface_hover`, `border` | stone-700 `#44403c` | stone-300 `#d6d3d1` |
| `text` | stone-100 `#f5f5f4` | stone-900 `#1c1917` |
| `text_muted` | stone-400 `#a8a29e` | stone-500 `#78716c` |
| `accent` | Ferris orange `#F74C00` | same |
| `accent_hover` (hovered active item) | `#FF6A26` (lighter) | `#D94300` (darker) |
| `accent_fg` (text on orange) | white | same |
| `knob` (slider knobs) | stone-100 `#f5f5f4` | white |
| `readout_bg` / `readout_text` | stone-800 / stone-200 | stone-100 / stone-800 |
| `dim_overlay` (both themes) | stone-950 @ 55% | same |
| `selection_border` (both themes) | Ferris orange | same |
| `handle_fill` (both themes) | white, with an orange border | same |

The accent covers:

- the active tool, and active option and theme buttons;
- toggles that are on, the selected color swatch, and slider fills;
- the selection border and handles;
- the selected annotation's outline, and a valid hex field.

The **annotation colors are separate from the UI theme**, because
annotations need high-contrast colors on any screenshot.

- The standard swatches are Tailwind 500s: red, yellow, orange, blue and
  green. Any other color comes from the picker.
- The defaults:
  - the main color is red-500;
  - shape fill is yellow-500 at 35%, so a filled rectangle works as a
    highlighter;
  - text background is stone-950 at 70%.

---

## 11. Config and packaging

- **Config file:** `~/.config/crabshot/config.toml` (serde + toml,
  `crabshot_ui::Config`). The settings page edits it.
  - It currently holds `theme` (`dark`, `light` or `system`), `save_dir`, and
    `[keys]`, which lists only the shortcuts that differ from their defaults.
  - A missing file means defaults. An invalid file is reported and ignored,
    so a typo can't stop the app from starting. An invalid key falls back to
    that shortcut's default.
  - Not stored yet: the filename template and image format, capture backend
    overrides, tool defaults, and upload providers.
- **Build number.** `build.rs` stamps the binary with its UTC build time
  (`YYYYMMDD.HHMM`, honoring `SOURCE_DATE_EPOCH`) and the short commit hash
  when the build runs inside a git checkout with commits.
- **The `.desktop` file is required.** It lives at
  `packaging/linux/dev.crabshot.Crabshot.desktop` and provides:
  - the app ID. Without it, the portal rejects `CreateSession` with "An app id
    is required";
  - authorization for the KWin restricted interface on KWin ≤ 6.7;
  - autostart via `~/.config/autostart`.

  GLib skips an entry whose `Exec` can't be found, so during development
  `scripts/dev-install-desktop-entry.sh` installs a hidden copy with `Exec`
  pointing at the build output.
- **Main crates:**
  - UI: `gpui` (pinned git rev)
  - rendering and export: `tiny-skia`, `cosmic-text`, `image`
  - D-Bus and portals: `zbus` 5, `ashpd` 0.13 with `async-io` (never `tokio`; see §1)
  - capture: `wayland-client`, `wayland-protocols`, `x11rb`
  - clipboard: `wl-clipboard-rs` (ext-data-control)
  - tray: `ksni`
  - runtime and app plumbing: `smol` (platform thread), `clap`, `serde`, `toml`, `tracing`, `thiserror`/`anyhow`
- **Release files** come from `scripts/package-linux.sh`, which writes to
  `dist/`:
  - `crabshot-<version>-<arch>.tar.gz`: the binary, desktop entry and icon in
    a `bin/` and `share/` layout, plus `install.sh`. It installs into
    `~/.local` (or `$PREFIX`) and writes an absolute `Exec`, so it works
    without `~/.local/bin` on `PATH`.
  - `Crabshot-<version>-<arch>.AppImage`, built with appimagetool. It bundles
    the libraries the binary links, except glibc and libxcb. Wayland, Vulkan
    and fontconfig are loaded at runtime from the system. `AppRun --install`
    writes the desktop entry with `Exec` set to the AppImage's own path,
    because the mounted path changes every run and the portal needs the entry.
  - `SHA256SUMS`.

- **The Windows installer** comes from `scripts/package-windows.ps1`, which
  builds `dist/Crabshot-<version>-x86_64.msi` from
  `packaging/windows/crabshot.wxs` with WiX. The version is pinned to 6.0.2,
  because v7 and later require accepting the OSMF EULA. The script uses a
  `wix` on `PATH`, or installs one as a .NET tool into `target/tools`. From
  `assets/icon-128.png` it also draws the `.ico` and the setup's two pictures,
  which replace WiX's red ones: the logo on the app's dark surface for the
  first and last pages, and the logo at the right of the banner on the others.
  - **Scope.** The install is per machine, into Program Files, with a Start
    menu shortcut and an entry in the installed apps list. The install folder
    is kept in `HKLM\Software\Crabshot` so upgrades reuse it.
  - **Start at sign-in** is a checkbox in the setup, on by default. It writes
    `HKCU\...\CurrentVersion\Run\Crabshot` for the installing user. An upgrade
    keeps the current choice, and `AUTOSTART=0` turns it off for a quiet
    install.
  - **Replacing a running copy.** Before checking for files in use, the
    installer runs `crabshot quit`. On Windows, `quit` waits up to 10 s for the
    daemon to exit, so the exe is free when the files are replaced.
  - **The C runtime is linked statically** (`.cargo/config.toml`), so the exe
    doesn't need the Visual C++ Redistributable.

  `.github/workflows/release.yml` runs both scripts by hand
  (`workflow_dispatch`). The Linux build runs in an `ubuntu:22.04` container,
  for a glibc 2.35 baseline, and the Windows build on `windows-latest`. Given a
  tag matching `Cargo.toml`'s version, it attaches the files and one
  `SHA256SUMS` to a draft release.
- **Flatpak** comes later. It loses the KWin backend, leaving the portal and
  possibly the ext/wlr protocols.

---

## 12. Order of work

### Spikes (throwaway, de-risk first)

The spike crates were deleted once the real crates replaced them. Their
findings are kept below.

- **A. GPUI overlay.** Layer-shell windows on every KDE output showing a
  static image pixel-for-pixel at fractional scale, with exclusive keyboard
  focus and a pointer drag that crosses monitors. *Everything depends on
  this.*
- **B. KWin ScreenShot2.** Per-screen capture through an installed `.desktop`
  file.
- **C. GlobalShortcuts portal.** It triggers an action on KDE.
- **D. Clipboard persistence.** An image stays pasteable after the overlay
  window closes.

### Spike A results (2026-11-27, KDE Plasma Wayland, 2× 1920×1080 @ scale 1)

- ✅ **Layer-shell overlays.** GPUI's `WindowKind::LayerShell` works at the
  pinned rev with these settings:
  - layer Overlay;
  - anchored to all edges;
  - `exclusive_zone = -1`;
  - exclusive keyboard.

  Each surface binds to its output via `WindowOptions::display_id` and covers
  the KDE panel.
- ✅ **Pixel-exact display.** Spectacle captures of the test pattern verify:
  - 1px checkerboards survive unchanged (126,405 of 126,405 px exact per
    monitor);
  - the grid is aligned;
  - the 1px edge frame is intact.

  So each monitor's image is shown 1:1 with no offset or resampling.
- ✅ **Latency** (release build):
  - cold process to both monitors rendered: ~120 ms;
  - **warm reopen in a running process: ~30 ms**, well under the 150 ms
    target.
- ✅ **The daemon model works.** With `QuitMode::Explicit`, the process keeps
  running with zero windows. GPUI's Linux default, `LastWindowClosed`, would
  have killed the daemon.
- ⚠️ **GPUI's display bounds are wrong under fractional scaling.** It divides
  `wl_output` geometry by the integer scale and ignores `xdg_output`. Crabshot
  therefore enumerates monitors itself:
  - the layout comes from `xdg_output`;
  - the physical size comes from the `wl_output` mode;
  - monitors are matched to GPUI displays by `uuid_v5(DNS, connector name)`,
    which mirrors GPUI's `PlatformDisplay::uuid`.
- ⚠️ **GPUI's default UI font `.SystemUIFont` doesn't resolve** in this
  environment and falls back to another font. The UI must set an explicit font
  family.
- ⏳ **Still to verify:**
  - an interactive drag across monitors (implicit pointer grab);
  - double-click and Shift+double-click;
  - Esc with exclusive keyboard;
  - fractional scaling (needs a scaled output; the code handles it, but it's
    untested).

**Dependency notes.** GPUI is a git dependency pinned to
`a0e666ae930a85ab38947e2d49222b0ea99f1c2f`, because crates.io 0.2.2 has no
layer-shell support. Zed's `[patch.crates-io]` entries (calloop, async-task,
async-process) must be mirrored in our workspace, since patches don't carry
over to dependents. The toolchain is pinned to 1.100.0 to match Zed.

### Spike B results: KWin capture

- ✅ **The protocol works as expected.** `CaptureScreen(connector name,
  {native-resolution, include-cursor}, pipe fd)` replies first with
  `type, format, width, height, stride, scale`; KWin then writes
  `stride × height` raw bytes into the pipe.
- ✅ **Correct per-monitor results.** Each monitor's size and scale match the
  `xdg_output` layout from Spike A. The format here was RGBX8888
  (`QImage::Format` 16). The backend must also handle ARGB32 variants.
- ✅ **Fast.** Both monitors in ~12 ms sequentially and **~7 ms in parallel**.
  Converting each monitor to RGBA takes ~3 ms.
- ✅ **No authorization needed on KWin 6.8.** An unpackaged binary was
  allowed: KWin 6.8.0 removed the per-call permission check that ≤ 6.7 had.
- ⏳ **Fractional scaling and HDR output formats** are untested.

### Spike C results: GlobalShortcuts portal

- ✅ **The app ID must resolve to a `.desktop` file.** It's claimed via
  `ashpd::register_host_app("dev.crabshot.Crabshot")`. If the portal can't
  find a matching `.desktop` file, both registration and `CreateSession`
  fail.
- ✅ **First bind shows KDE's approval dialog.** The preferred trigger
  `CTRL+SHIFT+Print` was kept. Later runs reuse the stored binding with no
  dialog (the bind returns in under 1 ms).
- ✅ **Activations arrive.** The binding shows up as the kglobalaccel
  component `dev_crabshot_Crabshot`. Triggering it with `invokeShortcut`
  delivered `Activated` signals.
- ⏳ **A physical key press** hasn't been tested yet. It goes through the same
  kglobalaccel path.
- ⚠️ **ashpd must use `async-io`**, not `tokio`; see §1.

### Spike D results: clipboard

- ❌ **GPUI's Wayland clipboard is text-only when writing**: `send()` only
  writes text and only text MIME types are offered. It can't publish images.
- ✅ **`wl-clipboard-rs` 0.9.5 works.**
  - A windowless process took the clipboard in under 1 ms via
    `ext_data_control_manager_v1`. KWin only withholds this protocol from
    sandboxed clients.
  - The host's `wl-paste` got back exactly the bytes we copied.
- ⚠️ **The daemon must keep serving.** When the copying process exits, Klipper
  re-serves a re-encoded copy, not our bytes.

### Build order

1. ✅ **`core`** (`crates/crabshot-core`, 36 tests):
   - geometry and toolbar placement
   - document, hit-testing and step numbering
   - history
   - renderer
   - all of the above with tests

   `cargo run --release -p crabshot-core --example render_demo` writes
   `target/render-demo.png`, showing every annotation type. Rendering it takes
   ~10 ms for 860×480.
2. **Capture backends:** KWin ✅ (`crates/crabshot-capture`), then the
   portal, then X11.
3. ✅ **Overlay and selection** (`crates/crabshot-ui`): cross-monitor drag,
   double-click and Shift+double-click, selection handles, Re-select.
4. ✅ **Toolbars and tools:** drawing, hover-to-move, selected-shape editing.
5. ✅ **Daemon, tray, IPC, clipboard and save** (`src/`).

   **Measured** on 2× 1080p: the capture takes ~16 ms, and the overlay is open
   ~85 ms after the `crabshot capture` D-Bus call.

   **Behaviour choices made during implementation:**
   - Copy (button, Ctrl+C or Enter) copies and closes the overlay, returning
     the daemon to idle.
   - With no tool active, dragging inside the selection moves it. Dragging
     outside starts a new selection, and annotations stay where they are.
   - Save closes the overlay first, because the portal file dialog would open
     underneath it. If the portal is unavailable, it falls back to
     `~/Pictures/Screenshots/Screenshot_<timestamp>.png`.
   - Shift while drawing makes boxes square and snaps lines to 45°.
   - Text editing is basic: typing appends, Backspace deletes, Shift+Enter
     adds a newline, and Enter or Esc commits. There's no IME and no caret
     movement yet.

   **Not built yet:** loading tool settings from the config file, and a tray
   icon of our own (it currently uses the theme's `accessories-screenshot`).
6. **wlroots backends and the GNOME fallbacks.**
7. **Later:** upload providers, light theme, magnifier loupe, bars dragged
   across monitors, z-order controls.
