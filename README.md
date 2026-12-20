# Genshin-helper — Linux Port (Wayland / Hyprland)

Unofficial Linux port of [`tuanminh26596/Genshin-helper`](https://github.com/tuanminh26596/Genshin-helper) maintained on the **`linux-port`** branch of [`KayKayDoubleu/Genshin-helper`](https://github.com/KayKayDoubleu/Genshin-helper).

Tested on **Arch Linux** with **Hyprland** (Wayland) and **Brave / Chromium** (unpacked MV3 extension).

---

## What Changed vs. Upstream

| Component | File | Change |
| :--- | :--- | :--- |
| **Extension whitelist & CORS** | `rust/crates/gh-net/src/sync_server.rs` | Whitelisted the unpacked extension ID (`nfkijdoblmphmdljfogooajhbldkeojh`). If you load the extension under a different ID, add yours here. |
| **Loopback peer check** | `rust/crates/gh-net/src/sync_server.rs` | Disabled Windows-specific `LoopbackPeerInspector` on non-Windows platforms to prevent `403 Forbidden` on `GET` requests lacking an `Origin` header (common with Brave / MV3 service workers). |
| **Window switching** | `gh-win32` / Linux stub | Implemented `WindowSwitcher` using `hyprctl eval` with Lua dispatch syntax: `hl.dispatch(hl.dsp.focus({ window = 'address:{addr}' }))`. |
| **Wayland HUD positioning** | `rust/crates/gh-hud/src/layered_linux.rs` | Adjusted layer-surface margins to account for multi-monitor offsets (e.g., secondary monitor `eDP-1` at `x=1920`). |
| **Mini HUD toggle fix** | `rust/crates/gh-hud/src/layered_linux.rs` | Changed `LayeredWindow::hide()` from `hide_surface()` (`attach(None, 0, 0); commit()`) to `destroy_surface()` so toggling the Mini HUD off and back on cleanly recreates and re-maps the Wayland layer surface. |
| **Global hotkeys (Linux)** | `rust/crates/gh-win32/src/lib.rs` | Replaced Windows keyboard hooks with a `GH_LinuxHotkeys` thread reading commands line-by-line from a FIFO pipe at **`/tmp/gh-hotkeys.fifo`**. |

---

## Requirements

* Linux with a Wayland compositor supporting `zwlr_layer_shell_v1` (tested on **Hyprland** with Lua `hl.*` config support)
* Rust toolchain (`cargo`)
* `mkfifo` (standard in `coreutils`)
* Chromium-based browser (e.g. Brave) with the unpacked extension loaded

---

## Build & Run

The Rust workspace lives under `rust/`. **Build only `gh-app`** — building the whole workspace fails on Linux because `gh-sim` still references Windows-only OCR/audio/memory APIs.

```bash
git clone -b linux-port [https://github.com/KayKayDoubleu/Genshin-helper.git](https://github.com/KayKayDoubleu/Genshin-helper.git)
cd Genshin-helper

# Debug build
cargo build --manifest-path rust/Cargo.toml -p gh-app

# Run (sync server listens on port 8765)
./rust/target/debug/GenshinHelper
