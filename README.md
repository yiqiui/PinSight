<div align="center">

<img src="assets/icon.png" width="160" alt="PinSight" />

# PinSight

</div>

<hr />

<div align="center">

**Native Rust screenshot · annotate · pin · long-capture · record · OCR · GIF edit · upload, with a built-in MCP server. No WebView.**

<br />

[![Release](https://img.shields.io/badge/release-v0.1.4-2EA043)](https://github.com/yiqiui/PinSight/releases)
[![Stars](https://img.shields.io/github/stars/yiqiui/PinSight?style=social)](https://github.com/yiqiui/PinSight/stargazers)
[![License](https://img.shields.io/badge/license-Apache--2.0-2EA043)](LICENSE)
[![MCP](https://img.shields.io/badge/MCP-stdio-6B5BFF)](https://github.com/yiqiui/PinSight/blob/main/README.md#mcp-integration)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000?logo=rust)](https://www.rust-lang.org)
[![Build](https://img.shields.io/github/actions/workflow/status/yiqiui/PinSight/ci.yml?label=build&logo=github)](https://github.com/yiqiui/PinSight/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/yiqiui/PinSight/total)](https://github.com/yiqiui/PinSight/releases)

[![Windows](https://img.shields.io/badge/Windows-x64%20%C2%B7%20ARM64-0078D6)](https://github.com/yiqiui/PinSight/releases)
[![macOS](https://img.shields.io/badge/macOS-Intel%20%C2%B7%20Apple%20Silicon-0078D6)](https://github.com/yiqiui/PinSight/releases)
[![Linux](https://img.shields.io/badge/Linux-x64%20%C2%B7%20ARM64-2EA043)](https://github.com/yiqiui/PinSight/releases)

[Quick start](#quick-start) · [UI](#user-interface) · [MCP](#mcp-integration) · [Architecture](#architecture) · [Roadmap](#roadmap)

[English](README.md) · [简体中文](README.zh-CN.md)

</div>

<br />

<div align="center">
  <img src="docs/images/main.png" width="760" alt="PinSight — capture workspace" />
  <img src="docs/images/settings.png" width="760" alt="PinSight — settings" />
</div>

<details>
<summary>Short demo (GIF)</summary>

<br />

<div align="center">
  <img src="docs/images/demo.gif" width="640" alt="PinSight demo" />
</div>

</details>

> **Status: v0.1.4 / usable.** Capture, annotation (shapes / text / numbered steps / undo-redo / mosaic / highlight / measure ruler / freeform lasso), control-level capture, pin-to-screen, long capture (vertical + horizontal), GIF/MP4 recording, offline OCR, GIF editing (trim / crop / add text / convert to MP4), image upload, voice notes (record + double-click to play), MCP (11 tools), tray menu on all three platforms, custom background and in-app hotkey recording all work. Long capture is still sensitive to sticky headers and animations.
> The UI ships dark/light themes, 6 accent colours, 7 languages and font switching; the settings window has multiple tabs and remembers where you left off. Pins survive a restart and snap to screen edges.
> PinSight draws with native Win32 windows and GDI on Windows — no Electron, no Tauri, no WebView. It also builds and runs on macOS and Linux (pins use egui viewports there, with a native system tray on every platform).

---

## Why PinSight

Snipaste and PixPin proved that "screenshot + pin" is a high-frequency desktop workflow, but their cores are closed source. PinSight aims to be an open implementation that is **readable, hackable and automatable**:

- **Purely native**: the UI is `egui/eframe`, pin windows are Win32 `WS_POPUP` with GDI bitmaps; no browser engine anywhere.
- **Performance first**: capture goes through `xcap` (Windows Graphics Capture / GDI backends), annotations are rasterised in Rust with `tiny-skia`, recording encodes frame-by-frame on its own thread.
- **Built for daily long-term use**: theme, accent, font size, UI language and fonts are all switchable; every widget and icon is hand-drawn vectors that never blur when scaled.
- **AI friendly**: a built-in MCP stdio server lets clients such as Claude Desktop, Cursor or Continue call capture, pin, long-capture and recording tools directly.
- **Engineering transparency**: module boundaries, threading model, coordinate spaces and failure modes are documented in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- **The logo**: a bold **viewfinder** — four rounded capture brackets wrapped around a lens ring — the universal sign for "screenshot". Set in warm terracotta on cream, it is flat, geometric and legible down to a 16 px tray icon. The single glyph keeps the whole family (app, tray, taskbar) visually consistent; everything is drawn procedurally by [`scripts/make_pinsight_icon.py`](scripts/make_pinsight_icon.py).

PinSight is still iterating quickly: edge cases of scrolling long capture (fixed headers, sticky elements, animations) may lag behind Snipaste, and the pin backends on macOS / Linux are still being polished. The core features (capture, annotate, pin, long capture, record, OCR, GIF editing, upload, MCP) are usable daily on Windows.

---

## Features

| Capability | Status | Notes |
| --- | --- | --- |
| Region capture | ✅ | Global hotkey summons a frozen-screen overlay; drag a selection with corner/edge handles |
| Fullscreen capture | ✅ | Grabs the monitor under the cursor and copies it |
| Annotation | ✅ | Rectangle, ellipse, arrow, line, pen, highlighter, mosaic, numbered steps, text, measure ruler, freeform lasso; colour and stroke width adjustable, `Ctrl+Z`/`Ctrl+Y` undo/redo |
| Pin to screen | ✅ | Native always-on-top borderless window on Windows, egui viewport elsewhere; drag (snaps to screen edges), wheel zoom, `Ctrl+wheel` opacity, click-through, double-click to play a voice note, middle/Esc to close; active pins **survive a restart**; a **context menu** offers copy / save as / zoom presets / topmost / click-through / close / destroy |
| Pin groups | ✅ | Group management (create/rename/delete/hide as a whole), each group can bind its **own global hotkey** to toggle visibility; plus a global show/hide toggle |
| Pin from clipboard | ✅ | Pin whatever image is on the clipboard in one keystroke |
| Long capture | ✅ | Automatic scrolling + frame stitching after selection, **vertical or horizontal** (toggle in Settings → Capture); static-frame detection, sticky-edge stripping and reverse-scroll handling; best on pages without sticky headers or heavy animation |
| Screen recording | ✅ | Frame-by-frame capture of a region; MP4 when `ffmpeg` is installed, GIF otherwise |
| Offline OCR | ✅ | Windows uses the built-in `Windows.Media.Ocr`, macOS uses Vision, Linux uses Tesseract; one-click region OCR in the toolbar; CLI `pinsight shot --ocr` for full screen |
| Image upload | ✅ | Toolbar upload button + CLI `--upload`; defaults to a local backend writing into `<save dir>/uploaded/`, switchable to HTTP (POST/PUT, form or JSON responses) |
| Voice notes | ✅ | Record screen notes with an audio track; double-click the pin (or use its menu) to play through the OS default player |
| Global hotkeys | ✅ | All 10 actions can be re-recorded in the settings window (press Record, then the combo; Esc cancels), effective instantly; conflicts are flagged in red with the reason |
| Command line | ✅ | Headless subcommands (scrot/maim style): `shot` capture, `pdf` bundle PDF, `gif` edit animated GIFs, `voice` voice notes — see below |
| Single instance | ✅ | Launching twice wakes the running instance instead of registering a second hotkey set (named mutex on Windows, lock file + PID check elsewhere) |
| Tray menu | ✅ | System-tray icon on Windows, macOS and Linux with a localised context menu (hotkey hints included); Explorer-restart safe on Windows |
| Custom background | ✅ | Main-window background image with Gaussian blur, dimming veil and cover/contain/stretch fitting |
| Run at startup | ✅ | Windows registry / Linux `.desktop` / macOS LaunchAgent, one toggle in settings |
| Portable mode | ✅ | `--portable` or a `pinsight.portable` marker file: config and captures stay inside the install folder |
| MCP | ✅ | `--mcp` runs the stdio server headless (no window, no display server); `--mcp --with-gui` plus that with the window; Settings → AI can also start it with the GUI, and a loopback HTTP endpoint is available. 11 tools, including OCR and AI analysis |
| Themes | ✅ | System / light / dark, 6 accent colours, instant |
| Languages | ✅ | 简体中文，繁體中文，English，日本語，한국어，Français，Deutsch |
| Fonts | ✅ | Auto-matched per UI language, or sans/serif/mono/custom font file; UI font size 8–16 pt steps (default 9 pt) |
| Config persistence | ✅ | JSON config; appearance changes are written back instantly, the last settings tab is remembered |
| Text annotation | ✅ | Inline editor in the overlay, Enter commits / Shift+Enter newline; size and colour follow the toolbar |
| Numbered steps | ✅ | Press `N` and click to place; numbers increment automatically (seven-segment vector digits), undoable |
| Capture gallery | ✅ | Grouped by day (today / yesterday / this week …); click a capture to re-open it in the annotation editor; batch select → export PDF / upload all (links to clipboard) / rename / delete. Deleting moves the files to a trash folder and the toast offers **Undo** for 10 s |
| Colour picker | ✅ | Global `Ctrl+Shift+K` eyedropper + colour dialog with HEX/RGB/HSL fields and one-click Copy HEX / Copy RGB |
| Save compression | ✅ | Optional target size in KB for JPEG saves (quality, then dimensions, step down to fit); Settings slider or CLI `--max-kb` |
| Control-level capture | ✅ | `Ctrl+Shift+J` snaps the selection to the UI control under the cursor (window / panel / button level, configurable) |
| Drag a file in | ✅ | Drop an image file on the main window and it opens straight in the editor (non-images are rejected with the reason) |

---

## User interface

The main window is a left icon rail + content area + status bar. Every control (tiles, segmented controls, swatches, switches, icons) is painted with `egui::Painter` — no image assets — so everything scales losslessly with DPI, theme and font size.

| Main | Settings | Pins | Annotate |
| --- | --- | --- | --- |
| ![capture](docs/images/main.png) | ![settings](docs/images/settings.png) | ![pins](docs/images/pins.jpg) | ![annotate](docs/images/demo.jpg) |

### Themes

- **System** (default) / **light** / **dark**, applied instantly and persisted.
- **6 accent colours**: blue, violet, emerald, amber, rose, cyan. The accent drives selected states, primary buttons, the selection outline and pin-card highlights.
- The freeze overlay and its toolbar always use a dark glass look for contrast on any desktop background.

### Languages

7 languages, chosen automatically from the OS UI language on first launch:

| Language | Code |
| --- | --- |
| 简体中文 | `zh-hans` |
| 繁體中文 | `zh-hant` |
| English | `en` |
| 日本語 | `ja` |
| 한국어 | `ko` |
| Français | `fr` |
| Deutsch | `de` |

All strings live in one table in [`src/i18n.rs`](src/i18n.rs); adding a language means adding one column. The `strings!` macro expands it into a `&'static str` struct — **a missing translation is a compile error**, never an empty string at runtime.

### Fonts

- **Auto**: picks a system font per UI language (Simplified Chinese → Microsoft YaHei, Traditional Chinese → Microsoft JhengHei, Japanese → Yu Gothic, Korean → Malgun Gothic…) and appends CJK fallbacks to avoid tofu.
- **Sans / serif / mono**: best candidates from the system font directories.
- **Custom**: any `.ttf` / `.otf` / `.ttc` path (e.g. Source Han Sans).
- **Size**: 8–16 pt steps (default 9 pt), applies to every text style (titles, body, hotkey badges).

The bottom of the settings window shows the resolved combination, e.g. `Font: Microsoft YaHei + Microsoft JhengHei`, which makes "why did nothing change?" easy to diagnose.

### Tray & background

- **Tray**: a system-tray icon on Windows, macOS and Linux whose right-click menu covers region capture, fullscreen, clipboard pin, long capture, record, save last, show main window and exit — each with its current hotkey. On Windows the icon re-registers itself after an Explorer crash. Closing the main window hides to tray by default on Windows (`close_to_tray`); on macOS / Linux this can be enabled in Settings. The tray's Exit truly quits.
- **Background**: the main window can use any image (`png/jpg/webp/bmp`) with Gaussian blur, dimming and cover / contain / stretch fitting; changes apply instantly and persist.

---

## Quick start

### Download (non-developers)

Grab a prebuilt binary from the [Releases](https://github.com/yiqiui/PinSight/releases) page — a Windows installer (`.exe`) or portable `.zip`, plus `.zip` / `.tar.gz` archives for macOS and Linux (each x64 + ARM64). Unzip and run; no Rust toolchain required.

> Want to build from source instead? See [Build & run](#build--run) below.

### Requirements

- Windows 10 / 11 (x64 / ARM64) is the fully-featured platform; macOS and Linux build and run (pins fall back to an egui viewport; tray and scroll simulation are trimmed to platform abilities).
- Rust **1.85+** (edition 2024)
- Optional: `ffmpeg` on `PATH` for MP4 recording; falls back to GIF otherwise
- Optional (packaging only): Inno Setup 6 (`iscc`)

### Build & run

```powershell
git clone https://github.com/yiqiui/PinSight.git
cd PinSight

# dev run
cargo run

# release build
cargo build --release
.\target\release\pinsight.exe
```

The main window shows the hotkey registration status at startup. Press **`Ctrl+Shift+A`** for a region capture.

> On first run a default config is written to `%APPDATA%\PinSight\config.json` and an output folder is created at `%USERPROFILE%\Pictures\PinSight`. In portable mode both move to `data\` and `captures\` inside the install folder — no registry, no `%APPDATA%`.

### Minimal workflow

1. `Ctrl+Shift+A` → the screen freezes and the selection overlay appears.
2. Drag a selection; `R/E/A/L/D/H/M` switch annotation tools (`V` back to select, `G` measure, `F` freeform lasso).
3. `Enter` copies to clipboard, `P` pins, `Ctrl+S` saves a PNG, `Esc` cancels.
4. Pin window: drag with the left button, wheel to zoom, `Ctrl+wheel` for opacity, middle-click or `Esc` to close; the pin list in the main window can toggle click-through, copy, save and close.

### Command line (scrot / maim style)

No window, no GL context — made for scripts, remote sessions and Linux desktops without a tray:

```text
# shot: capture (scrot/maim style, headless)
pinsight shot                              # monitor under cursor → save dir, prints the path
pinsight shot --out shot.png               # → a given file
pinsight shot --region 100,100,640,480     # physical rectangle X,Y,W,H
pinsight shot --monitor 65537 --out m.png  # a given monitor (ids via --list-monitors)
pinsight shot --window 12345 --out w.png   # a given top-level window (ids via --list-windows)
pinsight shot --clipboard                  # clipboard only
pinsight shot --upload                     # prints the shareable link
pinsight shot --ocr                        # offline OCR: text on stdout, path on stderr
pinsight shot --delay 3 --out s.png        # wait 3 s first
pinsight shot --list-monitors              # monitor ids and geometry
pinsight shot --list-windows               # window ids / titles

# pdf: bundle images into one PDF (tall captures paginate, transparency flattened white)
pinsight pdf a.png b.png --out book.pdf

# gif: edit an existing animated GIF
pinsight gif trim  clip.gif --start 2 --end 20                 # keep a frame range
pinsight gif crop  clip.gif --x 10 --y 10 --w 200 --h 120      # cut a rectangle
pinsight gif text  clip.gif --text "Hello" --font 48 --pos 3   # burn text (pos 0..4)
pinsight gif mp4   clip.gif                                    # convert to H.264 MP4 (needs ffmpeg)

# voice: record a microphone voice note → WAV (needs ffmpeg)
pinsight voice --out note.wav --seconds 30
```

Like `maim`: `stdout` carries exactly one machine-readable line (capture = absolute path, `--upload` = link, `--ocr` = text, `pdf`/`gif`/`voice` = output path), errors go to `stderr` with a non-zero exit code. `--clipboard` can combine with `--out`. `gif` and `voice` need `ffmpeg` installed.

### Install & package

```powershell
# one command produces the portable zip + installer (under dist\)
powershell -ExecutionPolicy Bypass -File scripts\package.ps1

# portable only, when Inno Setup is absent
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -SkipInstaller

# UPX-compressed variant for both (about 11.6 MB → 4.5 MB)
# needs upx on PATH; may trigger antivirus false positives, so it is off by default
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -Upx
```

Repackage without recompiling:

```bash
python tools/_repackage_portable.py                        # both packages
PINSIGHT_UPX_ONLY=1 python tools/_repackage_portable.py    # UPX only
```

- **Installer** (`dist\PinSight-<version>-setup.exe`): built with Inno Setup 6, **user-chosen install directory** (default `%LOCALAPPDATA%\Programs\PinSight`), optional desktop icon, optional autostart; uninstalls via "Add or remove programs".
- **Portable** (`dist\PinSight-<version>-portable.zip`): unzip and run; the folder carries a `pinsight.portable` marker — config, background and captures then live in `data\` / `captures\` next to the exe, so the folder can be copied or deleted freely with no trace left. Remove the marker to return to per-user behaviour.
- Portable mode can also be forced: `pinsight.exe --portable` or `PINSIGHT_PORTABLE=1`.
- CI builds all six platform packages on every push to `main` (Windows / macOS / Linux, each x64 + ARM64). The `Cargo.toml` version decides the outcome: unchanged → the existing Release's assets are replaced in place; bumped → a new Release is opened.

---

## Hotkeys

Defaults (all editable in the config file):

| Hotkey | Action |
| --- | --- |
| `Ctrl+Shift+A` | Region capture + annotate |
| `Ctrl+Shift+F` | Fullscreen capture and copy |
| `Ctrl+Shift+V` | Pin the clipboard image to the screen |
| `Ctrl+Shift+L` | Long capture (press again to cancel) |
| `Ctrl+Shift+R` | Start / stop region recording |
| `Ctrl+Shift+H` | Show / hide all pins (Snipaste-style F3 toggle) |
| `Ctrl+Shift+P` | Repeat the last area capture (straight to clipboard) |
| `Ctrl+Shift+S` | Save the most recent capture |
| `Ctrl+Shift+K` | Global colour picker (eyedropper) |
| `Ctrl+Shift+J` | Control-level capture (snap to the UI control under the cursor) |

> Earlier versions used `Ctrl+Alt+*`, which collided with Snipaste / QQ / WeChat in testing — hence `Ctrl+Shift+*`. If a combo is still taken, the main window lists it at startup.

All 10 combos can be re-recorded in **Settings → Hotkeys**: click `Record` on a row, press the new combo (at least one modifier required; `Esc` cancels). Registration is hot-swapped, no restart; combos taken by other software are flagged in red with the reason.

### Window shortcuts

While PinSight's own window has focus (they are what every tabbed app binds, so they are fixed rather than editable — and are listed under **Settings → Controls → In-app shortcuts**):

| Key | Action |
| --- | --- |
| `Ctrl+1` … `Ctrl+5` | Capture / History / Pins / GIF / Settings (macOS: `Cmd+1…5`) |
| `Ctrl+F` | Jump to History and put the caret in the search box |
| `←` `→` `↑` `↓` | Move the focus ring across the gallery grid (columns follow the window width) |
| `Enter` | Open the focused capture in the editor |

They keep working with the caret in a text field (which is how `Ctrl+1` behaves in a browser), and are ignored while a modal is open. The arrow-key ring only appears once you press an arrow — it never shows up on its own, so it cannot take `Enter` away from a focused field.

**Clear the gallery:** the `Clear all` link at the far right of the gallery toolbar takes two presses (the label turns red and names the count), and the files still go to the trash first — the toast keeps its 10 s Undo, exactly like deleting a selection.

### Overlay hotkeys

| Key | Action |
| --- | --- |
| `V` | Select / move the selection |
| `R` / `E` / `A` / `L` / `D` / `H` / `M` / `N` / `T` / `G` / `F` | Rectangle / ellipse / arrow / line / pen / highlighter / mosaic / numbered steps / text / measure ruler / freeform lasso |
| `Ctrl+Z` | Undo the last annotation |
| `Ctrl+Y` | Redo (`Ctrl+Shift+Z` also works, though some IMEs grab it) |
| `Enter` | Confirm the default action (copy, or start long capture / recording) |
| `P` | Pin |
| `Ctrl+S` | Save PNG |
| `Ctrl+C` | Copy |
| `Backspace` / `Delete` | Remove the last annotation |
| `Esc` | Cancel |

Every overlay key above is itself configurable (`app_keys` in the config file / the Controls tab in settings), including confirm / pin / copy / save / cancel / undo / redo.

Numbered steps (`N`): click to place, numbers auto-increment (1, 2, 3…), colour follows the current palette, undoable.

Text annotation (`T`): click for an inline editor; `Enter` places, `Esc` cancels. Size follows the toolbar's stroke slider, colour follows the palette. The PNG is rasterised from the same font file as the UI, so preview and output match.

---

## MCP integration

### Start

`--mcp` runs the **stdio server on its own** — no window, no event loop, no display server, so an
MCP client on a headless box (CI, a server, an ssh session) can launch it:

```powershell
.\target\release\pinsight.exe --mcp
```

Logs go to stderr; stdout carries only JSON-RPC, as the MCP stdio convention requires.

Two other shapes:

- `pinsight --mcp --with-gui` — the window **and** the stdio server in one process, so the
  window-backed tools (`capture_screenshot`, `pin_image`, `get_status`, …) work over stdio.
- Settings → AI → **Start the stdio server with the GUI** (`mcp_enabled`) — the same thing without
  having to pass a flag, so a client that launches PinSight normally gets the tools.
  This switch takes effect immediately: turning it off flips the MCP pill in the header to "MCP
  off" without a restart. An already-connected stdio client keeps its session until its own
  process exits.

Over stdio the window-backed tools need the GUI: without it they fail at once with a message that
says so (they do not hang out a reply timeout).

### Claude Desktop

Edit `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "pinsight": {
      "command": "D:\\path\\to\\PinSight\\target\\release\\pinsight.exe",
      "args": ["--mcp"]
    }
  }
}
```

### Cursor

`.cursor/mcp.json` in the project root:

```json
{
  "mcpServers": {
    "pinsight": {
      "command": "D:\\path\\to\\PinSight\\target\\release\\pinsight.exe",
      "args": ["--mcp"]
    }
  }
}
```

### Tools

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `capture_screenshot` | `monitor_id?`, `save?`, `return_base64?` | Capture a whole monitor; the main window is parked off-screen first |
| `capture_region` | `x`, `y`, `width`, `height`, `save?`, `return_base64?` | Capture a physical-desktop rectangle |
| `pin_image` | `path` or `base64` | Pin a local or inline image |
| `list_pins` | — | List current pins |
| `close_pin` | `id` | Close the given pin |
| `start_recording` | `monitor_id?`, `x?`, `y?`, `width?`, `height?`, `fps?` | Start recording |
| `stop_recording` | — | Stop and return the file path |
| `long_screenshot` | `monitor_id?`, `x?`, `y?`, `width?`, `height?`, `max_height?` | Scrolling long capture, saved to disk |
| `ocr_image` | `path` or `base64` | Offline OCR: full text plus a bounding box per word |
| `ai_analyze` | `path` or `base64`, `prompt?`, `ocr_text?`, `model?`, `provider?` | Analyse the image with the vision model configured in Settings → AI (`provider` = `openai` / `anthropic` / `google`) |
| `get_status` | — | Version, pin count, recording state, output directory |

`ai_analyze` takes the endpoint, key and model from PinSight's own AI settings, so a client never
holds the API key. Under `pinsight mcp-http` (no window) the UI-backed tools (capture, pin,
recording, `get_status`) fail at once with a clear message, while `ocr_image`, `ai_analyze` and
`long_screenshot` keep working.

**HTTP transport is authenticated.** `pinsight mcp-http` prints an `Authorization: Bearer …`
token at startup; every `POST /mcp` must send it as a header (loopback `Host` only — cross-origin
calls are blocked, no CORS). Settings → AI shows the token and a ready-to-paste `mcpServers`
config with the header included. `GET /health` stays public for the Docker healthcheck.

Example (JSON-RPC):

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call",
 "params":{"name":"capture_region",
           "arguments":{"x":100,"y":100,"width":640,"height":480}}}
```

MCP coordinates are **physical pixels**. On mixed-DPI multi-monitor setups, confirm monitor info with `capture_screenshot` or `get_status` first.

---

## AI analysis

After a capture, asking a model what you are looking at is often faster than scanning it yourself.
PinSight speaks **three wire protocols**, so the model you already pay for works — no vendor lock-in
and no SDK:

| Protocol | Endpoints | How it is reached |
| --- | --- | --- |
| `openai` | OpenAI, **DeepSeek**, **xAI Grok**, OpenRouter, Qwen-VL, GLM-4V, Kimi, SiliconFlow, Ollama / LM Studio | `POST {base}/chat/completions`, `Authorization: Bearer` |
| `anthropic` | **Claude** | `POST {base}/messages`, `x-api-key` + `anthropic-version` |
| `google` | **Gemini** | `POST {base}/models/{model}:generateContent?key=…` |

- **Settings → AI**: enable toggle, **Provider** dropdown (OpenAI / Anthropic Claude / Google
  Gemini / xAI Grok / DeepSeek / OpenRouter / Qwen-VL / GLM-4V / Kimi / SiliconFlow / Ollama /
  Custom), a separate **Protocol** row for a hand-typed gateway, base URL, API key, model,
  instruction, answer length, image longest side, timeout, whether to attach OCR text, and a
  **Test connection** button.
- **Overlay toolbar**: an `AI` pill next to OCR / Translate. Unconfigured it is dimmed and explains
  why on hover — never a dead click. The answer panel shows which model answered, what was asked,
  and has a **follow-up field** so you can ask "what is the error?" about the same crop.
- **Home Action Bar**: `AI` on the last capture — one click opens the editor and starts the analysis.
- **Global hotkey** `Ctrl+Shift+I`: ask the model about the last capture without opening the window.
- **CLI**: `pinsight ai <image> --prompt "..." [--model M] [--provider openai|anthropic|google]`,
  windowless, so it can be scripted.
- **MCP**: the `ai_analyze` tool — the client passes the image (plus optional `prompt` /
  `ocr_text` / `model` / `provider`) and PinSight supplies endpoint and key.

Example config:

```json
{
  "ai": {
    "enabled": true,
    "provider": "anthropic",
    "base_url": "https://api.anthropic.com/v1",
    "api_key": "sk-ant-...",
    "model": "claude-sonnet-4-5",
    "prompt": "",
    "max_tokens": 512,
    "max_side": 1280,
    "timeout_secs": 60,
    "include_ocr": true
  }
}
```

Notes:

- **The protocol follows the provider**: picking a Claude or Gemini row sets its protocol, so the
  key is never sent to `/chat/completions`. A hand-typed URL with no dropdown choice is guessed
  from the host (`api.anthropic.com` → Anthropic, `generativelanguage.googleapis.com` → Gemini).
- **Local endpoints need no key**: when `base_url` points at `127.0.0.1` / `localhost` (Ollama,
  LM Studio) an empty `api_key` is fine.
- **The image is scaled before upload**: `max_side` bounds the longest side (default 1280), so a 4K
  capture shrinks proportionally. Line-art content goes as PNG; anything oversized falls back to
  JPEG so the endpoint does not reject it.
- **Offline OCR text as extra context**: with `include_ocr` on, the selection is OCR'd first and
  sent along, so the model gets exact characters instead of guessing at pixels.
- **Off by default**: nothing leaves the machine until you configure it. An empty `prompt` uses the
  built-in instruction ("describe what this shows, then list up to 3 points worth acting on").
- Readable error classes: not configured / bad URL / missing key / network unreachable / unexpected
  response / image preparation failed — each localised in the UI and reported as `TAG: detail` by
  the CLI and MCP.

---

## Docker: the MCP server, headless

The desktop app is desktop-only by design: capture, pins, recording, global hotkeys and the tray
have no meaning inside a container, and the project's whole premise is a native build with no
WebView. So the Docker image ships **the MCP server plus the offline OCR engine and the vision
client** — the part of PinSight that genuinely works without a window.

```bash
docker build -t pinsight-mcp .

docker run -d --name pinsight-mcp \
  -p 127.0.0.1:8712:8712 \
  -v pinsight-config:/root/.config/PinSight \
  -v pinsight-shots:/data/shots \
  pinsight-mcp
```

Then point any MCP client at `http://127.0.0.1:8712/mcp` (streamable HTTP), or check it by hand:

```bash
curl http://127.0.0.1:8712/health
# {"endpoint":"/mcp","requests":0,"server":"pinsight","transport":"http","version":"0.1.4"}
```

What works in the container: `ocr_image` (Tesseract with English + Chinese + Japanese packs),
`ai_analyze` (all three protocols — the key goes in the volume's `config.json`, not the image) and
`long_screenshot`. What does not: `capture_screenshot`, `capture_region`, `pin_image`, `list_pins`,
`close_pin`, `start_recording`, `stop_recording`, `get_status` — these fail at once with a message
that says they need the window, rather than hanging out a reply timeout.

Set the AI endpoint once, on the config volume:

```bash
docker exec -i pinsight-mcp sh -c 'cat > $PINSIGHT_CONFIG_DIR/config.json' <<'JSON'
{
  "save_dir": "/data/shots",
  "mcp_http_enabled": true,
  "mcp_http_port": 8712,
  "ai": {
    "enabled": true,
    "provider": "google",
    "base_url": "https://generativelanguage.googleapis.com/v1beta",
    "api_key": "AIza...",
    "model": "gemini-2.5-flash"
  }
}
JSON
```

The listener binds `127.0.0.1` inside the container — reaching it from the host is an explicit
`-p 127.0.0.1:8712:8712`; nothing is exposed to the network. `HEALTHCHECK` runs
`pinsight healthcheck`, which probes `/health` and checks that the answer really is PinSight.

---

## Configuration

Config file location:

```text
%APPDATA%\PinSight\config.json
```

The full default config is [`config.example.json`](config.example.json) — 121 fields covering hotkeys, capture, pins, recording, upload, automation, translation, appearance and UI preferences; copy it as a starting point and trim what you don't need. A short excerpt:

```json
{
  "hotkeys": {
    "capture_area": "Ctrl+Shift+A",
    "capture_full": "Ctrl+Shift+F",
    "pin_clipboard": "Ctrl+Shift+V",
    "long_capture": "Ctrl+Shift+L",
    "record": "Ctrl+Shift+R",
    "save_last": "Ctrl+Shift+S",
    "toggle_pins": "Ctrl+Shift+H",
    "repeat_capture": "Ctrl+Shift+P",
    "pick_color": "Ctrl+Shift+K",
    "capture_control": "Ctrl+Shift+J",
    "ai_last": "Ctrl+Shift+I"
  },
  "save_dir": "C:\\Users\\you\\Pictures\\PinSight",
  "name_template": "PinSight_$yyyy-MM-dd_HH-mm-ss$",
  "image_format": "png",
  "save_max_kb": 0,
  "record_mode": "region",
  "long_capture_max_height": 20000,
  "long_capture_horizontal": false,
  "theme": "system",
  "lang": "zh-hans"
}
```

Selected fields (all live in `config.example.json` with comments-free defaults):

- `gif_fps`: legacy field, no longer used by recording; `record_fps` drives both MP4 and GIF.
- `record_fps`: recording frame rate (4–60), shared by MP4 and GIF.
- `record_countdown`: countdown seconds before recording starts (0 / 3 / 5, up to 10), time to arrange your windows.
- `record_mode`: `region` (selection overlay) / `screen` (monitor under the cursor) / `window` (foreground window).
- `record_resolution`: `source` / `r1080` (1920×1080) / `r720` (1280×720); MP4 path only, GIF keeps the source size.
- `record_webcam` + `webcam_device`: webcam picture-in-picture (bottom-right bubble); empty device name uses the default camera; MP4 only.
- `record_system_audio` + `system_audio_device`: system audio (WASAPI loopback on Windows; on macOS/Linux point this at a BlackHole / PulseAudio monitor device).
- `record_mic` + `mic_device`: microphone; empty name uses the platform default input. With system audio and mic both on they are mixed into one track with `amix`.
- `name_template` + `image_format` + `image_quality`: saved-file naming (see `naming::FIELDS` in the settings UI), format (`png` / `jpg` / `webp` / `bmp` / `tiff` / `gif`) and JPEG quality.
- `save_max_kb`: target size in KB for JPEG saves (`0` = off); quality, then dimensions, step down to fit.
- `clipboard_mode`: what happens after capture — `image` / `file` (writes the saved file path) / `disabled`.
- `long_capture_max_height`: maximum long-capture height, a guard against runaway memory.
- `long_capture_horizontal`: switch long capture to horizontal scrolling (rightward) stitching.
- `upload`: image-upload backend config (local folder by default, or HTTP POST/PUT / preset providers).
- `automation`: scheduled / interval / region-watch captures and the after-capture workflow chain, all off by default.
- `translate`: OCR translation provider (`google` / `deepl` / custom endpoint) used by the OCR panel's translate button.
- `app_keys`: every overlay shortcut as text (`"V"`, `"Ctrl+Z"`), re-typeable without recording.
- `pin_restore_limit`: how many pins are re-opened after a restart (pins persist via the restore manifest).
- `mcp_enabled`: also start the MCP stdio server with the GUI (equivalent to always passing `--mcp --with-gui`); `--mcp` on its own runs the server headless.
- `mcp_http_enabled` / `mcp_http_port`: serve the same tools over HTTP on `127.0.0.1` (default port 8712); loopback only.
- `ai`: vision-model settings — see "AI analysis" below.
- `theme`: `system` / `light` / `dark`.
- `accent`: `blue` / `violet` / `emerald` / `amber` / `rose` / `cyan`.
- `lang`: `zh-hans` / `zh-hant` / `en` / `ja` / `ko` / `fr` / `de`.
- `font`: `auto` / `sans` / `serif` / `mono` / `custom`; `custom` reads `font_path`.
- `font_size_pt`: UI font size in points; 8 / 9 / 10 / 11 / 12 / 14 / 16, default 9.
- `bg_image`: main-window background image path, `null` for solid; `bg_blur` is the Gaussian radius (px), `bg_dim` the dimming (0–0.85), `bg_fit` is `cover` / `contain` / `stretch`.
- `close_to_tray`: closing the main window hides to tray instead of quitting (on by default on Windows; available on all platforms now that the tray is cross-platform).
- `run_at_startup`: launch at login (Windows registry / Linux autostart / macOS LaunchAgent).
- `settings_tab`: the remembered settings tab — `general` / `appearance` / `capture` / `pins` / `output` / `controls` (alias `hotkeys`) / `updates` / `ai` / `about`.

Appearance fields are written back as soon as you change them; no restart needed.

---

## Architecture

```mermaid
flowchart LR
    HK[Global hotkeys] --> APP[PinSightApp<br/>egui/eframe]
    TRAY[System tray<br/>Win32 / tray-icon] -->|TrayCommand| APP
    MCP[MCP stdio server] -->|UiCommand| APP
    APP -->|park root window| CAP[xcap capture]
    CAP --> OVL[Capture overlay<br/>freeze + selection]
    OVL --> ANN[Annotation rasterizer<br/>tiny-skia]
    ANN --> CLIP[Clipboard]
    ANN --> SAVE[PNG to disk]
    ANN --> PIN[Pin windows<br/>Win32 GDI / egui viewport]
    APP --> LONG[Long-shot worker<br/>enigo scroll + overlap stitch]
    APP --> REC[Recorder worker<br/>GIF / ffmpeg MP4]
    APP -->|tools/call result| MCP
```

### Repository layout

```text
PinSight/
├── Cargo.toml
├── Cargo.lock
├── README.md               # English
├── README.zh-CN.md         # 简体中文
├── LICENSE
├── CONTRIBUTING.md
├── CHANGELOG.md
├── config.example.json
├── .github/
│   └── workflows/
│       ├── ci.yml                # Windows fmt / clippy / test / build
│       └── release.yml           # push main: Windows/macOS/Linux (x64 + ARM64), version-driven publish
├── assets/
│   ├── icon.png                  # app icon (viewfinder + lens, Claude-warm palette)
│   ├── icon.ico                  # Windows icon
│   └── tray.ico                  # tray icon (multi-resolution)
├── docs/
│   ├── ARCHITECTURE.md          # threads, coordinates, data flow, failure modes
│   └── images/                  # demo / main / settings / pins screenshots
├── packaging/
│   └── windows/
│       └── pinsight.iss          # Inno Setup script (custom dir / autostart task)
├── scripts/
│   ├── package.ps1               # portable zip + installer
│   ├── make_pinsight_icon.py     # draws the icon set (viewfinder + pin)
│   ├── make_assets.py            # icon and README demo art
│   ├── make_icon.py              # legacy icon generator
│   ├── measure.py                # memory/CPU sampler
│   ├── preview.py                # drives the main window page by page
│   ├── overlay_drag.py           # summon the overlay and drag a selection
│   ├── pin_flow.py               # end-to-end capture → pin → pin list
│   ├── shot.py                   # PrintWindow single-window grab
│   ├── shot_ui.py                # pixel-level UI automation checks
│   ├── undo_probe.py             # end-to-end undo/redo verification
│   └── number_probe.py           # end-to-end numbered-steps verification
├── src/
│   ├── main.rs                       # CLI, logging, eframe bootstrap, window icon
│   ├── app.rs                        # app state machine, pages, main window, capture orchestration
│   ├── cli.rs                        # CLI entry: shot / pdf / gif / voice subcommands
│   ├── app_keys.rs                   # overlay hotkey ("V"/"Ctrl+Z" text) parsing
│   ├── ui.rs                         # hand-drawn widgets and vector icon set (24×24 grid)
│   ├── theme.rs                      # palette, widget styling, font-size ladder
│   ├── fonts.rs                      # system font discovery and language matching
│   ├── i18n.rs                       # 7-language string table and detection
│   ├── text_font.rs                  # text-annotation glyph outline rasteriser
│   ├── capture.rs                    # monitor enumeration / fullscreen / physical rect grabs
│   ├── overlay.rs                    # freeze layer, selection, toolbar, hotkeys
│   ├── annotate.rs                   # annotation model, preview, tiny-skia rasterising
│   ├── marklayer.rs                  # recording annotation layer (two topmost translucent windows)
│   ├── pin.rs                        # native Windows pin window (Win32 message loop + GDI)
│   ├── pin_viewport.rs               # pins elsewhere (egui viewport implementation)
│   ├── pin_layout.rs                 # pin tiling / grid alignment
│   ├── pin_restore.rs                # pin persistence across restarts (manifest + PNGs)
│   ├── snap.rs                       # control-level capture (UI element snapping, Ctrl+Shift+J)
│   ├── decorate.rs                   # post-capture decoration: border / shadow / watermark
│   ├── window_shadow.rs              # whole-window drop shadow handling
│   ├── effects.rs                    # cursor highlight ring / click ripple effects
│   ├── filters.rs                    # image filters: rotate / flip / perspective / blur / invert
│   ├── hud.rs                        # floating status window for background jobs
│   ├── longshot.rs                   # scroll capture, overlap detection, stitching (vertical + horizontal)
│   ├── record.rs                     # recorder thread, GIF encoding, ffmpeg MP4
│   ├── ocr.rs                        # offline OCR (Windows.Media.Ocr / macOS Vision / Linux Tesseract)
│   ├── ocr_text.rs                   # OCR text post-processing / word layout
│   ├── translate.rs                  # OCR translation (Google / DeepL / custom endpoint)
│   ├── qr.rs                         # QR code recognition + generation
│   ├── voice.rs                      # microphone voice notes (ffmpeg → WAV)
│   ├── gifedit.rs                    # GIF editing: trim / crop / text / MP4
│   ├── trim.rs                       # recording trim helper
│   ├── pdf.rs                        # PDF page rasterising (optional)
│   ├── hotkeys.rs                    # global hotkey registration, parsing, conflicts, hot reload
│   ├── tray.rs                       # Windows tray (Win32 icon, message window, context menu)
│   ├── tray_stub.rs                  # macOS / Linux tray via tray-icon (NSStatusItem / AppIndicator)
│   ├── startup.rs                    # autostart (registry / .desktop / LaunchAgent)
│   ├── single_instance.rs            # single instance: named mutex / lock file + PID liveness
│   ├── background.rs                 # custom background image: decode, blur, fit, texture
│   ├── picker.rs                     # Windows-style colour picker dialog
│   ├── automation.rs                 # scheduled / interval / region-watch captures
│   ├── autorun.rs                    # after-capture workflow chain execution
│   ├── naming.rs                     # save-file name template (placeholder expansion)
│   ├── clipboard.rs                  # clipboard output (per ClipboardMode, arboard)
│   ├── upload.rs                     # image upload (HTTP / local backend)
│   ├── upload_presets.rs             # upload provider presets
│   ├── update.rs                     # update check / download
│   ├── hdr.rs                        # HDR high-colour detection and correction
│   ├── ai.rs                         # Vision client: OpenAI-compatible / Claude / Gemini
│   ├── mcp.rs                        # hand-written MCP stdio + HTTP server + 11 tools
│   ├── config.rs                     # JSON config I/O, portable-mode path resolution
│   └── util.rs                       # timestamps, PNG, clipboard, path helpers
└── .gitignore
```

### Tech stack

| Layer | Choice | Why |
| --- | --- | --- |
| GUI | `egui` + `eframe` (glow) | pure Rust, immediate mode, no WebView, fast builds |
| Widgets & icons | hand-drawn (`egui::Painter`) | lossless under theme/font/DPI changes, no image assets |
| Fonts | `FontDefinitions` + system font scan | per-language primary + CJK fallbacks, no tofu |
| Screen capture | `xcap` | multi-monitor, region capture, native Windows backend |
| Annotation rasterising | `tiny-skia` | CPU anti-aliased paths, deterministic, no GPU dependency |
| Pin windows | Win32 `WS_POPUP` + GDI (Windows) / egui viewport (elsewhere) | truly always-on top, borderless, click-through on Windows; the viewport keeps one interaction model elsewhere |
| Scroll simulation | `enigo` | synthesises mouse wheel events |
| Global hotkeys | `global-hotkey` | RegisterHotKey wrapper; re-registering on change reuses one manager |
| Tray | Windows: `windows` crate (`Shell_NotifyIconW` + message-only window); macOS/Linux: `tray-icon` | Windows message window lives on the UI thread (winit pump dispatches it); other platforms use NSStatusItem / AppIndicator with per-frame event polling |
| File dialogs | `rfd` | cross-platform native dialogs (IFileOpenDialog / NSOpenPanel / zenity), no WebView |
| Recording | `gif` + optional `ffmpeg` | dependency-free GIF; MP4 when ffmpeg is present |
| MCP | hand-written JSON-RPC stdio | no async runtime or SDK version lock-in; protocol under our control |
| Clipboard | `arboard` | image clipboard support |
| Logging | `tracing` + `tracing-subscriber` | stderr logs, MCP stdout stays clean |

---

## Design notes

### Why not Tauri / React

Tauri's UI layer is a WebView. A screenshot tool's most latency-sensitive paths are **freeze-layer annotation** and **pin window responsiveness**; handing them to a WebView adds compositing delay, cross-window state sync and memory. PinSight keeps `egui` for panels and the overlay, and uses Win32 windows for pins — the whole pipeline stays native.

### Why pins don't use egui child windows

egui's immediate/deferred viewports suit transient windows, but in testing long-lived borderless pin windows were unstable around texture upload and repaint scheduling. PinSight instead gives every pin its own Win32 message-loop thread and presents the bitmap with GDI `StretchDIBits`: topmost, drag, zoom, opacity and click-through are handled by the OS window manager, so behaviour is predictable.

### How captures avoid capturing ourselves

The main window can't just `hide()` — a hidden eframe window stops running UI passes, so the overlay couldn't render either. PinSight parks the main window outside the virtual desktop (`-10000, -10000`, not `-32000`, which Windows treats as minimised), waits ~140 ms, grabs the screen, then restores position and focus.

### Performance & memory

Release build measurements (Windows 11 / 125% scaling / Simplified Chinese UI):

| Metric | Value | Notes |
| --- | --- | --- |
| Idle working set (Task Manager "Memory") | **≈ 5 MB** | 8 s after launch and when minimised to tray, `SetProcessWorkingSetSize` returns pages to the system; the next interaction page-faults them back (milliseconds) |
| Idle private commit | **≈ 47 MB** | **≈ 46 MB of that is the egui/eframe/glow + Intel WGL driver floor**: a bare eframe program printing `ui.label("hello")` measures 47.8 MB private; PinSight adds only ~1–2 MB |
| Untrimmed working set after launch | ≈ 89 MB | includes shareable code pages and GL driver mappings |
| Idle CPU | **0.2%** of one core | `ControlFlow::Wait`; no repaint without input |
| Startup CPU | ≈ 0.6 s | font parsing + icon atlas rasterising |

> **Why not 9 MB**: WebView2-based tools (DBX etc.) put the renderer in a system-shared runtime, so their private bytes stay small; egui + OpenGL must own the context and driver allocations in-process. That's a fixed cost of the stack choice, not application waste — the floor measurement above exists to quantify exactly this: ripping out every PinSight feature would only get to ~48 MB. Single-digit memory would require swapping the whole UI stack.
> Within the constraint we did what's possible: memory-mapped fonts (no private commit), on-demand CJK fallback, LTO + one codegen unit + stripped symbols, incremental recording to disk, hard long-capture limits.

Key memory-saving designs:

- **On-demand CJK fallback fonts**: when the primary font covers CJK, the second 20 MB font never loads; when it must load it is **memory-mapped**, not heap-copied, backed by page cache and reclaimable.
- **Slim release artefacts**: fat LTO + one codegen unit + stripped symbols; the executable is ≈ 11.6 MB (≈ 4.5 MB UPX-compressed; includes the bundled emoji font).
- **Frame-by-frame incremental writes**: recording writes while capturing; memory doesn't grow with duration.
- **Hard long-capture limits**: `long_capture_max_height` (default 20000 px) and `long_max_frames` (default 400 frames) cap runaway stitching.

Reproduce with:

```powershell
python scripts\measure.py 6
```

### Long-capture stitching

1. `enigo` moves the cursor to the selection centre and scrolls a few ticks.
2. Wait for animations to settle, then grab the same region.
3. Search the overlap height between frames within `[h/8, 0.9h]` using mean absolute difference over RGB samples.
4. Take the best-matching candidate; stop when the difference is too large so misaligned content never enters the output.
5. Append rows until `max_height` or the page stops moving.

Fixed headers, floating buttons, scrollbars and animations can still confuse overlap matching; the stitcher strips sticky edges, ignores static frames and detects reverse scrolls, but a page with heavy animation may need a smaller selection.

---

## Known limitations

- **Platform differences**: pins use a native Win32 window on Windows; macOS / Linux switch to an egui viewport — interactions match, but system-level behaviour (real click-through, for instance) follows platform ability. The system tray works on all three platforms.
- **Long capture**: not suited to pages with fixed sidebars/headers, infinite scroll or heavy animation; defaults cap at 400 frames / 20000 px.
- **Recording**: frame rate bounded by capture speed; GIFs are large; MP4 needs `ffmpeg`.
- **Annotations**: all annotation types (rectangle / ellipse / arrow / line / pen / highlighter / mosaic / numbered steps / text / measure / lasso) support `Ctrl+Z` / `Ctrl+Y` (snapshot history).
- **Mixed-DPI multi-monitor**: the overlay positions in logical coordinates; extreme scaling combinations may need tuning.
- **Hotkey conflicts**: when `global-hotkey` registration fails, the settings window flags the combo in red with "taken by another program"; it never re-binds silently — click `Record` and pick another, no restart.
- **Single instance**: done; a second launch wakes the existing instance and exits. Non-Windows "waking" is limited (no direct access to another process's windows), so the second launch just exits quietly.
- **MCP captures**: the main window is parked off-screen, but existing pin windows may still appear in captures.

---

## Roadmap

- [x] Text annotation (inline overlay editor, Enter commits / Shift+Enter newline, toolbar size & colour)
- [x] OCR (`Windows.Media.Ocr` on Windows, Vision on macOS, Tesseract on Linux; one-click toolbar region + CLI `pinsight shot --ocr`)
- [x] GIF editing (trim / crop / text / MP4)
- [x] Image upload (local / HTTP backends, toolbar button + CLI `--upload`)
- [ ] Annotation layer management
- [x] Undo / redo (`Ctrl+Z` / `Ctrl+Y`, snapshot history across all annotation types)
- [x] Numbered steps (`N`, seven-segment vector digits, auto-increment)
- [x] Single instance (named mutex / lock file; second launch wakes the running one)
- [x] Scrollbar-aware long capture; fixed-header clipping (also horizontal)
- [x] Control-level smart capture (`Ctrl+Shift+J`, snaps to the UI control under the cursor)
- [x] MCP tool `ocr_image` (reusing the local OCR engine)
- [x] AI analysis (OpenAI-compatible, Anthropic Claude and Google Gemini; settings + overlay with follow-up + home + hotkey + CLI + MCP `ai_analyze`)
- [x] Loopback HTTP MCP endpoint (`127.0.0.1`) and starting stdio together with the GUI
- [x] Voice-note click-to-play (double-click a voice pin, or its menu)
- [x] Pin rotation, shadow, snap alignment (grid + screen-edge)
- [x] Pins persist across restarts; gallery re-annotate / batch upload / rename
- [ ] Mixed-DPI multi-monitor calibration (partial: edge snapping is DPI-aware)
- [ ] macOS / Linux installer packages (.dmg / .deb / AppImage); tray itself is done
- [x] Themes (system / light / dark), accents, font size
- [x] Internationalisation: zh-Hans / zh-Hant / en / ja / ko / fr / de
- [x] Font selection with CJK fallback
- [x] Windows tray icon with localised context menu
- [x] In-app hotkey recording (effective immediately)
- [x] Custom main-window background (blur / dim / fit)
- [x] Run at startup (three platforms)
- [x] Portable mode and custom-directory installer
- [ ] More languages (es / pt / ru) and a community translation flow

---

## Development

```powershell
cargo fmt --all
cargo clippy --all-targets
cargo test
cargo build --release
python tools/smoke_test.py   # process-level smoke test, headless
```

`tools/smoke_test.py` runs the built binary and checks what a unit test cannot: the two MCP
transports (stdio `--mcp` with no display server, and `mcp-http`), the three AI wire protocols
against a local mock endpoint (headers, path, query string and response parsing for each), the
CLI, and the `healthcheck` the Docker image uses. It needs no display server and no network, and it
is part of both CI pipelines.

Unit tests cover:

- hotkey string parsing and invalid input
- long-capture overlap detection and stitching
- annotation rasterising and mosaic
- background fitting (cover / contain / stretch) and dimming math
- autostart path construction
- completeness of the 7-language string table (a missing translation fails the build; tests double-check field counts)

Logging:

```powershell
$env:RUST_LOG = "pinsight=debug"
cargo run
```

MCP-mode logs always go to stderr:

```powershell
.\target\release\pinsight.exe --mcp 2> mcp.log
```

The finer threading model and coordinate conventions live in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## Two repositories, one source

PinSight is hosted twice — [cnb.cool/yiqiui/PinSight](https://cnb.cool/yiqiui/PinSight)
and [github.com/yiqiui/PinSight](https://github.com/yiqiui/PinSight) — and the two are
kept identical: same `main`, same tags. Push to either one and the other
follows in a minute or two — the push itself triggers the sync; nothing has to
be pushed twice. Releases are not mirrored — see below.

Each CI runs on its own host and neither waits for the other:

| Where | Pipeline | What runs |
| --- | --- | --- |
| GitHub | `.github/workflows/ci.yml` | `windows-latest`: fmt, clippy, test, release build |
| GitHub | `.github/workflows/ci.yml` (`notify-cnb` job) | after a push, calls the OPENAPI so CNB syncs at once |
| GitHub | `.github/workflows/release.yml` | six platform packages -> the GitHub Release |
| CNB | `.cnb.yml` (`main` push / PR) | Linux **amd64 + arm64**: fmt, clippy `-D warnings`, test, release build |
| CNB | `.cnb.yml` (`push` / `api_trigger_sync`) | syncs code both ways |

Both directions of the mirror run in the CNB pipeline, driven by
`tools/sync_mirror.py` (`--direction both` does the whole thing in one go):

- **Code** flows both ways. Whichever side is ahead wins; if both moved, the
  script merges (never force-pushes), so repeated runs converge instead of
  ping-ponging.
- **Tags** flow both ways too, except that a tag GitHub already has is
  reported and left alone instead of rewritten.
- **Releases and build artefacts do not cross.** `release.yml` builds and
  publishes the six platform packages on GitHub, and that stays the only place
  they exist — the mirror does not download or re-upload binaries, and CNB
  keeps no Release of its own.

### The one credential: `GITHUB_SYNC_TOKEN`

CNB needs write access to GitHub, so it holds a token — and only CNB does.
GitHub's side runs nothing but its own CI and Release workflows.

1. Create a **fine-grained PAT** for `yiqiui/PinSight` with **Contents: read
   and write** and **Workflows: read and write**. Workflows is not optional in
   practice: the mirror has to carry `.github/workflows/ci.yml` changes across,
   and GitHub rejects a push that touches a workflow file without it
   (`refusing to allow a Personal Access Token to create or update workflow
   ... without workflow scope`).
2. Put it in a CNB **secret repository** (`密钥仓库`), not in this repo:

   ```yaml
   # cnb.cool/yiqiui/pinsight-secrets — main branch, file github-sync.yml
   GITHUB_SYNC_TOKEN: github_pat_...
   allow_slugs: yiqiui/PinSight        # only this repo's pipelines may read it
   allow_branches: main                 # and only from main
   ```

   Keep it flat and **one key each**. The platform parses this file before the
   push stage's script starts, and a duplicate key (`allow_slugs:` written
   twice — usually a paste) fails the stage with
   `Failed to parse file: github-sync.yml / duplicated mapping key (4:1)` and
   no sign of what was being synced. That error is the secret file, not the
   pipeline: fix the file, no code change, and the next push syncs normally.

3. Nothing else. `.cnb.yml` imports that file in the one stage that pushes to
   GitHub, so the token is only in the environment of the job that needs it. If
   the file or the token is missing, that stage fails immediately with
   `GetResourceAccess: not found` or `GITHUB_SYNC_TOKEN is empty`; the CI jobs
   and the GitHub -> CNB pull keep working.

Nothing to do manually after a push, and **nothing runs on a timer** — both
directions fire on the commit itself:

- **Push to CNB** → `.cnb.yml`'s `main.push` carries the sync job directly.
- **Push to GitHub** → `ci.yml`'s `notify-cnb` job calls the CNB OPENAPI
  (`POST /yiqiui/PinSight/-/build/start`, event `api_trigger_sync`) as the push
  lands, and `.cnb.yml` runs the same sync job for that event. This half needs
  a second secret, `CNB_TRIGGER_TOKEN` (CNB 个人访问令牌, permission
  `repo-cnb-trigger:rw`), in the GitHub repo's Actions secrets. Since there is
  no cron behind it, a missing token or a refused trigger fails the
  `notify-cnb` job loudly instead of being ignored.

Pressing "双向同步" on the CNB branch page (`.cnb/web_trigger.yml`) runs the same
sync by hand, for the case where a push happened while one of the two sides was
unreachable.

---

## Contributing

Issues and PRs are welcome. Before submitting:

1. Run `cargo fmt --all` and `cargo test`.
2. Describe reproduction steps, Windows version and display scaling.
3. Attach screenshots or recordings for UI changes.

See [CONTRIBUTING.md](CONTRIBUTING.md). Versioning rules: [docs/VERSIONING.md](docs/VERSIONING.md).

## License

[Apache-2.0](LICENSE) © 2026 PinSight contributors

## Acknowledgements

- [egui / eframe](https://github.com/emilk/egui)
- [xcap](https://github.com/nashaofu/xcap)
- [tiny-skia](https://github.com/RazrFalcon/tiny-skia)
- [global-hotkey](https://github.com/tauri-apps/global-hotkey)
- [enigo](https://github.com/enigo-rs/enigo)
- [arboard](https://github.com/1Password/arboard)
- Snipaste & PixPin — proof that this little tool is worth taking seriously
