# Genshin-helper — Linux Port (Wayland / Hyprland)

Unofficial Linux port of [`tuanminh26596/Genshin-helper`](https://github.com/tuanminh26596/Genshin-helper), maintained in [`KayKayDoubleu/Genshin-helper`](https://github.com/KayKayDoubleu/Genshin-helper).

Tested on **Arch Linux** with **Hyprland** (Wayland) and **Brave / Chromium** (unpacked MV3 extension).

> [!NOTE]
> This fork focuses on getting the core overlay, radar map, Mini HUD compass, browser extension sync, window switching, and hotkeys running natively on Wayland/Hyprland. Windows-only simulation and test tooling (`gh-sim`) is not ported.

---

## Table of Contents

- [Features Working on Linux](#features-working-on-linux)
- [How It Works (Architecture)](#how-it-works-architecture)
- [What Changed vs. Upstream](#what-changed-vs-upstream)
- [Requirements](#requirements)
- [Installation & Build](#installation--build)
- [Configuration (Required Steps)](#configuration-required-steps)
  - [1. Browser Extension & ID Whitelist](#1-browser-extension--id-whitelist)
  - [2. Multi-Monitor Overlay Offset](#2-multi-monitor-overlay-offset)
  - [3. Hotkeys Setup (FIFO + Hyprland)](#3-hotkeys-setup-fifo--hyprland)
- [How to Use](#how-to-use)
- [Complete Hotkey Reference](#complete-hotkey-reference)
- [Troubleshooting & FAQ](#troubleshooting--faq)
- [Known Limitations](#known-limitations)
- [Credits](#credits)

---

## Features Working on Linux

- **Live Browser Extension Sync** — persistent `ON` connection over `127.0.0.1:8765` with Brave / Chromium MV3 extensions.
- **Live Radar Map Overlay** — Wayland layer-shell (`zwlr_layer_shell_v1`) map overlay with pins/chests rendered above the game.
- **Mini HUD & Spot Card (Compass Widget)** — toggleable on/off reliably without losing the Wayland surface.
- **Window Focus Switching** — toggles focus between the game (`Genshin Impact` / `原神`) and the browser via `hyprctl`.
- **Global Hotkeys via FIFO** — compositor-driven keybinds writing to `/tmp/gh-hotkeys.fifo`.

---

## How It Works (Architecture)

~~~text
+-----------------------------------+       HTTP / WS (port 8765)       +-----------------------------------+
|  Browser (Brave / Chromium)       | <-------------------------------> |  GenshinHelper (gh-app)           |
|  Unpacked MV3 Extension           |                                   |  sync_server.rs (gh-net)          |
+-----------------------------------+                                   +---------+---------------+---------+
                                                                                  |               |
                                                                zwlr_layer_shell_v1               | hyprctl eval (Lua)
                                                                (gh-hud)          |               | (WindowSwitcher)
                                                                                  v               v
                                                                        +-----------------------------------+
                                                                        |  Hyprland / Wayland               |
                                                                        |  - Live Radar & Mini HUD overlays |
                                                                        |  - Game <-> Browser focus switch  |
                                                                        +-----------------+-----------------+
                                                                                          ^
                                                                                          | hl.bind / bind
                                                                                          | echo <action> >
                                                                                          v
                                                                        +-----------------------------------+
                                                                        |  /tmp/gh-hotkeys.fifo             |
                                                                        |  (read by GH_LinuxHotkeys thread) |
                                                                        +-----------------------------------+
~~~

---

## What Changed vs. Upstream

| Component | Location | Change |
| :--- | :--- | :--- |
| **Extension ID whitelist** | `rust/crates/gh-net/src/sync_server.rs` | Whitelisted the unpacked extension ID `nfkijdoblmphmdljfogooajhbldkeojh`. |
| **Loopback peer inspector** | `rust/crates/gh-net/src/sync_server.rs` | Disabled Windows-only `LoopbackPeerInspector` on non-Windows targets to fix `403 Forbidden` on `GET` requests lacking an `Origin` header (common with Brave / MV3 service workers). |
| **Window switching** | `WindowSwitcher` (Linux impl) | Implemented focus switching via `hyprctl eval` using Hyprland Lua syntax: `hl.dispatch(hl.dsp.focus({ window = 'address:{addr}' }))`. |
| **Multi-monitor offset** | `rust/crates/gh-hud/src/layered_linux.rs` | Adjusted layer-surface margin calculation (`ls.set_margin(...)`) so overlays handle negative/offset monitor coordinates (tested with `eDP-1` at `x=1920`). |
| **Mini HUD toggle fix** | `rust/crates/gh-hud/src/layered_linux.rs` | Changed `LayeredWindow::hide()` from `self.wl.hide_surface()` (`attach(None, 0, 0); commit()`) to `self.wl.destroy_surface()`. Previously, unmapping the layer surface prevented the Mini HUD from reappearing on the second toggle. |
| **Linux global hotkeys** | `rust/crates/gh-win32/src/lib.rs` | Replaced Windows keyboard hooks with a `GH_LinuxHotkeys` thread that creates `/tmp/gh-hotkeys.fifo` via `mkfifo` and dispatches matching commands line-by-line. |

---

## Requirements

- **OS:** Linux (tested on Arch Linux)
- **Compositor:** Wayland compositor with `zwlr_layer_shell_v1` support (tested on **Hyprland** with Lua `hl.*` config / `hyprctl eval`)
- **Toolchain:** Rust (`cargo`)
- **System tools:** `mkfifo` (standard `coreutils`), `hyprctl` (for window switching & live binds)
- **Browser:** Chromium-based browser (Brave, Chromium, etc.) capable of loading an unpacked MV3 extension

---

## Installation & Build

The Rust workspace lives inside **`rust/`** (not at the repository root).

> [!IMPORTANT]
> Always pass **`-p gh-app`** to `cargo build`. Building the full workspace fails on Linux because `gh-sim` still references Windows-only OCR, audio, gamepad, and system memory APIs.

### 1. Clone the repository

~~~bash
git clone https://github.com/KayKayDoubleu/Genshin-helper.git
cd Genshin-helper
~~~

*(If your default checkout doesn't contain the Linux changes yet, switch to the port branch with `git checkout linux-port`.)*

### 2. Build the backend binary

**Debug build (faster compile):**

~~~bash
cargo build --manifest-path rust/Cargo.toml -p gh-app
~~~

Binary output: `./rust/target/debug/GenshinHelper`

**Release build (recommended for daily use):**

~~~bash
cargo build --release --manifest-path rust/Cargo.toml -p gh-app
~~~

Binary output: `./rust/target/release/GenshinHelper`

### 3. Run

~~~bash
# Debug
./rust/target/debug/GenshinHelper

# Or Release
./rust/target/release/GenshinHelper
~~~

The sync server starts listening on **`127.0.0.1:8765`**, and the hotkey listener creates **`/tmp/gh-hotkeys.fifo`**.

> [!TIP]
> After rebuilding, always make sure you kill any previously running instance first (`pkill -f GenshinHelper`) and run the exact profile you rebuilt (`debug` vs. `release`).

---

## Configuration (Required Steps)

### 1. Browser Extension & ID Whitelist

1. Open your browser's extensions page (e.g., `brave://extensions` or `chrome://extensions`).
2. Enable **Developer mode**.
3. Click **Load unpacked** and select the browser extension directory from the repository.
4. Copy the generated **Extension ID** shown on the extension card.
5. Check whether it matches **`nfkijdoblmphmdljfogooajhbldkeojh`**.
   - **If it matches:** you're good to go.
   - **If it differs:** add your Extension ID to the whitelist in **`rust/crates/gh-net/src/sync_server.rs`**, then rebuild with `cargo build --manifest-path rust/Cargo.toml -p gh-app` (or `--release`) and restart `GenshinHelper`.
6. With `GenshinHelper` running, confirm the extension connects and stays **`ON`**.

### 2. Multi-Monitor Overlay Offset

In `rust/crates/gh-hud/src/layered_linux.rs`, the layer-surface left margin currently applies a hardcoded offset for negative `px` coordinates:

~~~rust
ls.set_margin(py.max(0), 0, 0, if px < 0 { (px + 1920).max(0) } else { px });
~~~

Check your monitor positions with:

~~~bash
hyprctl monitors
~~~

If your layout does **not** have a `1920px`-wide monitor offset (e.g., different resolution or single monitor where overlays clip/shift), adjust the `1920` offset in `rust/crates/gh-hud/src/layered_linux.rs` and rebuild `gh-app`.

### 3. Hotkeys Setup (FIFO + Hyprland)

Because Linux doesn't use Windows low-level keyboard hooks, `GH_LinuxHotkeys` reads commands line-by-line from **`/tmp/gh-hotkeys.fifo`**.

Each line is trimmed and lowercased, then matched against **either**:
- the **action name** (e.g., `nav_mark`, `radar_toggle`, `nav_toggle`), **or**
- the **default hotkey string** (e.g., `alt+f`, `alt+x`).

Using action names is recommended because they stay clear and independent of key remaps.

#### Quick sanity test (with `GenshinHelper` running)

~~~bash
echo radar_toggle > /tmp/gh-hotkeys.fifo   # Toggle Live Radar Map
echo nav_toggle > /tmp/gh-hotkeys.fifo     # Toggle Mini HUD / compass
echo nav_mark > /tmp/gh-hotkeys.fifo       # Mark current pin as found
~~~

#### Option A: Activate immediately for the current Hyprland session (`hyprctl eval`)

This takes effect right away without editing config files (resets on Hyprland restart):

~~~bash
hyprctl eval '
hl.bind("ALT + grave", hl.dsp.exec_cmd("sh -c \"echo radar_toggle > /tmp/gh-hotkeys.fifo\""))
hl.bind("ALT + X",     hl.dsp.exec_cmd("sh -c \"echo nav_toggle > /tmp/gh-hotkeys.fifo\""))
hl.bind("ALT + F",     hl.dsp.exec_cmd("sh -c \"echo nav_mark > /tmp/gh-hotkeys.fifo\""))
hl.bind("ALT + T",     hl.dsp.exec_cmd("sh -c \"echo nav_undo > /tmp/gh-hotkeys.fifo\""))
hl.bind("ALT + E",     hl.dsp.exec_cmd("sh -c \"echo nav_next > /tmp/gh-hotkeys.fifo\""))
hl.bind("ALT + Q",     hl.dsp.exec_cmd("sh -c \"echo switch > /tmp/gh-hotkeys.fifo\""))
'
~~~

Expected output: `ok`.

#### Option B: Persist in Hyprland Lua config (`~/.config/hypr/*.lua`)

Add these lines directly to your Hyprland Lua config file (do **not** wrap in `hyprctl eval`):

~~~lua
-- Core controls
hl.bind("ALT + grave", hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo radar_toggle > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + X",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_toggle > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_mark > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + T",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_undo > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + E",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_next > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + Q",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo switch > /tmp/gh-hotkeys.fifo'"))

-- Optional: guide, layout, unlock, detour, routes & debug
hl.bind("ALT + H",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_guide > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + N",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_guide_next > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + V",     hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_detour > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F2",    hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_unlock > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F3",    hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_layout > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F5",    hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo route_prev > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F6",    hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo route_next > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F7",    hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo route_stop > /tmp/gh-hotkeys.fifo'"))
hl.bind("ALT + F12",   hl.dsp.exec_cmd("sh -c 'pgrep -x GenshinHelper >/dev/null && echo debug > /tmp/gh-hotkeys.fifo'"))
~~~

*(The `pgrep -x GenshinHelper >/dev/null &&` guard prevents `echo` from hanging on a leftover FIFO pipe when the app is closed.)*

#### Option C: Persist in classic `hyprland.conf` (`~/.config/hypr/hyprland.conf`)

~~~ini
bind = ALT, grave, exec, sh -c 'pgrep -x GenshinHelper >/dev/null && echo radar_toggle > /tmp/gh-hotkeys.fifo'
bind = ALT, X, exec, sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_toggle > /tmp/gh-hotkeys.fifo'
bind = ALT, F, exec, sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_mark > /tmp/gh-hotkeys.fifo'
bind = ALT, T, exec, sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_undo > /tmp/gh-hotkeys.fifo'
bind = ALT, E, exec, sh -c 'pgrep -x GenshinHelper >/dev/null && echo nav_next > /tmp/gh-hotkeys.fifo'
bind = ALT, Q, exec, sh -c 'pgrep -x GenshinHelper >/dev/null && echo switch > /tmp/gh-hotkeys.fifo'
~~~

> [!TIP]
> **`Alt + F` conflict warning:** In-game interact/loot pickup uses `F` (sometimes colliding when holding `Alt` to show the cursor). You can freely bind any other key in Hyprland (for example `G` or `Z`) — just keep `echo nav_mark > /tmp/gh-hotkeys.fifo` as the command.

---

## How to Use

1. **Start `GenshinHelper`** (`./rust/target/release/GenshinHelper` or `./rust/target/debug/GenshinHelper`).
2. **Open the interactive map in your browser** and make sure the extension badge stays **`ON`**.
3. **Launch Genshin Impact** (matched window titles: `Genshin Impact` or `原神`).
4. **Control everything with your Hyprland binds:**
   - Press **`` Alt + ` ``** (`radar_toggle`) to show or hide the **Live Radar Map** overlay.
   - Press **`Alt + X`** (`nav_toggle`) to show or hide the **Mini HUD** (compass & target spot card).
   - Press **`Alt + F`** (`nav_mark`) once you collect a chest/pin to mark it as found.
   - Press **`Alt + T`** (`nav_undo`) if you marked the wrong pin.
   - Press **`Alt + E`** (`nav_next`) to jump to the next target.
   - Press **`Alt + Q`** (`switch`) to flip focus between the game and your browser.

> [!NOTE]
> Make sure you paste `hl.bind(...)` or `bind = ...` lines into your **Hyprland config file**, not directly into bash. To run Lua binds directly from a terminal, always wrap them in `hyprctl eval '...'`.

---

## Complete Hotkey Reference

Default action names and key strings defined in `rust/crates/gh-core/src/config.rs` (and `rust/crates/gh-app/src/state.rs`):

| Action (FIFO command) | Default Key String | Function |
| :--- | :--- | :--- |
| `radar_toggle` | `` Alt + ` `` | Toggle **Live Radar Map** overlay |
| `nav_toggle` | `Alt + X` | Toggle **Mini HUD & Spot Card** (compass widget) |
| `nav_mark` | `Alt + F` | Mark current pin as found / collected |
| `nav_undo` | `Alt + T` | Undo last mark |
| `nav_next` | `Alt + E` | Advance to the next target |
| `nav_guide` | `Alt + H` | Toggle pin guide / description |
| `nav_guide_next` | `Alt + N` | Next step / slide in the guide |
| `nav_detour` | `Alt + V` | Set a temporary detour target |
| `nav_unlock` | `Alt + F2` | Unlock a locked target |
| `nav_layout` | `Alt + F3` | Cycle Mini HUD layout / position |
| `route_prev` | `Alt + F5` | Previous stop on the active route |
| `route_next` | `Alt + F6` | Next stop on the active route |
| `route_stop` | `Alt + F7` | Stop the active route |
| `switch` | `Alt + Q` | Switch window focus (game ↔ browser) |
| `debug` | `Alt + F12` | Trigger diagnostic debug bundle (`hotkey_debug`) |

---

## Troubleshooting & FAQ

### `error: could not find Cargo.toml`
You ran `cargo build` from the repo root instead of passing the manifest path:
~~~bash
cargo build --manifest-path rust/Cargo.toml -p gh-app
~~~

### `gh-sim` fails to compile (`E0425`, `E0599`, `E0308`)
You ran `cargo build` without `-p gh-app`. `gh-sim` depends on Windows-only symbols (`query_system_memory_mb`, `WindowsOcrService::recognizer_language_tag`, `AudioFeedback::with_sink`, and an older `GamepadManager::new` signature). Always specify **`-p gh-app`**.

### My code changes aren't taking effect
You probably built `--release` while still running `./rust/target/debug/GenshinHelper` (or vice versa). Check which binary is actually running:
~~~bash
pgrep -af GenshinHelper
~~~
Kill it, rebuild the matching profile, and relaunch:
~~~bash
pkill -f GenshinHelper
cargo build --release --manifest-path rust/Cargo.toml -p gh-app
./rust/target/release/GenshinHelper
~~~

### Extension disconnects or returns `403 Forbidden`
- Confirm `GenshinHelper` is running and listening on port `8765`.
- Confirm your browser's unpacked **Extension ID** matches the whitelist in `rust/crates/gh-net/src/sync_server.rs` (default: `nfkijdoblmphmdljfogooajhbldkeojh`). If you changed it, rebuild `-p gh-app` and restart the binary.

### Mini HUD (`Alt + X`) hides and won't come back
That bug was fixed in this port by switching `LayeredWindow::hide()` to `self.wl.destroy_surface()`. If you still see it:
1. Verify you're running a freshly built binary after that fix (`pgrep -af GenshinHelper`).
2. Inspect active Wayland layers before and after pressing `Alt + X`:
   ~~~bash
   hyprctl layers | grep -iE "GenshinHelper"
   ~~~
3. Verify the engine is active — `handle_nav_toggle_hotkey` returns early if `engine_active` is false.

### Hotkeys do nothing
1. Verify the FIFO exists: `ls -l /tmp/gh-hotkeys.fifo`.
2. Test directly without Hyprland: `echo radar_toggle > /tmp/gh-hotkeys.fifo`.
3. If the terminal command works but your keypress doesn't, check your Hyprland bind syntax (Lua vs. classic `hyprland.conf`).
4. Note that `update_binding`, `update_hotkey`, and `set_enabled` are no-op stubs on Linux — changing keys inside the app config/UI won't change Hyprland binds; edit your Hyprland config instead.

### Pressing a hotkey hangs in the background when `GenshinHelper` is closed
Standard POSIX FIFO behavior: writing to `/tmp/gh-hotkeys.fifo` blocks until a process opens it for reading. Use the `pgrep -x GenshinHelper >/dev/null &&` guard shown in the persistent config snippets above.

### Overlay shows up on the wrong monitor or gets clipped
Adjust the hardcoded `px + 1920` offset in `rust/crates/gh-hud/src/layered_linux.rs` to match your `hyprctl monitors` output, then rebuild `-p gh-app`.

---

## Known Limitations

- **`gh-sim` does not build on Linux** (Windows-only API references).
- **Hardcoded multi-monitor offset** (`px + 1920` for negative coordinates) in `rust/crates/gh-hud/src/layered_linux.rs`.
- **Window switcher targets Hyprland Lua syntax** (`hyprctl eval` with `hl.dispatch`). Other Wayland compositors (Sway, Niri, KDE, etc.) require adapting that call.
- **No native global keyboard/mouse hook** on Linux (`is_kb_hook_active`, `is_mouse_hook_active`, `set_enabled`, `update_binding`, and `update_hotkey` return `false`; `set_suppress_triggers` is a no-op; `get_display_name` returns the raw action name). Hotkeys must be configured in your compositor to write to `/tmp/gh-hotkeys.fifo`.
- **Key suppression doesn't apply** — the underlying key press still reaches the game (e.g., `Alt + F` if bound directly).

---

## Credits

- Original project: [`tuanminh26596/Genshin-helper`](https://github.com/tuanminh26596/Genshin-helper)
- Linux / Wayland / Hyprland port & documentation: [`KayKayDoubleu/Genshin-helper`](https://github.com/KayKayDoubleu/Genshin-helper)
