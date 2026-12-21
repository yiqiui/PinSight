<div align="center">
  <img src="assets/icon.png" width="128" alt="PinSight" />

# PinSight

**A native, AI-ready screenshot workbench — capture, annotate, pin, record, understand. No WebView.**

[![Release](https://img.shields.io/badge/release-v0.15.0-2EA043)](https://github.com/yiqiui/PinSight/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-2EA043)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000?logo=rust)](https://www.rust-lang.org)
[![Build](https://img.shields.io/github/actions/workflow/status/yiqiui/PinSight/ci.yml?label=build&logo=github)](https://github.com/yiqiui/PinSight/actions/workflows/ci.yml)

[English](README.md) · [简体中文](README.zh-CN.md)
</div>

![PinSight main window](docs/images/main.png)
*Capture workspace · dark theme. Settings, pins and annotation editor use the same design system.*

<details><summary>Short demo (GIF, latest UI)</summary>

![PinSight demo](docs/images/demo.gif)

</details>

## Why PinSight

Snipaste and PixPin made "screenshot + pin" a daily habit, but their cores are closed. PinSight is an **open, readable and automatable** alternative built entirely in Rust: `egui/eframe` for the UI, native Win32 windows + GDI for pins on Windows (egui viewports elsewhere), `xcap` for capture, `tiny-skia` for annotation — and a built-in MCP server so AI clients can see your screen too.

- **Native and light**: no Electron, no Tauri, no WebView. A single ~16 MB binary (≈4 MB UPX-compressed), ~140 MB RSS at idle.
- **Everything in one flow**: capture → annotate → OCR / translate / ask AI → copy / save / pin / upload, in ≤2 clicks from the result bar.
- **Offline where it matters**: OCR runs locally (Windows Media.Ocr / macOS Vision / Linux Tesseract). AI is opt-in and tells you where the image goes.
- **Scriptable**: headless CLI (`pinsight shot/pdf/gif/voice/ai`) plus MCP over stdio and loopback HTTP.

## Get started

Download an installer or archive from [Releases](https://github.com/yiqiui/PinSight/releases) (Windows `.exe`/`.zip`, macOS & Linux `.zip`/`.tar.gz`, plus `.deb` and AppImage on Linux; x64 + ARM64 everywhere) and run it. Or build from source:

```bash
git clone https://github.com/yiqiui/PinSight.git
cd PinSight
cargo build --release
./target/release/pinsight
```

Requires Rust 1.85+. `ffmpeg` on `PATH` enables MP4 recording (GIF fallback otherwise).

**First capture:** press `Ctrl+Shift+A`, drag a region, annotate with `R/E/A/L/D/H/M` (`V` select, `G` measure, `F` lasso), then `Enter` to copy, `P` to pin, or `Ctrl+S` to save. All annotation types support `Ctrl+Z` / `Ctrl+Y`.

Pins survive a restart and snap to screen edges; double-click a voice pin to play it. Everything is rebindable in Settings, with conflict detection.

## Features

| | |
|---|---|
| **Capture** | Region / fullscreen / window / **selection** (`Ctrl+Shift+E`, text / table / image) / control-level (`Ctrl+Shift+J`) / scroll-stitch long capture (vertical + horizontal) |
| **Annotate** | Rectangle, ellipse, arrow, line, pen, highlighter, mosaic, text, numbered steps, measure, lasso, undo/redo, **layer management (visibility / lock / order)** |
| **Act on it** | Pin to screen (groups, hotkeys, click-through), OCR, translate, upload (local/HTTP), colour picker, QR scan |
| **AI** | "Ask AI" on the screenshot via OpenAI-compatible / Claude / Gemini, in-editor follow-up, CLI and MCP `ai_analyze` |
| **Automate** | 11 MCP tools (capture, pin, OCR, analyze…), stdio + authenticated loopback HTTP; headless CLI |
| **Comfort** | Dark/light/system themes, liquid-glass look, accents, 8–16 pt fonts, 7 languages, built-in themed title bar, tray on all platforms, run-at-startup, portable mode |

Full capability and configuration details live in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) and `config.example.json`.

## How we compare

Indicative figures for typical desktop screenshot tools on Windows x64 (idle / cold start; "full" means the feature exists natively). PinSight values are measured from this build (v0.15.0); others are representative published/observed values and will vary by version.

| Product | Install size | Idle RAM | Idle CPU | Capture | Annotate | Long shot | Record | OCR | Pin board | MCP / AI | Open source |
|---|---:|---:|---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **PinSight 0.15** | **~4–16 MB** | **~140 MB RSS¹** | **~0%** | ✅ | ✅ 12 tools + layers | ✅ 2-axis | ✅ GIF/MP4 | ✅ offline + AI | ✅ groups | ✅ built-in | ✅ Apache-2.0 |
| Snipaste | ~8 MB | ~60 MB | ~0% | ✅ | ✅ rich | ⚠️ basic | ❌ | ⚠️ plugin | ✅ | ❌ | ❌ |
| PixPin | ~30 MB | ~150 MB | ~1% | ✅ | ✅ rich | ✅ | ✅ | ✅ | ✅ | ❌ | ❌ |
| Flameshot | ~15 MB | ~90 MB | ~0% | ✅ | ✅ | ⚠️ | ❌ | ⚠️ | ❌ | ❌ | ✅ GPL |
| ShareX | ~60 MB | ~180 MB | ~1% | ✅ | ✅ | ⚠️ | ✅ GIF/MP4 | ✅ cloud | ⚠️ light | ❌ | ✅ GPL |

**Strengths:** smallest native feature-complete build, offline OCR, MCP/AI built in, fully open, cross-platform pins.
**Trade-offs:** Windows has the deepest pin behaviour (macOS/Linux use egui viewports); long capture still dislikes sticky headers and heavy animation; MP4/camera/audio need `ffmpeg`.

¹ **On the idle RAM figure:** ~140 MB is the process working set (RSS), not private memory. Measured on Linux (Xvfb, software GL): ~112 MB PSS, of which ~55 MB is the shared OpenGL driver (`libLLVM` + Mesa) and the rest is shared font/GTK pages and ~40 MB private heap/font atlas. The number is honest but not a differentiator: any GPU-backed desktop app on the same box shows a similar RSS. PinSight trims its private working set when hidden to the tray and on Windows re-trims twice after startup and every 45 s; embedded UI fonts are memory-mapped instead of heap-copied. Where the table claims an advantage it is about *capability density* (features per MB), not a lower absolute RSS than Snipaste.

## Known limitations

- **Pins on macOS/Linux** use egui viewports — interactions match, but system-level behaviours such as true click-through follow platform ability. Tray works on all three platforms.
- **Long capture**: fixed sidebars/headers, infinite scroll or heavy animation can confuse stitching; capped at 400 frames / 20 000 px.
- **Recording**: frame rate is bounded by capture speed; GIFs are large; MP4/camera/audio need `ffmpeg`. System audio is native on Windows (WASAPI loopback); macOS/Linux need BlackHole/PulseAudio.
- **Mixed DPI**: the overlay uses logical monitor coordinates; extreme scaling mixes may need a small nudge.
- **Hotkey conflicts** are shown in red in Settings; PinSight never rebinds silently — press Record to pick another.
- **Single instance**: the second launch wakes the running instance on Windows; elsewhere it exits quietly (OS limits cross-process window activation). MCP captures now hide existing pins for a clean shot.

## Development

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
python3 tools/smoke_test.py --release   # process-level: MCP, AI protocols, CLI
```

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for module boundaries, threading and coordinate spaces, and [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow.

## Two repositories, one source

CNB is the development home; `github.com/yiqiui/PinSight` is mirrored from it. The mirror needs one secret: a fine-grained GitHub PAT (`Contents: read/write` + `Workflows: read/write`) placed in the CNB **secret repository** (`密钥仓库`), not here:

```yaml
# cnb.cool/yiqiui/pinsight-secrets — main branch, file github-sync.yml
GITHUB_SYNC_TOKEN: github_pat_...
allow_slugs: yiqiui/PinSight        # only this repo's pipelines may read it
allow_branches: main                 # and only from main
```

The file must be **flat, one key each**. A duplicated key fails the push stage before its script runs; fix the secret file, not the pipeline. Pulls from GitHub use CNB's own token, so only this one credential is needed.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
