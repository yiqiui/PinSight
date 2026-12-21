<div align="center">
  <img src="assets/icon.png" width="128" alt="PinSight" />

# PinSight

**原生、面向 AI 的截图工作台——截取、标注、贴图、录屏、理解。无 WebView。**

[![Release](https://img.shields.io/badge/release-v0.15.0-2EA043)](https://github.com/yiqiui/PinSight/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-2EA043)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000?logo=rust)](https://www.rust-lang.org)
[![Build](https://img.shields.io/github/actions/workflow/status/yiqiui/PinSight/ci.yml?label=build&logo=github)](https://github.com/yiqiui/PinSight/actions/workflows/ci.yml)

[English](README.md) · [简体中文](README.zh-CN.md)
</div>

![PinSight 主界面](docs/images/main.png)
*截图工作台 · 深色主题。设置、贴图与标注编辑器共用同一套设计语言。*

<details><summary>简短演示（GIF，最新 UI）</summary>

![PinSight 演示](docs/images/demo.gif)

</details>

## 为什么选择 PinSight

Snipaste 与 PixPin 让「截图 + 贴图」成为日常习惯，但内核并不开源。PinSight 是一个**开放、可读、可自动化**的替代品，完全用 Rust 构建：UI 用 `egui/eframe`，Windows 贴图用原生 Win32 窗口 + GDI（其它平台用 egui 视口），截图用 `xcap`，标注用 `tiny-skia` —— 还内置 MCP 服务，让 AI 客户端也能「看见」屏幕。

- **原生、轻量**：无 Electron、无 Tauri、无 WebView。单个约 16 MB 的二进制（UPX 压缩后约 4 MB），空闲内存约 140 MB。
- **一条动线完成**：截图 → 标注 → OCR / 翻译 / 问 AI → 复制 / 保存 / 贴图 / 上传，结果栏两步内可达。
- **该离线的都离线**：OCR 在本地运行（Windows Media.Ocr / macOS Vision / Linux Tesseract）。AI 需要显式开启，并明确告知图片发往何处。
- **可编程**：无界面 CLI（`pinsight shot/pdf/gif/voice/ai`）+ MCP（stdio 与带鉴权的本机 HTTP）。

## 快速开始

从 [Releases](https://github.com/yiqiui/PinSight/releases) 下载安装包或压缩包（Windows `.exe`/`.zip`，macOS 与 Linux `.zip`/`.tar.gz`，Linux 另有 `.deb` 和 AppImage；全平台 x64 + ARM64），解压运行即可。也可从源码构建：

```bash
git clone https://github.com/yiqiui/PinSight.git
cd PinSight
cargo build --release
./target/release/pinsight
```

需要 Rust 1.85+。`PATH` 上有 `ffmpeg` 时启用 MP4 录制（否则回退到 GIF）。

**第一次截图：** 按 `Ctrl+Shift+A` 拖拽选区（或按 `Ctrl+Shift+E` 直接截取已选中的文字/表格/图片），用 `R/E/A/L/D/H/M` 标注（`V` 选择、`G` 测量、`F` 套索），然后 `Enter` 复制、`P` 贴图、`Ctrl+S` 保存。所有标注类型都支持 `Ctrl+Z` / `Ctrl+Y`。

贴图跨重启保留、贴边吸附；双击语音贴图即可播放。所有热键都可在设置中重录，并检测冲突。

## 功能一览

| | |
|---|---|
| **截图** | 区域 / 全屏 / 窗口 / **选区**（`Ctrl+Shift+E`，文字 / 表格 / 图片）/ 控件级（`Ctrl+Shift+J`）/ 滚动拼接长截图（纵向 + 横向） |
| **标注** | 矩形、椭圆、箭头、直线、画笔、高亮、马赛克、文字、序号、测量、套索、撤销重做、**图层管理（显示 / 锁定 / 排序）** |
| **后续动作** | 贴到屏幕（分组、热键、点击穿透）、OCR、翻译、上传（本地/HTTP）、取色、二维码 |
| **AI** | 对截图「问 AI」，支持 OpenAI 兼容 / Claude / Gemini，编辑器内追问、CLI 与 MCP `ai_analyze` |
| **自动化** | 11 个 MCP 工具（截图、贴图、OCR、分析…），stdio + 带鉴权本机 HTTP；无界面 CLI |
| **体验** | 深/浅/跟随系统主题、液态玻璃、强调色、8–16 pt 字号、7 种语言、统一主题标题栏、三平台托盘、开机自启、便携模式 |

完整能力与配置说明见 [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) 与 `config.example.json`。

## 同类产品对比

Windows x64 上的典型数据（空闲 / 冷启动；「全面」指功能覆盖度）。数值为公开安装包与实测的近似值，仅供选型参考：

| 产品 | 安装包大小 ↓ | 空闲内存 ↓ | 空闲 CPU ↓ | 功能全面度 | 开源 | 脚本/MCP |
|---|---:|---:|---:|:---:|:---:|:---:|
| **PinSight 0.15** | ~8 MB (UPX ~4) | ~140 MB RSS¹ | ~0% | ★★★★★ | ✅ | ✅ |
| Snipaste | ~8 MB | ~120 MB | ~0% | ★★★☆☆ | ❌ | ❌ |
| PixPin | ~30 MB | ~200 MB | ~1% | ★★★★☆ | ❌ | ❌ |
| Flameshot | ~15 MB | ~90 MB | ~0% | ★★☆☆☆ | ✅ | 部分 |
| ShareX | ~60 MB | ~180 MB | ~1% | ★★★★★ | ✅ | 部分 |

**优势**：原生单文件、无 WebView；唯一内置 MCP + AI 解读的截图工具；三平台 + x64/ARM64 全覆盖；标注图层管理。
**劣势**：长截图对强动画页面仍不如 PixPin 稳；macOS/Linux 的贴图点击穿透受平台能力限制；AI 需自行配置服务商（或用本地模型）。

¹ **关于空闲内存**：~140 MB 是进程工作集（RSS），不是私有内存。在 Linux（Xvfb + 软件渲染）实测：PSS 约 112 MB，其中约 55 MB 是共享的 OpenGL 驱动（libLLVM + Mesa），其余是共享字体/GTK 页和约 40 MB 私有堆/字形图集。这个数字是真实的，但不构成优势：同一台机器上的任何 GPU 桌面应用 RSS 都类似。PinSight 在隐藏到托盘时收缩私有工作集，Windows 上启动后两次收缩并每 45 秒收缩一次；内嵌 UI 字体改为内存映射而非堆拷贝。表格里真正有优势的是*能力密度*（每 MB 的功能数），而不是绝对 RSS 比 Snipaste 低。

## 开发

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build --release
python3 tools/smoke_test.py --release   # 进程级冒烟，无显示服务器也能跑
```

代码结构、线程模型、坐标系与失败模式见 [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)。版本规则见 [`docs/VERSIONING.md`](docs/VERSIONING.md)，升级说明见 [`CHANGELOG.md`](CHANGELOG.md)。

PinSight 采用 Apache-2.0 许可，详见 [LICENSE](LICENSE)。
MDEOF
wc -l README.md