<div align="center">

<img src="assets/icon.png" width="160" alt="PinSight" />

# PinSight

</div>

<hr />

<div align="center">

**原生 Rust 截图 · 标注 · 贴图 · 长截图 · 录屏 · OCR · GIF 编辑 · 上传，内置 MCP 服务，无 WebView。**

Native Rust screenshot · annotation · pin · long-capture · recording tool with MCP, OCR, GIF editing and upload — no WebView.

<br />

[![Release](https://img.shields.io/badge/release-v0.1.4-2EA043)](https://github.com/yiqiui/PinSight/releases)
[![Stars](https://img.shields.io/github/stars/yiqiui/PinSight?style=social)](https://github.com/yiqiui/PinSight/stargazers)
[![License](https://img.shields.io/badge/license-Apache--2.0-2EA043)](LICENSE)
[![MCP](https://img.shields.io/badge/MCP-stdio-6B5BFF)](https://github.com/yiqiui/PinSight/blob/main/README.zh-CN.md#mcp-集成)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000?logo=rust)](https://www.rust-lang.org)
[![Build](https://img.shields.io/github/actions/workflow/status/yiqiui/PinSight/ci.yml?label=build&logo=github)](https://github.com/yiqiui/PinSight/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/yiqiui/PinSight/total)](https://github.com/yiqiui/PinSight/releases)

[![Windows](https://img.shields.io/badge/Windows-x64%20%C2%B7%20ARM64-0078D6)](https://github.com/yiqiui/PinSight/releases)
[![macOS](https://img.shields.io/badge/macOS-Intel%20%C2%B7%20Apple%20Silicon-0078D6)](https://github.com/yiqiui/PinSight/releases)
[![Linux](https://img.shields.io/badge/Linux-x64%20%C2%B7%20ARM64-2EA043)](https://github.com/yiqiui/PinSight/releases)

[快速开始](#快速开始) · [界面](#界面) · [MCP](#mcp-集成) · [AI 解读](#ai-解读) · [架构](#架构) · [Roadmap](#roadmap)

[English](README.md) · 简体中文

</div>

<br />

<div align="center">
  <img src="docs/images/main.png" width="760" alt="PinSight 截图工作台" />
  <img src="docs/images/settings.png" width="760" alt="PinSight 设置界面" />
</div>

<details>
<summary>简短演示（GIF）</summary>

<br />

<div align="center">
  <img src="docs/images/demo.gif" width="640" alt="PinSight 演示" />
</div>

</details>

> **状态：v0.1.4 / 可用。** 截图、标注（形状 / 文字 / 序号 / 撤销重做 / 马赛克 / 高亮 / 测量标尺 / 自由套索）、控件级智能截图、贴图、
> 长截图（纵向 + 横向）、GIF/MP4 录屏、离线 OCR、GIF 编辑（裁剪片段 / 裁切画面 / 加文字 / 转 MP4）、图片上传、
> 语音便签（可录制，双击贴图即可播放）、MCP（11 个工具）、三平台系统托盘、自定义背景图与界面内热键录制均已跑通；长截图对固定页眉、
> 粘性元素与动画仍有一定敏感性。
> 界面支持深/浅色主题、6 种强调色、7 种语言与字体切换，设置页分多个标签并记住上次打开的位置。
> 贴图会吸附屏幕边缘，并在重启后自动恢复。
> 项目在 Windows 用原生 Win32 窗口与 GDI 绘制，不依赖 Electron、Tauri 或 WebView；
> 除 Windows 外也可在 macOS 与 Linux 上构建运行（贴图自动切换为 egui 视口实现，三平台均有原生系统托盘）。

---

## 为什么是 PinSight

Snipaste 与 PixPin 证明了「截图 + 贴图」是极高频的桌面工作流，但它们的核心实现是闭源的。
PinSight 想做的是一个**可读、可改、可自动化**的开源实现：

- **纯原生**：UI 用 `egui/eframe`，贴图窗口是 Win32 `WS_POPUP`，位图用 GDI 绘制；没有浏览器内核。
- **性能优先**：截图走 `xcap`（Windows Graphics Capture / GDI 后端），标注在 Rust 侧用 `tiny-skia` 光栅化，录屏在独立线程逐帧编码。
- **为长期使用而设计**：主题、强调色、字号、界面语言、字体都可切换，控件与图标全部矢量手绘，不随缩放失真。
- **对 AI 友好**：内置 MCP stdio 服务，Claude Desktop、Cursor、Continue 等客户端可以直接调用截图、贴图、长截图、录屏能力。
- **工程透明**：模块边界、线程模型、坐标空间和失败模式都写在 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。
- **Logo**：简洁有力的**取景框**——四个圆角截图括号环抱一枚镜头圆环，是「截图」最直观的符号。暖陶土色配米白底，扁平几何风格，小到 16px 托盘依然清晰。应用、托盘、任务栏使用同一图形语言，整套图标由 [`scripts/make_pinsight_icon.py`](scripts/make_pinsight_icon.py) 程序化生成 PNG/ICO 三件套。

PinSight 仍在快速迭代：滚动长截图的边界情况（固定页眉、粘性元素、动画）与 Snipaste
可能仍有差距，macOS / Linux 上的贴图后端也仍在打磨中。核心能力（截图、标注、
贴图、长截图、录屏、OCR、GIF 编辑、上传、MCP）已可在 Windows 上日常使用。

---

## 功能

| 能力 | 状态 | 说明 |
| --- | --- | --- |
| 区域截图 | ✅ | 全局热键唤出冻结层，拖拽选区，支持边角/边线调整 |
| 全屏截图 | ✅ | 截取光标所在显示器并复制到剪贴板 |
| 标注 | ✅ | 矩形、椭圆、箭头、直线、画笔、高亮、马赛克、序号标注、文字标注、测量标尺、自由套索；颜色与线宽可调，`Ctrl+Z`/`Ctrl+Y` 撤销重做 |
| 贴图 | ✅ | Windows 为原生置顶无边框窗口，其他平台用 egui 视口；拖动（吸附屏幕边缘）、滚轮缩放、`Ctrl+滚轮` 透明度、点击穿透、双击语音贴图播放、中键/Esc 关闭；**重启后自动恢复**；**右键菜单**可复制/另存为/缩放预设/置顶/穿透/关闭/销毁 |
| 贴图分组 | ✅ | 分组管理（新建/重命名/删除/整体显隐），每组可绑定**独立全局热键**切换显隐；另有总开关热键 |
| 剪贴板贴图 | ✅ | 一键把剪贴板图片钉在屏幕上 |
| 长截图 | ✅ | 选区后自动滚轮+逐帧捕获+重叠区拼接，**支持纵向/横向**（设置→截图 中切换）；静止帧判定、固定页眉/页脚剔除、反向滚动识别；适合无固定表头/弱动画的页面 |
| 录屏 | ✅ | 三种模式（选区 / 全屏 / 前台窗口）；4–60 fps；分辨率预设（原始 / 1080p / 720p）；可选摄像头画中画、系统声音与麦克风（双音轨混音）；安装 `ffmpeg` 时输出 MP4，否则回退 GIF |
| 离线 OCR | ✅ | 离线识别：Windows 用内置 `Windows.Media.Ocr`，macOS 用 Vision，Linux 用 Tesseract；工具栏一键选取区域识别；CLI `pinsight shot --ocr` 整屏识别 |
| 图片上传 | ✅ | 编辑器上传按钮 + CLI `--upload`；默认本地后端落盘到 `<截图目录>/uploaded/`，可切 HTTP（POST/PUT、表单或 JSON 响应） |
| 语音便签 | ✅ | 可录制带音轨的录屏便签；双击贴图（或右键菜单）用系统默认播放器播放 |
| 全局热键 | ✅ | 10 个动作均可在设置页内「录制」自定义（点 Record 后按组合键，Esc 取消），即时生效；注册失败会标红并说明原因 |
| 命令行 | ✅ | 无窗口子命令（scrot/maim 风格）：`shot` 截图、`pdf` 拼 PDF、`gif` 编辑动图、`voice` 录音便签，详见下文 |
| 单实例 | ✅ | 重复启动不会注册第二套热键，而是唤起已在运行的实例（Windows 命名互斥量，其他平台锁文件 + PID 存活检测） |
| 托盘菜单 | ✅ | Windows / macOS / Linux 三平台系统托盘 + 本地化右键菜单（含各项快捷键提示），Windows 上 Explorer 重启后自动恢复 |
| 自定义背景 | ✅ | 主窗口背景图：文件选择、高斯模糊、压暗 veil、cover/contain/stretch 三种适配 |
| 开机自启 | ✅ | Windows 注册表 / Linux `.desktop` / macOS LaunchAgent，设置页一键开关 |
| 便携模式 | ✅ | `--portable` 或 `pinsight.portable` 标记文件：配置与截图全部落在安装目录内 |
| MCP | ✅ | `--mcp` 跑无窗口的 stdio 服务（不需要显示服务器）；`--mcp --with-gui` 则是带窗口的；设置页可一键随界面启动；另可在 `127.0.0.1` 提供 HTTP 端点；暴露 11 个工具（含 `ocr_image` 与 `ai_analyze`） |
| AI 解读 | ✅ | 截图后一键问视觉模型「这是什么 / 下一步做什么」：覆盖层工具栏（带追问）+ 首页 Action Bar + 全局热键 `Ctrl+Shift+I` + `pinsight ai` + MCP `ai_analyze`；三种协议：OpenAI 兼容（OpenAI、DeepSeek、xAI Grok、OpenRouter、通义千问 VL、GLM-4V、Kimi、SiliconFlow、本地 Ollama / LM Studio）、Anthropic Claude、Google Gemini；设置页有预设、协议、连接测试与超时/尺寸/长度旋钮 |
| 主题 | ✅ | 跟随系统 / 浅色 / 深色，6 种强调色，即时生效 |
| 多语言 | ✅ | 简体中文、繁體中文、English、日本語、한국어、Français、Deutsch |
| 字体 | ✅ | 自动匹配系统语言字体，或指定无衬线 / 衬线 / 等宽 / 自定义字体文件；界面字号 8–16 pt 分段可选（默认 9 pt） |
| 配置持久化 | ✅ | JSON 配置，外观改动即时写回；设置页标签位置也会记住 |
| 文本标注 | ✅ | 覆盖层内联输入框，Enter 提交 / Shift+Enter 换行，字号与颜色跟随工具栏；也可用工具栏「文字」按钮提交 |
| 序号标注 | ✅ | `N` 点击即放置，编号按点击顺序自动递增（七段矢量数字），可撤销 |
| 截图画廊 | ✅ | 按日期分组（今天 / 昨天 / 本周……）；单击图片即可回到标注器二次编辑；批量勾选 → 导出 PDF / 批量上传（链接入剪贴板）/ 重命名 / 删除。删除先移入回收站，提示条 10 秒内可**撤销** |
| 屏幕取色 | ✅ | 全局 `Ctrl+Shift+K` 吸管 + 取色对话框（HEX/RGB/HSL 字段，一键复制 HEX / RGB） |
| 保存压缩 | ✅ | JPEG 可设目标体积（KB），先降质量再缩尺寸直至达标；设置页滑块或 CLI `--max-kb` |
| 控件级截图 | ✅ | `Ctrl+Shift+J` 自动吸附光标下的 UI 控件（窗口 / 面板 / 按钮级别，可配置） |
| 拖入文件 | ✅ | 把图片文件拖到主窗口即可直接打开编辑（非图片会给出原因） |

---

## 界面

主窗口由左侧图标导航 + 内容区 + 状态栏组成，所有控件（磁贴、分段控件、色板、开关、图标）
都用 `egui::Painter` 手绘，不依赖图片素材，因此能随 DPI、主题和字号无损缩放。

| 主界面 | 设置 | 贴图 | 标注 |
| --- | --- | --- | --- |
| ![capture](docs/images/main.png) | ![settings](docs/images/settings.png) | ![pins](docs/images/pins.jpg) | ![annotate](docs/images/demo.jpg) |

### 主题

- **跟随系统**（默认）/ **浅色** / **深色**，切换即时生效并写回配置。
- **6 种强调色**：蓝、紫、翡翠、琥珀、玫红、青色。强调色同时决定选中态、主按钮、选区描边和贴图卡片高亮。
- 冻结层与工具栏始终使用暗色玻璃质感，保证在任意桌面背景上都有足够对比度。

### 多语言

支持 7 种语言，首次启动按 Windows 界面语言自动选择：

| 语言 | 代码 |
| --- | --- |
| 简体中文 | `zh-hans` |
| 繁體中文 | `zh-hant` |
| English | `en` |
| 日本語 | `ja` |
| 한국어 | `ko` |
| Français | `fr` |
| Deutsch | `de` |

全部文案集中在 [`src/i18n.rs`](src/i18n.rs) 的一张表里，新增语言只需加一列；
`strings!` 宏会把它展开成 `&'static str` 结构体，**漏翻会在编译期报错**而不是运行时空字符串。

### 字体

- **自动**：按当前界面语言挑选系统字体（简中 → 微软雅黑、繁中 → 微軟 JhengHei、
  日文 → Yu Gothic、韩文 → Malgun Gothic…），并追加 CJK 回退字体，避免豆腐块。
- **无衬线 / 衬线 / 等宽**：从系统字体目录中挑选最合适的候选。
- **自定义**：填入任意 `.ttf` / `.otf` / `.ttc` 路径（例如思源黑体）。
- **字号**：8–16 pt 分段可选（默认 9 pt），影响全部文本样式（标题、正文、快捷键徽章）。

设置页底部会显示实际解析到的字体组合，例如 `字体: Microsoft YaHei + Microsoft JhengHei`，
方便排查"为什么看起来没变"。

### 托盘与背景

- **托盘**：Windows / macOS / Linux 三平台系统托盘常驻图标，右键菜单包含区域截图、全屏、剪贴板贴图、长截图、
  录屏、保存最近、显示主窗口、退出，每一项后面都跟着当前快捷键。Windows 上 Explorer 崩溃重启后
  图标会自动重新注册。Windows 关闭主窗口默认是"藏到托盘"而不是退出（`close_to_tray`，其它平台可在设置页开启），
  托盘里的"退出"才是真正结束进程。
- **背景**：主窗口可以换成任意图片（`png/jpg/webp/bmp`），带高斯模糊、压暗和
  cover / contain / stretch 三种适配方式；换图、调模糊、调暗度都即时生效并写回配置。

---

## 快速开始

### 下载（普通用户）

直接从 [Releases](https://github.com/yiqiui/PinSight/releases) 页面取预编译包：Windows 提供安装包（`.exe`）和便携 `.zip`；macOS / Linux 提供 `.zip` / `.tar.gz` 压缩包（各含 x64 与 ARM64）。解压即可运行，无需安装 Rust。

> 想从源码构建？见下方[构建与运行](#构建与运行)。

### 环境要求

- Windows 10 / 11（x64 / ARM64）功能最全；macOS 与 Linux 可构建运行（贴图切换为 egui 视口，
  托盘、长截图滚轮模拟等为平台能力裁剪后的行为）
- Rust **1.85+**（edition 2024）
- 可选：`ffmpeg` 在 `PATH` 中，用于 MP4 录屏；否则自动回退到 GIF
- 可选（仅打包 installer 需要）：Inno Setup 6（`iscc`）

### 构建与运行

```powershell
git clone https://github.com/yiqiui/PinSight.git
cd PinSight

# 开发运行
cargo run

# 发布构建
cargo build --release
.\target\release\pinsight.exe
```

启动后主窗口会显示热键注册状态。按下 **`Ctrl+Shift+A`** 开始区域截图。

> 首次运行会在 `%APPDATA%\PinSight\config.json` 写入默认配置，并在
> `%USERPROFILE%\Pictures\PinSight` 创建输出目录。
> 便携模式下两者都改为安装目录下的 `data\` 与 `captures\`，不写注册表、不碰 `%APPDATA%`。

### 最小使用流程

1. `Ctrl+Shift+A` → 屏幕冻结、出现选区覆盖层。
2. 拖拽框选；按 `R/E/A/L/D/H/M` 切换标注工具（`V` 回到选择，`G` 测量，`F` 自由套索）。
3. `Enter` 复制到剪贴板，`P` 贴图，`Ctrl+S` 保存 PNG，`Esc` 取消。
4. 贴图窗口：左键拖动，滚轮缩放，`Ctrl+滚轮` 调透明度，中键或 `Esc` 关闭；
   主窗口的 Pin 列表可以切换点击穿透、复制、保存、关闭。

### 命令行截图（scrot / maim 风格）

不开窗口、不建 GL 上下文，适合脚本、远程会话和没有托盘的 Linux 桌面：

`pinsight` 的无头命令（别名 `capture` / `screenshot`）：

```text
# shot：截图（scrot/maim 风格，无窗口、无 GL 上下文）
pinsight shot                              # 光标所在显示器 → 保存目录，stdout 打印路径
pinsight shot --out shot.png               # → 指定文件
pinsight shot --region 100,100,640,480     # 物理像素矩形 X,Y,W,H
pinsight shot --monitor 65537 --out m.png  # 指定显示器（id 见 --list-monitors）
pinsight shot --window 12345 --out w.png   # 指定顶层窗口（id 见 --list-windows）
pinsight shot --clipboard                  # 只进剪贴板
pinsight shot --upload                     # 上传后 stdout 打印分享链接
pinsight shot --ocr                        # 离线 OCR 识别，文本打 stdout、路径打 stderr
pinsight shot --delay 3 --out s.png        # 3 秒后截
pinsight shot --list-monitors              # 列出显示器 id 与几何
pinsight shot --list-windows               # 列出窗口 id / 标题

# pdf：多张图片合并为一个 PDF（长截图自动跨页，透明背景铺白）
pinsight pdf a.png b.png --out book.pdf

# gif：编辑现有动图
pinsight gif trim  clip.gif --start 2 --end 20   # 裁剪片段（按帧）
pinsight gif crop  clip.gif --x 10 --y 10 --w 200 --h 120   # 裁切画面（矩形）
pinsight gif text  clip.gif --text "Hello" --font 48 --pos 3   # 烧字（pos 0..4）
pinsight gif mp4   clip.gif                          # 转 H.264 MP4（需 ffmpeg）

# voice：麦克风录音便签 → WAV（需 ffmpeg）
pinsight voice --out note.wav --seconds 30
```

约定与 `maim` 一致：`stdout` 只输出机器可读的一行结果（截图 = 绝对路径、
`--upload` = 分享链接、`--ocr` = 识别文本、`pdf`/`gif`/`voice` = 产物路径），
错误写 `stderr` 并以非零码退出。`--clipboard` 可与 `--out` 同时使用。
`gif` 与 `voice` 需要系统安装 `ffmpeg`。

### 安装与打包

```powershell
# 一条命令产出便携 zip + 安装包（dist\ 下）
powershell -ExecutionPolicy Bypass -File scripts\package.ps1

# 没有 Inno Setup 时只出便携包
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -SkipInstaller

# UPX 压缩版：便携 zip 和安装包都用压缩后的 exe（约 11.6 MB → 4.5 MB）
# 需要 upx 在 PATH 上；可能触发杀软误报，所以默认关闭
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -Upx
```

只重打包（不重新编译），一次产出普通版 + UPX 版：

```bash
python tools/_repackage_portable.py                        # 两个包都出
PINSIGHT_UPX_ONLY=1 python tools/_repackage_portable.py    # 只出 UPX 版
```

- **安装版**（`dist\PinSight-<version>-setup.exe`）：Inno Setup 6 构建，
  **安装目录由用户自选**（默认 `%LOCALAPPDATA%\Programs\PinSight`），可选创建桌面图标、
  可选开机自启；卸载走系统"添加或删除程序"。
- **便携版**（`dist\PinSight-<version>-portable.zip`）：解压即用，文件夹里自带
  `pinsight.portable` 标记文件——程序检测到它就把配置、背景图、截图全部放在
  本目录的 `data\` / `captures\` 里，整个文件夹可以随意拷贝/删除，不在系统里留痕迹。
  删除该标记文件即可恢复为"按用户安装"行为。
- 也可以手动触发便携模式：`pinsight.exe --portable` 或环境变量 `PINSIGHT_PORTABLE=1`。
- CI 在每次推送 `main` 时自动构建全部 6 个平台包（Windows / macOS / Linux，各 x64 + ARM64）。`Cargo.toml` 的版本号决定结果：未变则原地替换现有 Release 的资产，变了则新建一条 Release。

---

## 快捷键

默认值（全部可在配置文件中修改）：

| 快捷键 | 动作 |
| --- | --- |
| `Ctrl+Shift+A` | 区域截图 + 标注 |
| `Ctrl+Shift+F` | 全屏截图并复制 |
| `Ctrl+Shift+V` | 把剪贴板图片贴到屏幕 |
| `Ctrl+Shift+L` | 长截图（再次按下取消） |
| `Ctrl+Shift+R` | 开始 / 停止选区录屏 |
| `Ctrl+Shift+S` | 保存最近一次截图 |
| `Ctrl+Shift+H` | 显示 / 隐藏全部贴图（Snipaste 式 F3 切换） |
| `Ctrl+Shift+P` | 重复上次区域截图（直接复制，无需再框选） |
| `Ctrl+Shift+K` | 全局取色器（屏幕吸管） |
| `Ctrl+Shift+J` | 控件级截图（自动吸附光标下的 UI 控件） |

> 早期版本使用 `Ctrl+Alt+*`，实测与 Snipaste / QQ / 微信的截图快捷键冲突，因此改为
> `Ctrl+Shift+*`。如果你的系统仍冲突，启动时主窗口会列出不可用的组合。

全部 10 个组合都可以在**设置页 → 快捷键**里直接重新录制：点某一行的 `Record`，
然后按下新的组合键（需要至少一个修饰键，`Esc` 取消）。录制成功后立即重新注册，
无需重启；被其他程序占用的组合会标红并说明原因。

### 窗口快捷键

主窗口有焦点时可用（采用浏览器、Slack 等通用的绑定，所以固定不可改，
在**设置 → 控制 → 应用内快捷键**里也有列表）：

| 按键 | 动作 |
| --- | --- |
| `Ctrl+1` … `Ctrl+5` | 截图 / 历史 / 贴图 / GIF / 设置（macOS 为 `Cmd+1…5`） |
| `Ctrl+F` | 跳到历史页并把光标放进搜索框 |
| `←` `→` `↑` `↓` | 在图库里移动焦点环（列数跟随窗口宽度） |
| `Enter` | 打开焦点所在的那张截图（进编辑器） |

这些快捷键在搜索框有焦点时依然生效（和浏览器里 `Ctrl+1` 的行为一致），
但弹出模态对话框时不会触发。方向键只在按过方向键之后才有焦点环 —— 它不会
自己出现，因此不会从输入框手里抢走 Enter。

**清空图库**：图库工具栏最右侧的 `清空图库` 需要按两次（第二下按钮会变红并
说明将移走多少张），清空的文件同样先进回收站，状态栏保留 10 秒的「撤销」。

### 覆盖层内快捷键

| 按键 | 动作 |
| --- | --- |
| `V` | 选择/移动选区 |
| `R` / `E` / `A` / `L` / `D` / `H` / `M` / `N` / `T` / `G` / `F` | 矩形 / 椭圆 / 箭头 / 直线 / 画笔 / 高亮 / 马赛克 / 序号标注 / 文字 / 测量标尺 / 自由套索 |
| `Ctrl+Z` | 撤销上一个标注 |
| `Ctrl+Y` | 重做（`Ctrl+Shift+Z` 同样有效，但部分输入法会占用该组合） |
| `Enter` | 确认默认动作（复制或开始长截图/录屏） |
| `P` | 贴图 |
| `Ctrl+S` | 保存 PNG |
| `Ctrl+C` | 复制 |
| `Backspace` / `Delete` | 删除最后一个标注 |
| `Esc` | 取消 |

上表所有按键本身也可配置（配置文件里的 `app_keys` / 设置页「鼠标与控件」标签），
包括确认 / 贴图 / 复制 / 保存 / 取消 / 撤销 / 重做，直接输入组合即可，无需录制。

序号标注（`N`）点击即放置，编号按点击顺序自动递增（1、2、3…），
颜色跟随当前色板，可以用撤销回退。

文字标注（`T`）点击后出现内联输入框，输入完成按 `Enter` 放置、`Esc` 取消；
字号跟随工具栏的线宽滑块，颜色跟随色板。落盘时用与界面相同的字体文件轮廓化，
预览与最终 PNG 一致。

---

## MCP 集成

### 启动

`--mcp` 跑的是**独立的 stdio 服务**——没有窗口、没有事件循环、不需要显示服务器，所以无头机器（CI、服务器、ssh 会话）上的 MCP 客户端可以直接拉起它：

```powershell
.\target\release\pinsight.exe --mcp
```

另外两种形态：

- `pinsight --mcp --with-gui`——窗口 **和** stdio 服务在同一个进程里，需要窗口的工具（`capture_screenshot`、`pin_image`、`get_status` 等）才能通过 stdio 用。
- **设置 → AI → 随界面启动 stdio 服务**（`mcp_enabled`）——不用传参数，AI 客户端正常启动 PinSight 就能拿到工具。
  这个开关即时生效：关掉时界面右上的 MCP 状态会立刻变成「未启用」，无需重启。已经连着的 stdio 客户端会保留当前会话到它自己退出为止。

走 stdio 时，需要窗口的工具得有 GUI：没有就立刻返回一句说明（不会干等到回复超时）。

**本机 HTTP**（客户端不方便拉起子进程时用）：

```powershell
# 仅监听 127.0.0.1，不对外暴露
.\target\release\pinsight.exe mcp-http --port 8712
```

或在 **设置 → AI → 在本机 127.0.0.1 提供 HTTP 接口** 打开开关（默认端口 8712，可改），
开关即时生效，不需要重启。端点：`POST http://127.0.0.1:8712/mcp`（JSON-RPC 2.0，支持批量），
`GET /health` 返回服务状态。

**HTTP 传输需要鉴权**：`pinsight mcp-http` 启动时会打印一枚 `Authorization: Bearer …` 令牌，
每次 `POST /mcp` 都要在请求头里带上它（只接受回环 `Host`，不返回 CORS 头，浏览器跨源读不到）。
设置 → AI 会显示令牌，并给出带好请求头、可直接粘贴的 `mcpServers` 配置（「复制配置」按钮）。
`GET /health` 保持公开，供 Docker 健康检查使用。

日志写 stderr，stdout 只输出 JSON-RPC，符合 MCP stdio 约定。

### Claude Desktop

编辑 `claude_desktop_config.json`：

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

项目根目录 `.cursor/mcp.json`：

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

### 工具列表

| 工具 | 参数 | 作用 |
| --- | --- | --- |
| `capture_screenshot` | `monitor_id?`, `save?`, `return_base64?` | 截取整个显示器；调用时会先把主窗口移出画面 |
| `capture_region` | `x`, `y`, `width`, `height`, `save?`, `return_base64?` | 截取物理桌面矩形 |
| `pin_image` | `path` 或 `base64` | 贴一张本地/内联图片 |
| `list_pins` | — | 列出当前贴图 |
| `close_pin` | `id` | 关闭指定贴图 |
| `start_recording` | `monitor_id?`, `x?`, `y?`, `width?`, `height?`, `fps?` | 开始录屏 |
| `stop_recording` | — | 停止并返回文件路径 |
| `long_screenshot` | `monitor_id?`, `x?`, `y?`, `width?`, `height?`, `max_height?` | 滚动截长图并保存 |
| `ocr_image` | `path` 或 `base64` | 离线 OCR，返回整段文字与每个词的包围盒 |
| `ai_analyze` | `path` 或 `base64`, `prompt?`, `ocr_text?`, `model?`, `provider?` | 用设置里配好的视觉模型解读图片（`prompt` 留空则用默认指令；`provider` 可选 `openai` / `anthropic` / `google`） |
| `get_status` | — | 版本、贴图数、录制状态、输出目录 |

`ai_analyze` 的端点 / 密钥 / 模型都来自 PinSight 自己的 AI 设置，客户端不需要持有 API key。
`pinsight mcp-http` 无窗口运行时，需要 GUI 的工具（截图、贴图、录屏、`get_status`）会立刻返回明确的错误，
而 `ocr_image` / `ai_analyze` / `long_screenshot` 照常可用。

示例（JSON-RPC）：

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call",
 "params":{"name":"capture_region",
           "arguments":{"x":100,"y":100,"width":640,"height":480}}}
```

MCP 的坐标使用**物理像素**。多显示器、混合缩放时，建议先用
`capture_screenshot` 或 `get_status` 确认显示器信息。

---

## AI 解读

截图之后直接问模型这是什么东西，比人眼扫一遍更快。PinSight 支持**三种接口协议**，你用哪个厂商的模型都能接，不绑定任何一家，也不引入 SDK：

| 协议 | 端点 | 请求方式 |
| --- | --- | --- |
| `openai` | OpenAI、**DeepSeek**、**xAI Grok**、OpenRouter、通义千问 VL、GLM-4V、Kimi、SiliconFlow、Ollama / LM Studio | `POST {base}/chat/completions`，`Authorization: Bearer` |
| `anthropic` | **Claude** | `POST {base}/messages`，`x-api-key` + `anthropic-version` |
| `google` | **Gemini** | `POST {base}/models/{model}:generateContent?key=…` |

- **设置 → AI**：开关、**服务商**下拉（OpenAI / Anthropic Claude / Google Gemini / xAI Grok / DeepSeek / OpenRouter / Qwen-VL / GLM-4V / Kimi / SiliconFlow / Ollama / 自定义）、单独的**协议**行（手填网关时用）、API 地址、密钥、模型、指令、回答长度、图片最长边、超时、是否附带 OCR 文字，以及「测试连接」。
- **覆盖层工具栏**：`AI 解读` pill，和 OCR / 翻译并排；没配置时是禁用态并说明原因，不会点了没反应。答案面板会显示是哪个模型答的、问的是什么，并带一个**追问输入框**，可以就同一块选区继续问「这个报错什么意思」。
- **首页 Action Bar**：最近截图的 `AI 解读`，一点即打开编辑器并立刻开始分析。
- **全局热键** `Ctrl+Shift+I`：不开窗口，直接让模型解读最近一次截图。
- **命令行**：`pinsight ai <图片> --prompt "..." [--model M] [--provider openai|anthropic|google]`，无窗口可用，方便脚本化。
- **MCP**：`ai_analyze` 工具，客户端传图片（+ 可选 `prompt` / `ocr_text` / `model` / `provider`），端点与密钥用 PinSight 自己的配置。

配置示例：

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

要点：

- **协议跟着服务商走**：选了 Claude 或 Gemini 那一行，协议会自动切到 Anthropic / Gemini，密钥不会再发到 `/chat/completions`。手填的地址如果没动过下拉，会按域名猜（`api.anthropic.com` → Anthropic，`generativelanguage.googleapis.com` → Gemini）。
- **本机端点不需要密钥**：`base_url` 指向 `127.0.0.1` / `localhost` 时（Ollama、LM Studio），
  `api_key` 留空即可。
- **图片先缩放再上传**：`max_side` 是上传前的最长边（默认 1280），4K 截图会等比缩到该尺寸；
  纯色/线框内容 PNG 单独处理，超大时回退 JPEG，避免被端点拒绝。
- **离线 OCR 文字可作补充上下文**：`include_ocr` 打开时，会先把选区 OCR 出来一起发过去，
  这样模型拿得到精确字符而不必"看像素猜字"。
- **默认关闭**：不配置就不会有任何对外请求；`prompt` 留空时用内置指令
  "描述画面并给出最多 3 条可执行的下一步"。
- 错误分档可读：未配置 / 地址无效 / 缺密钥 / 网络不可达 / 端点返回异常 / 图片准备失败，
  UI 上逐条给出本地化说明，MCP 与 CLI 则返回 `TAG: 详情`。

---

## Docker：只在服务端跑的 MCP

桌面端的核心能力天生是桌面专属的：截屏、贴图、录屏、全局热键、托盘，在容器里都没有意义；而这个项目的前提就是原生构建、不带 WebView。所以 Docker 镜像里装的是 **MCP 服务端 + 离线 OCR 引擎 + 视觉模型客户端**——PinSight 里真正不需要窗口的那部分。

```bash
docker build -t pinsight-mcp .

docker run -d --name pinsight-mcp \
  -p 127.0.0.1:8712:8712 \
  -v pinsight-config:/root/.config/PinSight \
  -v pinsight-shots:/data/shots \
  pinsight-mcp
```

然后把任意 MCP 客户端指向 `http://127.0.0.1:8712/mcp`（streamable HTTP），或者手动确认一下：

```bash
curl http://127.0.0.1:8712/health
# {"endpoint":"/mcp","requests":0,"server":"pinsight","transport":"http","version":"0.1.4"}
```

容器里能用：`ocr_image`（Tesseract，带英文 + 中文 + 日文语言包）、`ai_analyze`（三种协议都行，密钥写在卷里的 `config.json`，不进镜像）、`long_screenshot`。不能用：`capture_screenshot`、`capture_region`、`pin_image`、`list_pins`、`close_pin`、`start_recording`、`stop_recording`、`get_status`——这些会立刻返回「需要窗口」的说明，而不是干等到超时。

AI 端点只需要在配置卷上设一次：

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

监听只绑容器内的 `127.0.0.1`，从宿主机访问需要显式 `-p 127.0.0.1:8712:8712`，不对外暴露。`HEALTHCHECK` 跑的是 `pinsight healthcheck`，会探 `/health` 并确认应答的确实是 PinSight。

---

## 配置

配置文件路径：

```text
%APPDATA%\PinSight\config.json
```

完整默认配置见 [`config.example.json`](config.example.json)——共 122 个字段，覆盖热键、截图、贴图、录屏、上传、自动化、翻译、外观与界面偏好；
可以整份拷走当作起点再裁剪。摘录片段：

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

部分字段说明（完整字段以 `config.example.json` 为准）：

- `record_fps`：录屏帧率（4–60），MP4 与 GIF 共用；`gif_fps` 为旧字段，已不再参与录制。
- `record_countdown`：录屏开始前的倒计时秒数（0 / 3 / 5，最长 10），留出摆好窗口的时间。
- `record_mode`：`region`（选区，弹出选择层）/ `screen`（全屏，光标所在显示器）/ `window`（前台窗口）。
- `record_resolution`：`source`（原始）/ `r1080`（1920×1080）/ `r720`（1280×720）；仅 MP4 路径缩放，GIF 用原始尺寸。
- `record_webcam` + `webcam_device`：摄像头画中画（右下角气泡），留空设备名用默认摄像头；仅 MP4。
- `record_system_audio` + `system_audio_device`：系统声音（Windows 用 WASAPI 回环；macOS/Linux 需显式指定 BlackHole/监听设备）。
- `record_mic` + `mic_device`：麦克风；留空用平台默认输入设备。系统声音与麦克风同时开启时用 `amix` 混成一条音轨。
- `name_template` + `image_format` + `image_quality`：保存文件命名模板（占位符见设置页「命名规则」）、
  格式（`png` / `jpg` / `webp` / `bmp` / `tiff` / `gif`）与 JPEG 质量。
- `save_max_kb`：JPEG 保存的目标体积（KB），`0` 为关闭；先降质量再缩尺寸直至达标。
- `clipboard_mode`：截图后的剪贴板行为——`image`（图片）/ `file`（写入保存后的文件路径）/ `disabled`。
- `long_capture_max_height`：长截图最大高度，防止内存失控。
- `long_capture_horizontal`：长截图切换为横向（向右滚动）拼接。
- `upload`：图片上传后端配置（默认本地目录，可切 HTTP POST/PUT 或预置服务商）。
- `automation`：定时 / 间隔 / 区域监控截图与截图后工作流链，默认全部关闭。
- `translate`：OCR 翻译服务商（`google` / `deepl` / 自定义端点），用于 OCR 面板的翻译按钮。
- `app_keys`：覆盖层内每个快捷键，以文本形式存储（`"V"`、`"Ctrl+Z"`），可直接输入修改。
- `pin_restore_limit`：重启后恢复的贴图数量上限（贴图通过恢复清单持久化）。
- `mcp_enabled`：是否随界面一起启动 MCP stdio 服务（等价于总是带 `--mcp --with-gui`）；单独 `--mcp` 跑的是无窗口的 stdio 服务。
- `mcp_http_enabled` / `mcp_http_port`：在本机 `127.0.0.1` 提供 HTTP MCP 端点，默认端口 8712；仅回环地址，不对外暴露。
- `ai`：视觉模型设置，见下方「AI 解读」。
- `theme`：`system` / `light` / `dark`。
- `accent`：`blue` / `violet` / `emerald` / `amber` / `rose` / `cyan`。
- `lang`：`zh-hans` / `zh-hant` / `en` / `ja` / `ko` / `fr` / `de`。
- `font`：`auto` / `sans` / `serif` / `mono` / `custom`；`custom` 时读取 `font_path`。
- `font_size_pt`：界面字号（pt），可选 8 / 9 / 10 / 11 / 12 / 14 / 16，默认 9。
- `bg_image`：主窗口背景图片路径，`null` 为纯色；`bg_blur` 为高斯模糊半径（px），
  `bg_dim` 为压暗强度（0–0.85），`bg_fit` 为 `cover` / `contain` / `stretch`。
- `close_to_tray`：关闭主窗口时藏到托盘而非退出（Windows 默认开启；现三平台均支持托盘，其它平台可在设置页开启）。
- `run_at_startup`：开机自启（Windows 注册表 / Linux autostart / macOS LaunchAgent）。
- `settings_tab`：设置页记住的标签，`general` / `appearance` / `capture` / `pins` / `output` / `controls`（别名 `hotkeys`）/ `updates` / `ai` / `about`。

外观相关的字段在设置页改动后立即写回，不需要重启。

---

## 架构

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

### 目录结构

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
│       └── release.yml           # 推送 main：Windows/macOS/Linux（x64 + ARM64），版本驱动的发布
├── assets/
│   ├── icon.png                  # 应用图标（取景框 + 镜头，Claude 暖色风格）
│   ├── icon.ico                  # Windows 图标
│   └── tray.ico                  # 托盘图标（多分辨率）
├── docs/
│   ├── ARCHITECTURE.md          # 线程、坐标、数据流、失败模式
│   └── images/                  # demo / main / settings / pins 截图
├── packaging/
│   └── windows/
│       └── pinsight.iss          # Inno Setup 脚本（自选安装目录 / 开机自启任务）
├── scripts/
│   ├── package.ps1               # 产出便携 zip + 安装包
│   ├── make_assets.py            # 生成 icon 与 README 演示图
│   ├── make_icon.py              # 绘制应用/托盘图标
│   ├── measure.py                # 内存/CPU 采样脚本
│   ├── preview.py                # 驱动主窗口逐页截图（外观走查用）
│   ├── overlay_drag.py           # 唤出冻结层并拖出选区后截图
│   ├── pin_flow.py               # 端到端跑一遍 截图 → 贴图 → 贴图列表
│   ├── shot.py                   # PrintWindow 抓取单个窗口
│   ├── shot_ui.py                # 像素级 UI 自动化验收（点击/按键/找色）
│   ├── undo_probe.py             # 端到端验证撤销/重做（像素计数）
│   └── number_probe.py           # 端到端验证序号标注（圆盘+数字检测）
├── src/
│   ├── main.rs                       # CLI、日志、eframe 启动、窗口图标
│   ├── app.rs                        # 应用状态机、页面、主窗口、捕获流程编排
│   ├── cli.rs                        # 命令行入口：shot / pdf / gif / voice 子命令
│   ├── app_keys.rs                   # 覆盖层内快捷键（"V"/"Ctrl+Z" 文本）解析
│   ├── ui.rs                         # 手绘控件与矢量图标集（24×24 网格）
│   ├── theme.rs                      # 调色板、控件样式、字号阶梯
│   ├── fonts.rs                      # 系统字体发现与语言匹配
│   ├── i18n.rs                       # 7 种语言的文案表与语言检测
│   ├── text_font.rs                  # 文字标注字形轮廓光栅化
│   ├── capture.rs                    # 显示器枚举 / 全屏 / 物理矩形抓取
│   ├── overlay.rs                    # 冻结层、选区、工具栏、快捷键
│   ├── annotate.rs                   # 标注模型、预览、tiny-skia 光栅化
│   ├── marklayer.rs                  # 录屏叠加标注层（双置顶透明窗口）
│   ├── pin.rs                        # Windows 原生贴图窗口（Win32 消息循环 + GDI）
│   ├── pin_viewport.rs               # 其他平台的贴图（egui 视口实现）
│   ├── pin_layout.rs                 # 贴图平铺 / 网格对齐排列
│   ├── pin_restore.rs                # 贴图跨重启恢复（清单 + PNG）
│   ├── snap.rs                       # 控件级截图（UI 元素吸附，Ctrl+Shift+J）
│   ├── decorate.rs                   # 截图后装饰：边框 / 阴影 / 水印
│   ├── window_shadow.rs              # 整窗阴影处理
│   ├── effects.rs                    # 光标高亮环 / 点击涟漪特效
│   ├── filters.rs                    # 图像滤镜：旋转 / 翻转 / 透视 / 模糊 / 反相
│   ├── hud.rs                        # 后台任务浮动状态窗口
│   ├── longshot.rs                   # 滚动捕获、重叠检测、拼接（纵向 + 横向）
│   ├── record.rs                     # 录屏线程、GIF 编码、ffmpeg MP4
│   ├── ocr.rs                        # 离线 OCR（Windows.Media.Ocr / macOS Vision / Linux Tesseract）
│   ├── ocr_text.rs                   # OCR 文本后处理 / 词块排版
│   ├── translate.rs                  # OCR 翻译（Google / DeepL / 自定义端点）
│   ├── qr.rs                         # 二维码识别 + 生成
│   ├── voice.rs                      # 麦克风录音便签（ffmpeg → WAV）
│   ├── gifedit.rs                    # GIF 编辑：裁剪片段 / 裁切画面 / 加文字 / 转 MP4
│   ├── trim.rs                       # 录屏裁剪辅助
│   ├── pdf.rs                        # PDF 页面栅格化（可选）
│   ├── hotkeys.rs                    # 全局热键注册、解析、冲突分类、热更新
│   ├── tray.rs                       # Windows 托盘图标、消息窗口与右键菜单（Win32）
│   ├── tray_stub.rs                  # macOS / Linux 托盘（tray-icon：NSStatusItem / AppIndicator）
│   ├── startup.rs                    # 开机自启（注册表 / .desktop / LaunchAgent）
│   ├── single_instance.rs            # 单实例：命名互斥量 / 锁文件 + PID 存活检测
│   ├── background.rs                 # 自定义背景图：解码、模糊、适配、纹理
│   ├── picker.rs                     # Windows 风格取色对话框
│   ├── automation.rs                 # 定时 / 间隔 / 区域监控截图
│   ├── autorun.rs                    # 截图后工作流链执行
│   ├── naming.rs                     # 保存文件名模板（占位符展开）
│   ├── clipboard.rs                  # 剪贴板输出（按 ClipboardMode，arboard）
│   ├── upload.rs                     # 图片上传（HTTP / 本地后端）
│   ├── upload_presets.rs             # 上传服务商预置
│   ├── update.rs                     # 更新检查 / 下载
│   ├── hdr.rs                        # HDR 高级色彩检测与修正
│   ├── ai.rs                         # 视觉模型客户端：OpenAI 兼容 / Claude / Gemini
│   ├── mcp.rs                        # 手写 MCP stdio + HTTP server + 11 个工具定义
│   ├── config.rs                     # JSON 配置读写、便携模式路径解析
│   └── util.rs                       # 时间戳、PNG、剪贴板、路径工具
└── .gitignore
```

### 技术栈

| 层 | 选型 | 理由 |
| --- | --- | --- |
| GUI | `egui` + `eframe`（glow） | 纯 Rust、立即模式、无 WebView、编译快 |
| 控件与图标 | 自绘（`egui::Painter`） | 主题/字号/DPI 变化时无损缩放，不依赖图片素材 |
| 字体 | `FontDefinitions` + 系统字体扫描 | 按语言挑主字体并追加 CJK 回退，避免豆腐块 |
| 屏幕捕获 | `xcap` | 多显示器、区域捕获、Windows 原生后端 |
| 标注光栅化 | `tiny-skia` | CPU 抗锯齿路径，输出稳定，无 GPU 依赖 |
| 贴图窗口 | Win32 `WS_POPUP` + GDI（Windows）/ egui 视口（其他平台） | Windows 上真正常驻置顶、无边框、可点击穿透；其他平台用视口保持同一套交互 |
| 滚动模拟 | `enigo` | 发送鼠标滚轮 |
| 全局热键 | `global-hotkey` | Windows RegisterHotKey 封装；改键时复用同一 manager 热更新 |
| 托盘 | Windows：`windows` crate（`Shell_NotifyIconW` + message-only 窗口）；macOS / Linux：`tray-icon` | Windows 消息窗口挂在 UI 线程由 winit 消息泵派发；其他平台用 NSStatusItem / AppIndicator，菜单事件每帧轮询 |
| 文件选择 | `rfd` | 跨平台原生对话框（IFileOpenDialog / NSOpenPanel / zenity），非 WebView |
| 录屏 | `gif` + 可选 `ffmpeg` | 零外部依赖的 GIF；有 ffmpeg 时输出 MP4 |
| MCP | 手写 JSON-RPC stdio | 避免 async runtime 与 SDK 版本绑定，协议可控 |
| 剪贴板 | `arboard` | 图片剪贴板支持 |
| 日志 | `tracing` + `tracing-subscriber` | stderr 日志，不污染 MCP stdout |

---

## 设计取舍

### 为什么不用 Tauri / React

Tauri 的 UI 层就是 WebView。截图工具最敏感的路径是**冻结层标注**与**贴图窗口响应**，
把这两块交给 WebView 会引入合成延迟、跨窗口状态同步和更高的内存占用。PinSight 选择
`egui` 做控制面板与覆盖层，贴图则直接使用 Win32 窗口，整条链路保持原生。

### 为什么贴图不用 egui 子窗口

`egui` 的 immediate/deferred viewport 适合临时窗口，但在实测中，长期存在的无边框贴图
窗口在纹理上传和重绘调度上不够稳定。PinSight 改为每个贴图一个 Win32 消息循环线程，
用 GDI `StretchDIBits` 直接呈现位图：置顶、拖动、缩放、透明度和点击穿透都由系统窗口
管理器处理，行为可预测。

### 截图时如何避免截到自己

主窗口不能简单 `hide()`：隐藏后 eframe 不再运行 UI pass，覆盖层也无法渲染。PinSight
的做法是把主窗口移到虚拟桌面之外（`-10000, -10000`，而不是 Windows 会当成最小化的
`-32000`），等待约 140ms 再抓屏，随后恢复位置与焦点。

### 性能与内存

发布构建（Windows 11 / 125% 缩放 / 简体中文界面）实测：

| 指标 | 数值 | 备注 |
| --- | --- | --- |
| 空闲工作集（任务管理器「内存」列） | **≈ 5 MB** | 启动 8 秒后与最小化到托盘时调用 `SetProcessWorkingSetSize` 把页面交还系统；下次交互按需缺页调回（几毫秒） |
| 空闲私有提交 | **≈ 47 MB** | 其中 **≈ 46 MB 是 egui/eframe/glow + Intel WGL 驱动的空窗底噪**：实测一个只有 `ui.label("hello")` 的 eframe 程序就是 47.8 MB 私有，PinSight 自身只多约 1–2 MB |
| 启动后未修剪时的工作集 | ≈ 89 MB | 含可共享的代码页与 GL 驱动映射 |
| 空闲 CPU | **0.2%** 单核 | `ControlFlow::Wait`，无输入时不重绘 |
| 启动 CPU | ≈ 0.6 s | 字体解析 + 图标图集栅格化 |

> **为什么不是 9 MB**：WebView2 类工具（DBX 等）把渲染器放在系统共享运行时里，
> 进程私有字节自然很小；egui + OpenGL 必须在进程内自带上下文与驱动分配。
> 这是选型决定的固定成本，不是应用层的浪费——上面的底噪测量就是为了把这一点量化：
> 即使砍掉 PinSight 的全部功能也只能降到约 48 MB。要做到个位数内存，只能换掉整个 UI 栈。
> 在这个约束内已经做了能做的：字体内存映射（不占私有提交）、按需 CJK 回退、
> LTO + 单 codegen unit + 剥离符号、录屏增量落盘、长截图硬上限。

几个关键的省内存设计：

- **按需加载 CJK 回退字体**：主字体已覆盖 CJK 时不再加载第二个 20MB 字体；
  确需加载时用**内存映射**而非堆拷贝，页面由页面缓存支撑、可被回收。
- **发布产物瘦身**：fat LTO + 单 codegen unit + 剥离符号，可执行文件约 11.6 MB（UPX 压缩后约 4.5 MB；含内置 emoji 字体）。
- **逐帧增量落盘**：录屏边捕获边写，内存不随时长增长。
- **长截图有硬上限**：`long_capture_max_height`（默认 20000px）与 `long_max_frames`（默认 400 帧）封顶，
  防止拼接结果失控。

复现方式：

```powershell
python scripts\measure.py 6
```

### 长截图的拼接

1. `enigo` 把光标移到选区中心并滚动若干格。
2. 等待动画稳定后抓取同一区域。
3. 在 `[h/8, 0.9h]` 范围内搜索上下帧的重叠高度，对 RGB 采样做平均绝对差。
4. 取差异最小的候选；差异过大则停止，避免把错位内容拼进去。
5. 追加新行，直到达到 `max_height` 或页面不再移动。

固定表头、悬浮按钮、滚动条和动画会破坏重叠匹配；拼接器已内置固定边剔除、静止帧跳过与反向滚动识别，
但重动画的页面可能需要缩小选区或改用手动模式。

---

## 已知限制

- **平台差异**：贴图在 Windows 用原生 Win32 窗口，macOS / Linux 自动切换为 egui 视口实现，
  交互一致但系统级行为（如真点击穿透）以平台能力为准；系统托盘三平台均可用。
- **长截图**：不适合含固定侧栏/表头、无限滚动、强动画的页面；默认最多 400 帧 / 20000px。
- **录屏**：帧率受捕获速度限制（4–60 fps 为目标值）；GIF 体积较大；MP4 / 摄像头 / 音频均需要 `ffmpeg`。
  摄像头与音频设备不可用时自动降级为纯屏幕录制；设备名填错或被占用会让该次录制失败。
  系统声音在 Windows 直接可用（WASAPI 回环），macOS / Linux 需先安装并指定 BlackHole / PulseAudio 监听设备。
- **标注**：全部标注类型（矩形 / 椭圆 / 箭头 / 直线 / 画笔 / 高亮 / 马赛克 / 序号 / 文字 / 测量 / 套索）
  均支持 `Ctrl+Z` / `Ctrl+Y` 撤销重做（快照式历史）。
- **混合 DPI 多显示器**：覆盖层用显示器逻辑坐标定位，极端缩放组合下可能需要微调。
- **热键冲突**：`global-hotkey` 注册失败时，设置页会把该组合标红并写明"已被其他程序占用"，
  不会自动改键；点 `Record` 换一个组合即可，无需重启。
- **单实例**：已实现；重复启动会唤起已有实例后退出。非 Windows 平台的"唤起"能力有限
  （无法直接操作其他进程的窗口），第二次启动只会安静退出。
- **MCP 截图**：会把 PinSight 主窗口移出画面，但已存在的贴图窗口仍可能出现在截图中。

---

## Roadmap

- [x] 文本标注（覆盖层内联输入框，Enter 提交 / Shift+Enter 换行，字号与颜色跟随工具栏）
- [x] OCR（Windows 用 `Windows.Media.Ocr`、macOS 用 Vision、Linux 用 Tesseract；工具栏一键识别 + CLI `pinsight shot --ocr`）
- [x] GIF 编辑（裁剪片段 / 裁切画面 / 加文字 / 转 MP4）
- [x] 图片上传（本地 / HTTP 后端，编辑器上传按钮 + CLI `--upload`）
- [ ] 标注图层管理
- [x] 撤销 / 重做（`Ctrl+Z` / `Ctrl+Y`，快照式历史，覆盖全部标注类型）
- [x] 序号标注（`N`，七段矢量数字，自动递增）
- [x] 单实例（命名互斥量 / 锁文件，二次启动唤起已有实例）
- [x] 滚动条感知的长截图；固定表头裁剪（另支持横向）
- [x] 控件级智能截图（`Ctrl+Shift+J`，自动吸附光标下的 UI 控件）
- [x] MCP 工具 `ocr_image`（复用本地 OCR 引擎）
- [x] AI 解读（OpenAI 兼容 / Anthropic Claude / Google Gemini 三种协议；设置页 + 覆盖层追问 + 首页 + 全局热键 + CLI + MCP `ai_analyze`）
- [x] MCP 本机 HTTP 端点（`127.0.0.1`）+ 随界面自动启动 stdio
- [x] 语音便签点击播放（双击语音贴图，或右键菜单）
- [x] 贴图旋转、阴影、吸附对齐（网格 + 屏幕边缘）
- [x] 贴图跨重启恢复；画廊二次编辑 / 批量上传 / 批量重命名
- [ ] 多显示器混合 DPI 校准（部分完成：边缘吸附已考虑 DPI）
- [ ] macOS / Linux 安装包（.dmg / .deb / AppImage）；托盘本身已完成
- [x] 主题（跟随系统 / 浅色 / 深色）、强调色、字号
- [x] 国际化：简中 / 繁中 / 英 / 日 / 韩 / 法 / 德
- [x] 字体选择与 CJK 回退
- [x] Windows 托盘图标与本地化右键菜单
- [x] 界面内热键录制与自定义（即时生效）
- [x] 自定义主窗口背景图（模糊 / 压暗 / 适配）
- [x] 开机自启（三平台）
- [x] 便携模式与自选目录的安装包
- [ ] 更多语言（西 / 葡 / 俄）与社区翻译流程

---

## 开发

```powershell
cargo fmt --all
cargo clippy --all-targets
cargo test
cargo build --release
python tools/smoke_test.py   # 进程级冒烟测试，无窗口
```

`tools/smoke_test.py` 会跑构建出来的二进制，检查单测覆盖不到的部分：两种 MCP 传输（无显示环境的 `--mcp` stdio，以及 `mcp-http`）、三种 AI 协议对着本地 mock 端点（各自请求头、路径、查询串与响应解析）、CLI，以及 Docker 镜像用的 `healthcheck`。不需要显示屏也不需要联网，两条 CI 流水线都会跑它。

单元测试覆盖：

- 热键字符串解析与非法输入
- 长截图重叠检测与拼接
- 标注光栅化与马赛克
- 背景图适配（cover / contain / stretch）与压暗计算
- 开机自启路径构造
- 7 种语言文案表完整性（漏翻即编译失败，测试兜底字段数量）

日志：

```powershell
$env:RUST_LOG = "pinsight=debug"
cargo run
```

MCP 模式日志固定写 stderr：

```powershell
.\target\release\pinsight.exe --mcp 2> mcp.log
```

更细的线程模型与坐标约定见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

---

## 两个仓库，一份源码

PinSight 有两个镜像：[cnb.cool/yiqiui/PinSight](https://cnb.cool/yiqiui/PinSight) 与
[github.com/yiqiui/PinSight](https://github.com/yiqiui/PinSight)，两边保持完全一致：
同一个 `main`、同一批标签。往任意一边提交，另一边一两分钟内自动跟上，不用推两次。
Release 不镜像，见下文。

各自的 CI 各跑各的，互不依赖：

| 位置 | 流水线 | 跑什么 |
| --- | --- | --- |
| GitHub | `.github/workflows/ci.yml` | `windows-latest`：fmt、clippy、test、release 构建 |
| GitHub | `.github/workflows/ci.yml`（`notify-cnb` job） | 提交后调 OPENAPI，让 CNB 立刻同步 |
| GitHub | `.github/workflows/release.yml` | 六个平台的安装包 → GitHub Release |
| CNB | `.cnb.yml`（`main` push / PR） | Linux **amd64 + arm64**：fmt、clippy `-D warnings`、test、release 构建 |
| CNB | `.cnb.yml`（`push` / `api_trigger_sync`） | 双向同步代码 |

同步的两个方向都在 CNB 的流水线里跑，由 `tools/sync_mirror.py` 驱动
（`--direction both` 一次跑完全部两步）：

- **代码**双向流动。谁在前面就以谁为准；两边都动过就做一次合并（绝不强推），
  因此反复执行只会收敛，不会来回覆盖。
- **标签**也双向流动，但 GitHub 上已有的同名标签只报告不改写。
- **Release 与构建产物不过去**。六平台安装包由 `release.yml` 在 GitHub 上构建并
  发布，那里是它们唯一存在的地方——同步不会下载或重传二进制，CNB 侧也不留
  Release。

### 唯一的一个凭据：`GITHUB_SYNC_TOKEN`

CNB 需要 GitHub 的写权限，所以令牌只放在 CNB 这一侧；GitHub 那边除了自己的
CI 和 Release 工作流，什么都不跑。

1. 建一个 **fine-grained PAT**，勾 `yiqiui/PinSight` 的 **Contents: read
   and write** 和 **Workflows: read and write**。Workflows 实际是必须的：同步要
   把 `.github/workflows/ci.yml` 的改动推过去，缺这项权限 GitHub 会拒收
   （`refusing to allow a Personal Access Token to create or update workflow
   ... without workflow scope`）。
2. 存到 CNB 的 **密钥仓库**（不要提交进本仓库）：

   ```yaml
   # cnb.cool/yiqiui/pinsight-secrets，main 分支，文件 github-sync.yml
   GITHUB_SYNC_TOKEN: github_pat_...
   allow_slugs: yiqiui/PinSight        # 只允许本仓库流水线读
   allow_branches: main                 # 只允许 main 分支读
   ```

   保持扁平、**每个 key 只写一次**。平台会在推 GitHub 那个 stage 的脚本开始前
   解析这个文件，重复的 key（多半是复制粘贴把 `allow_slugs:` 写了两遍）会让这个
   stage 直接报 `Failed to parse file: github-sync.yml / duplicated mapping key
   (4:1)`，日志里看不到任何同步内容。这条报错说的是密钥文件，不是流水线：改好
   文件就行，不需要改代码，下一次推送照常同步。

3. 没别的了。`.cnb.yml` 只在推 GitHub 的那一个 stage 里 `imports` 这个文件，令
   牌只会出现在需要它的那个任务的环境变量里。文件或令牌缺失时，这个 stage 会立
   刻失败并报 `GetResourceAccess: not found` 或 `GITHUB_SYNC_TOKEN is empty`；
   CI 任务和 GitHub → CNB 的拉取不受影响。

推送后不需要任何手工操作，也**没有任何定时任务**——两个方向都在提交那一刻触发：

- **提交到 CNB** → `.cnb.yml` 的 `main.push` 里就带着同步任务，直接跑。
- **提交到 GitHub** → `ci.yml` 的 `notify-cnb` job 在推送落地时调 CNB 的 OPENAPI
  （`POST /yiqiui/PinSight/-/build/start`，事件 `api_trigger_sync`），`.cnb.yml`
  为这个事件跑同一个同步任务。这一半需要第二个密钥 `CNB_TRIGGER_TOKEN`（CNB 个人
  访问令牌，权限 `repo-cnb-trigger:rw`），配在 GitHub 仓库的 Actions secrets 里。
  因为后面没有定时任务兜底，令牌没配或触发被拒时 `notify-cnb` 会直接报错，而不是
  悄悄跳过。

CNB 分支页的「双向同步」按钮（`.cnb/web_trigger.yml`）可以手动跑同一套同步，用于
某一边当时不可达、通知没发出去的情况。

---

## 贡献

欢迎 Issue 与 PR。提交前请：

1. 运行 `cargo fmt --all` 与 `cargo test`。
2. 说明复现步骤、Windows 版本、显示器缩放比例。
3. 涉及 UI 的改动请附截图或录屏。

详见 [CONTRIBUTING.md](CONTRIBUTING.md)。版本号规则见 [docs/VERSIONING.md](docs/VERSIONING.md)。

## License

[Apache-2.0](LICENSE) © 2026 PinSight contributors

## 致谢

- [egui / eframe](https://github.com/emilk/egui)
- [xcap](https://github.com/nashaofu/xcap)
- [tiny-skia](https://github.com/RazrFalcon/tiny-skia)
- [global-hotkey](https://github.com/tauri-apps/global-hotkey)
- [enigo](https://github.com/enigo-rs/enigo)
- [arboard](https://github.com/1Password/arboard)
- Snipaste 与 PixPin：证明了这个小工具值得被认真做
