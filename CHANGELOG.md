# Changelog

All notable changes to PinSight are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Selection capture hotkey / 选区截图快捷键**: New global shortcut `Ctrl+Shift+E` (also on the home page and in the tray) grabs what you already selected in the frontmost app — highlighted text, a cell range in a spreadsheet, or a selected image — without re-dragging a rectangle. Windows reads native UI Automation text ranges and selected table cells, macOS reads the Accessibility selected-text ranges, and both fall back to the focused control. It is read-only (no synthetic Ctrl+C, clipboard untouched) and falls back to a normal region capture when nothing is selected. Fully rebindable in Settings → Controls, localised in all 7 languages. / 新增全局快捷键 `Ctrl+Shift+E`（首页与托盘也有入口），直接截取当前应用里已选中的内容——高亮文字、电子表格的单元格区域、选中的图片——无需重新拖框。Windows 读取原生 UI Automation 文本范围与选中表格单元格，macOS 读取辅助功能选中文本范围，二者都会回退到聚焦控件。全程只读（不模拟 Ctrl+C、不碰剪贴板），没有选中内容时回退到普通区域截图。可在设置→控制中重录，7 种语言全部本地化。

## [0.15.0] - 2026-12-18

> **EN:** v0.15.0 is the UI-and-capability release: a calm new icon and a custom title bar, annotation layer management, three AI wire protocols (Claude / Gemini / OpenAI-compatible), headless MCP + Docker, native Linux packages, and a long tail of polish, security and sync fixes. Everything listed below shipped in this build.
>
> **中文:** v0.15.0 是界面与能力的大版本：全新图标与自绘标题栏、标注图层管理、三种 AI 协议（Claude / Gemini / OpenAI 兼容）、无头 MCP + Docker、Linux 原生安装包，以及大量细节、安全与同步修复。以下改动均已包含在此版本中。

### Added
- **Releases mirror one way, GitHub -> CNB / Release 单向镜像（GitHub→CNB）**: Code still syncs both ways, but Release objects and their platform packages now flow only from GitHub to CNB. GitHub's `release.yml` remains the single place a Release is produced; the CNB sync job copies its notes (中英文) and every asset into a CNB Release, and never pushes a Release back. / 代码仍双向同步，但 Release 及其产物只从 GitHub 单向同步到 CNB：GitHub 的 `release.yml` 仍是唯一生产 Release 的地方，CNB 同步任务把说明（中英文）和全部产物复制到 CNB Release，绝不反向推送。
- **Annotation layer management / 标注图层管理**: Each mark now has a layer with visibility, lock and stacking order. A new Layers panel lists all marks (newest first) with show/hide, lock, move up/down and delete; hidden marks are excluded from copy/save output, and layer state survives undo/redo. Pure `LayerStack` logic is covered by unit tests. / 每个标注现在都有图层（可见性、锁定、层级顺序）。新的图层面板按时间倒序列出所有标注，支持显示/隐藏、锁定、上下移动与删除；隐藏标注不进入复制/保存，图层状态可撤销/重做，并有纯逻辑单测覆盖。
- **Three AI wire protocols / 三种 AI 协议**: Claude, Gemini and everything OpenAI-compatible. The vision client dispatches on provider — `openai` (OpenAI, DeepSeek, Grok, OpenRouter, Qwen-VL, GLM-4V, Kimi, SiliconFlow, Ollama/LM Studio), `anthropic` (`POST {base}/messages`), `google` (`generateContent`) — each with its own request/response parser. The provider dropdown, a separate protocol row, `pinsight ai --provider` and the MCP `ai_analyze` `provider`/`model` arguments all drive it; tests pin each protocol's wire shape. / 新增 Claude、Gemini 与所有 OpenAI 兼容协议。视觉客户端按 provider 分发：openai（OpenAI、DeepSeek、Grok、OpenRouter、Qwen-VL、GLM-4V、Kimi、SiliconFlow、Ollama/LM Studio）、anthropic（`POST {base}/messages`）、google（`generateContent`），各有独立请求与响应解析。设置页 provider 下拉、独立协议行、CLI 与 MCP 参数均可指定；测试锁定每种协议的报文格式。
- **AI answer panel improvements / AI 回答面板增强**: The panel now names the model that answered, echoes the instruction, and accepts a follow-up question on the same crop without closing (Enter submits while the field is focused). / 面板显示实际回答的模型名、回显提问指令，并支持在同一截图上追问而不关闭（输入框聚焦时回车提交）。
- **Global hotkey `Ctrl+Shift+I` / 全局热键**: Ask the model about the last capture without opening the window first; unconfigured it explains why and opens Settings → AI. Also in the tray menu. / 无需先打开窗口即可让模型解读最近一次截图；未配置时说明原因并打开设置→AI，同时加入托盘菜单。
- **Headless MCP + Docker image / 无头 MCP 与 Docker 镜像**: `pinsight --mcp` now runs the stdio server headless (no window/event loop); `--mcp --with-gui` keeps the old behaviour. A Docker image ships `mcp-http` + Tesseract (英/中/日) for `ocr_image`, `ai_analyze` and `long_screenshot`; UI-backed tools fail fast with a "needs the window" message. / `pinsight --mcp` 现在无头运行 stdio 服务（无窗口、无事件循环），`--mcp --with-gui` 保留旧行为。Docker 镜像提供 `mcp-http` + Tesseract（英/中/日），支持 OCR、AI 分析与长截图；依赖窗口的工具会立即提示"需要窗口"。
- **Native Linux packages / Linux 原生安装包**: The release workflow now builds `.deb` (amd64 + arm64) and AppImage (x86_64 + aarch64) alongside the archives, with `.desktop` launcher and icon. / 发布工作流在压缩包之外新增 `.deb`（amd64 + arm64）与 AppImage（x86_64 + aarch64），含 `.desktop` 启动项与图标。
- **Custom title bar + start fullscreen / 自绘标题栏与启动全屏**: A calm, theme-matching title bar (drag-move, double-click fullscreen, resize grips) replaces the OS caption, on by default and toggleable in Settings → Appearance; "Start fullscreen" opens without the desktop frame. / 与主题匹配的自绘标题栏（拖动、双击全屏、缩放手柄）取代系统标题栏，默认开启、可在设置→外观关闭；"启动全屏"可无边框启动。
- **Gallery: clear all + arrow keys / 图库清空与方向键导航**: "Clear all" empties the gallery with a two-step confirm and moves files to trash with a 10-second Undo; arrow keys move the focus ring (column count follows window width) and Enter opens the capture. / "清空" 两步确认后将文件移入回收站并提供 10 秒撤销；方向键移动焦点框，回车打开截图。
- **Home workbench / 首页工作台**: A "Recent captures" strip (up to three) above the tool grid, a status band that shows only anomalies (MCP off / AI not connected / upload off) each one click from the fix, and an AI tab that explains purpose/privacy/cost before configuration. / 工具网格上方新增"最近截图"条（最多三张）；状态条只显示异常（MCP 关闭 / AI 未连接 / 上传关闭）并可一键跳转修复；AI 页在配置前先说明用途、隐私与费用。
- **Liquid-glass appearance / 液态玻璃外观**: Translucent surfaces, hairline highlights and softer transitions in the macOS/iOS visual language, on top of the 6 accents + dark/light. Off by default; old configs load unchanged. / 半透明表面、发丝高光与更柔和的过渡，叠加在原有 6 种强调色与明暗主题之上；默认关闭，旧配置加载不变。
- **Process-level smoke test / 进程级冒烟测试**: `tools/smoke_test.py` runs the built binary and checks both MCP transports, the three AI protocols against a local mock, the CLI and the Docker healthcheck — no display or network needed, so both CI pipelines run it. / 该脚本运行构建产物，校验两种 MCP 传输、三种 AI 协议（本地 mock）、CLI 与 Docker 健康检查，无需显示服务与网络，两条 CI 流水线均执行。
- **CNB-hosted CI + push-triggered sync / CNB CI 与提交触发同步**: `.cnb.yml` runs the same fmt/clippy/test/build checks on Linux amd64+arm64 for `main` pushes and PRs; sync is now push-triggered only (GitHub `notify-cnb` calls CNB `api_trigger_sync` at push time, no crontab), with secret-file and token errors failing loudly. / CNB 对 main 推送与 PR 运行同样的检查（amd64+arm64）；同步改为纯提交触发（GitHub push 时调用 CNB `api_trigger_sync`，无定时任务），密钥文件或令牌出错会明确失败。
- **Versioning policy / 版本规则**: `docs/VERSIONING.md` defines the SemVer + Keep-a-Changelog bump rules and release checklist aligned with `release.yml`. / 新增 `docs/VERSIONING.md`，定义语义化版本与变更日志的升级规则及与 `release.yml` 对齐的发版清单。

### Changed
- **Idle memory optimisations / 空闲内存优化**: Embedded UI font faces are now memory-mapped instead of copied into the process heap, and Windows trims the working set twice shortly after startup (then every 45 s) so lazily faulted-in GPU-driver pages are returned; both READMEs now explain what the ~140 MB idle RSS is (mostly shared GL-driver/font pages, not private memory), and the Chinese comparison rates feature completeness ★★★★★ to match the shipped table. / 内嵌 UI 字体改为内存映射而非复制到堆，Windows 在启动后不久（随后每 45 秒）再次修剪工作集以归还惰性载入的 GPU 驱动页面；两份 README 说明 ~140MB 空闲内存主要是共享的 GL 驱动/字体页而非私有内存，中文对比表功能完整度也改为 ★★★★★ 与已交付特性一致。
- **New icon and visual identity / 全新图标与视觉标识**: Replaced the terracotta viewfinder with a warm-cream "capture lens" mark — charcoal brackets, terracotta lens, pin stem — regenerated across `icon.png`/`icon.ico`/`tray.ico`, the demo page and README; demo GIF regenerated from the live build. / 以暖白"取景镜头"取代陶土色取景框（炭黑取景括号、陶土镜头、图钉杆），同步重制图标、演示页与 README，并用实机构建重制演示 GIF。
- **READMEs rewritten concise / README 重写精简**: Both READMEs trimmed from ~985 to ~100 lines — intro, one screenshot, short demo, feature table, competitor comparison (size / idle RAM / CPU / coverage / open source), honest limitations and dev commands. / 中英文 README 从约 985 行精简到约 100 行：简介、截图、演示、特性表、竞品对比（体积/空闲内存/CPU/功能覆盖/开源）、如实说明的限制与开发命令。
- **One Action Bar definition / 统一操作栏定义**: Home and overlay share one `ActionSpec` (Copy → Save → Pin → OCR → Translate → Ask AI → Upload → More); AI action renamed to "Ask AI" with a brand-native glyph; dimmed pills now link to the settings tab that fixes them; running-job cards are result-oriented. / 首页与浮层共用一份 `ActionSpec`（复制→保存→贴图→OCR→翻译→Ask AI→上传→更多）；AI 动作改名 "Ask AI" 并使用品牌图标；灰掉的按钮点击直达可修复它的设置页；运行任务卡片改为结果导向。
- **Settings and gallery polish / 设置页与图库细节**: Two-section settings navigation, nine evenly-spaced tabs that scale to fit, per-tab scroll areas (no clipped headers), "Copy config" caption, and a card-styled GIF editor. / 设置页改为两段式导航，九个标签均分宽度并自适应缩放，每个标签独立滚动区（不再裁切标题），"复制配置" 增加说明，GIF 编辑器改为统一卡片风格。
- **MCP screenshots no longer include your pinboard / MCP 截图不再包含贴图**: Headless captures temporarily hide visible pins and restore their exact visibility afterwards, so AI clients see only screen content. / 无头截图会临时隐藏可见贴图并在之后精确恢复，AI 客户端只看到屏幕内容。

### Fixed
- **`--mcp` needed a display server / 无头启动**: It used to start the whole GUI and hang on `initialize` on headless machines; it now runs stdio headless. / 过去会启动整个 GUI 并在无显示环境卡在 `initialize`；现在无头运行 stdio。
- **Recording a hotkey was swallowed by the global hotkey / 录制热键被全局热键吞掉**: Global bindings are released while the recorder is open and restored on close; the placeholder label is now short. / 录制时暂时释放全局绑定，关闭后恢复；提示文案改为简短标签。
- **MCP switch could stay "on" after being turned off / MCP 开关状态不一致**: Header pill and About now follow the config toggle as the single source of truth; disabling stdio signals the reader loop so no restart is needed. / 页头与关于页以配置开关为唯一来源；关闭 stdio 会通知读取循环，无需重启即可生效。
- **Liquid-glass toggle was a no-op / 液态玻璃开关无效**: A pre-blended glass palette now tints every hand-painted surface in light and dark themes with WCAG AA text contrast preserved. / 预混合玻璃配色现在作用于所有自绘表面（明暗主题），并保持文字对比度达 WCAG AA。
- **Settings tabs and navigation glitches / 设置页签与导航问题**: Tabs were crammed left, wrapped/clipped at 16 pt and shared one scroll position; each tab now owns its scroll area and the strip fits the full rail. / 标签曾挤在左侧、16pt 时换行裁切且共用滚动位置；现在每个标签独立滚动，标签条占满整栏。
- **History first click / GIF labels / gallery search / 首次点击与标签重叠**: Nav buttons key on the entry id so press/release belong to the same widget; the duplicate "GIF file" row label is gone; gallery search and appearance hint share one width calculation. / 导航按钮改用条目 id，按下与释放属于同一控件；去掉重复的 "GIF file" 行标签；图库搜索框与外观提示共用宽度计算，不再重叠。
- **Windows smoke test found no binary / Windows 冒烟测试找不到程序**: `tools/smoke_test.py` looked for `target/release/pinsight`, but Windows builds produce `pinsight.exe`; it now resolves the binary per platform. / 脚本过去只找 `target/release/pinsight`，而 Windows 产物是 `pinsight.exe`；现在按平台解析二进制名。
- **Sync pushes touching a workflow file were rejected / 推送工作流文件被拒**: GitHub refuses a PAT push with `.github/workflows/*` unless the token has `workflow` scope; the README now asks for Workflows: read and write and the error prints that hint. / GitHub 拒绝无 `workflow` 权限的 PAT 推送工作流文件；README 已要求 Workflows 读写权限，报错也会给出提示。
- **Linux `clippy -D warnings` failed / Linux clippy 警告**: Windows-only helpers looked dead on other targets; they are now gated with `cfg_attr` with no behaviour change. / 仅 Windows 使用的辅助函数在其他平台被视为死代码；现已用 `cfg_attr` 门控，行为不变。
- **`initialize` protocol version / 协议版本响应**: Now answers with the version it speaks when the client omits `protocolVersion`, instead of echoing a hardcoded default. / 客户端未带 `protocolVersion` 时返回实际支持的版本，不再回显硬编码默认值。

### Security
- **MCP HTTP requires a bearer token and rejects foreign `Host`s / MCP HTTP 需令牌并校验 Host**: `POST /mcp` needs `Authorization: Bearer <token>` (256-bit OS CSPRNG token shown by `pinsight mcp-http` and in Settings → AI), the `Host` must be loopback, CORS headers are gone, concurrency capped at 8, `/health` stays open for Docker. / 每个 `POST /mcp` 都需要令牌（256 位系统随机，命令行与设置→AI 显示），`Host` 必须为回环地址，移除 CORS 头，并发上限 8，`/health` 保留给 Docker 健康检查。
- **`&'static mut PinCtx` reentrancy / 重入防护**: A thread-local guard makes `ctx_from()` return `None` while the modal menu pumps messages, removing a potential double-`&mut` alias / UB. / 线程局部守卫在模态菜单消息循环期间让 `ctx_from()` 返回 `None`，消除潜在双重 `&mut` 别名/未定义行为。
- **Secrets and updates hardened / 密钥与更新加固**: config + backup chmod 0600 on Unix; proxy password no longer in URLs; remote plaintext `http://` AI endpoints refused; batch paths sanitized and archive entries checked for `..`/absolute paths. / Unix 下配置与备份设为 0600；代理密码不再进入 URL；拒绝明文 `http://` 远程 AI 端点；批处理路径净化，解压前检查 `..`/绝对路径。

### Performance
- **Gallery thumbnails bounded / 图库缩略图上限**: Capped at 256 GPU textures with LRU eviction; hidden-window background polling slowed from 100 ms to 250 ms (real events still wake instantly). / 缩略图 GPU 纹理上限 256 并 LRU 淘汰；隐藏窗口后台轮询从 100ms 降到 250ms（真实事件仍即时唤醒）。

## [Unreleased]

## [0.1.4] - 2026-12-16

### Added

- **Deleting a capture is now undoable.** Both "delete selected" and the
  per-capture delete move the files into `data_dir/trash` and the toast gains an
  **Undo** button, held on screen for 10 s (the length Gmail gives its undo bar,
  because 2.5 s is long enough to read "1 deleted" and far too short to react).
  The toast reports how many files came back; a file whose original folder is
  gone is restored into a recreated one, and a name clash gets a `-1`/`-2`
  suffix rather than overwriting an older file. Trashed entries older than a
  week are pruned at startup — it is a safety net, not a second gallery
  (`src/trash.rs`, 5 unit tests).
- **The history grid is grouped by day** (Today / Yesterday / This week / This
  month / Earlier) instead of one flat reverse-chronological wall, so the
  boundary between yesterday and last month is visible. Headers only appear
  when there is more than one bucket.
- **Clicking a gallery thumbnail opens it in the editor.** It used to pin, which
  is not what clicking a picture does in any photo library and left the editor —
  what the README promises — reachable only through the context menu. Pin and
  delete moved to hover-only buttons in the tile's top-right corner, and a hover
  tooltip now names the file and says how long ago it was taken.
- **Hover-to-delete and hover-to-pin on gallery tiles** keep both actions one
  click away without putting two more buttons on every thumbnail at rest.
- **Window shortcuts.** The app had only *global* hotkeys: nothing was bound to
  its own window, so changing page meant reaching for the mouse. `Ctrl+1…5`
  (Cmd on macOS) switch Capture / History / Pins / GIF / Settings and `Ctrl+F`
  jumps to the gallery with the caret in the search box. They are what every
  tabbed app binds, they keep working with the caret in a text field, and they
  are ignored while a modal owns the screen. Listed under Settings → Controls →
  In-app shortcuts and in each nav entry's tooltip, because a shortcut nobody
  can find does not exist.
- **Drop an image file on the window** and it opens in the editor. The OS was
  already handing us the path; nothing ever looked at it. Non-images are
  rejected with the reason instead of being swallowed silently.
- **The main window remembers its size.** It always reopened at 900×660, which
  is cramped for a gallery of 168 px thumbnails. The inner size is sampled each
  frame and written on exit (`ui_prefs.window_size`); restore clamps into
  720×520 … 3840×2400, and a missing / zero / NaN value falls back to the
  default instead of producing an unusable window.
- **Empty states have a primary action.** An empty gallery was a single grey
  sentence; it is now the same card shape as the empty Pins page — what the page
  is for, plus the button that fills it. "No captures match the search" gained a
  "Clear search" button, so a typo is one click from recovery instead of a
  manual backspace.
- **Relative ages now go to days.** The gallery tooltip reads ages for a folder
  that can hold months of captures; anything past 24 h used to render as e.g.
  "1080 h ago" (`ago_days` added to all 7 languages).

### Changed

- **The last-capture card's two hardcoded English controls are now localised**:
  the bare `path` button became a copy-path icon button with a tooltip, and the
  `×` became a labelled dismiss button. Both were untranslatable glyphs in every
  language.
- **The status-bar toast lifetime depends on what it offers**: 2.5 s for a plain
  confirmation, 8 s for an error, 10 s when it carries an Undo.

- **AI-era home (M1): capture → understand → act.** The home page now opens on a
  single hero action ("capture a region", with its shortcut) instead of seven
  equal tiles; the six secondary actions are grouped into "Start" and "Tools".
  The last capture carries a shared Action Bar (copy / save / pin / edit / OCR /
  translate / upload / open folder) whose actions keep the same label, icon and
  position as the capture overlay's toolbar. A dismissible 3-step first-run card
  replaces the grey empty-state line, which now also offers a clickable start
  button. Hotkey-registration failures moved from the 26 px status bar to a
  card above the fold that links straight to the Controls tab.
- **Disabled actions explain themselves.** OCR, Translate and Upload render
  dimmed with a tooltip saying why (no OCR engine / no translate key / upload is
  off) instead of failing after the click. On the home Action Bar, OCR and
  Translate open the editor with the scan already running (`request_ocr` /
  `request_translate`), and the overlay's Translate pill runs OCR first when
  there is no text yet — so either way it is one click, not two.
  `ocr::available()` probes the engine once (Tesseract on Linux, the OS engine
  elsewhere) and `TranslatePrefs::is_configured()` answers the same question for
  translation.
- **Linux system tray no longer crashes the app on first frame.** `tray-icon`
  builds its menu through GTK, which panics with "GTK has not been initialized"
  when nothing called `gtk::init()`; eframe/winit never does. The Linux build now
  initialises GTK once before installing the tray (and runs tray-less instead of
  crashing if that fails).
- **Font-size scaling is real.** Labels that hard-coded 10–13 px (85 in
  `app.rs`, plus `overlay.rs`, `hud.rs`, `picker.rs` and the overlay's
  `pill_button`) now scale with the 8–16 pt setting through `ui::scaled`. Tile
  and hero heights, icon buttons and the overlay toolbar width derive from the
  font size instead of fixed pixels, so 16 pt no longer overflows.
- **Accessibility groundwork.** The custom-drawn controls (tiles, hero card,
  action pills, link buttons, icon buttons, nav buttons, tabs, segmented
  control, swatches) publish `WidgetInfo` and draw a focus ring for keyboard
  navigation; the overlay's colour swatches went from an 18 px to a 24 px hit
  target. Full screen-reader coverage is not claimed (eframe is built without
  accesskit here).
- **Contrast is testable.** `theme::contrast_ratio` / `relative_luminance` /
  `flatten` implement WCAG 2.x; light-theme accents, status colours and weak text
  now clear AA (4.5:1) on cards, background and the soft accent tint (Emerald,
  Cyan, Rose, success, warn and danger were between 3.3:1 and 4.2:1). A custom
  accent is darkened until it clears AA and `on_accent` picks black or white by
  contrast ratio. Tests assert all of it, and a custom-accent case pins the guard.
- **Toasts are tiered**: success 2.5 s, error 8 s, each with a glyph as well as a
  colour, and both can be dismissed.
- **Tile heights and hero heights are pure functions** (`action_tile_height_for`
  / `hero_action_height_for`) with tests at 8/9/16 pt.
- **Glyph coverage is guarded**: a unit test reads the i18n table and asserts
  every character exists in the embedded UI font subsets, so a missing glyph
  fails the build instead of rendering as tofu. `tools/subset_ui_font.py` can now
  build the Korean subset from Noto Sans CJK on Linux and always routes Hangul to
  the Korean face.
- **AI analysis.** A capture can now be handed to a vision model, and the answer
  comes back in the app. `src/ai.rs` is a dependency-free client for **any**
  OpenAI-compatible `/chat/completions` endpoint (OpenAI, OpenRouter, Qwen-VL,
  GLM-4V, or a local Ollama / LM Studio server); loopback endpoints need no API
  key, the image is scaled to a bounded longest side before upload (PNG, JPEG
  fallback when oversized) and locally recognised OCR text can ride along as
  context. It is reachable from four places: the overlay toolbar's `AI` pill
  (with a result panel: answer, copy, ask again), the home page's shared Action
  Bar (one click opens the editor already analysing), `pinsight ai <image>`, and
  the MCP tool `ai_analyze`. Off by default, and every blocked state explains
  itself on hover instead of failing after the click.
- **Settings → AI.** A new tab beside Updates: enable switch, provider presets,
  base URL, API key, model, instruction, answer length, image longest side,
  timeout, include-OCR, and a **Test connection** button that sends one throwaway
  image so a wrong key or URL is caught before the first capture.
- **MCP grows up.** `mcp_enabled` is no longer a reserved field: switching it on
  starts the stdio server together with the GUI, so a client's `command` needs no
  `args` (and `--mcp` keeps working). A second transport serves the same tools
  over HTTP on `127.0.0.1` (`POST /mcp`, `GET /health`, batches supported,
  toggleable at runtime from the settings page — no restart) for clients that
  cannot spawn a child process; `pinsight mcp-http` runs it windowless. Both
  transports share one message handler and one request counter, so the tool list
  cannot diverge. The windowless server fails UI-backed tools immediately with a
  clear message while `ocr_image` / `ai_analyze` / `long_screenshot` keep working.
  A repaint hook wakes the idle GUI as soon as a request arrives, so an MCP call
  is no longer stuck waiting for an unrelated repaint.
- **New CLI subcommands**: `pinsight ai <image>` and `pinsight mcp-http`.

### Changed

- **Task-oriented copy across 7 languages**: tagline is now "capture · understand
  · act"; tile descriptions name the outcome instead of the mechanism; the last
  capture's age reads "3 min ago" instead of "180s".
- **Names line up with pages**: the settings tab that showed version/MCP/displays
  is "About" (it was "Status"), and every rail entry now carries the full page
  title as its tooltip so the short rail caption can never drift from the
  heading it opens.
- **`config.example.json`** gained `ui_prefs` (117 → 118 fields); README says 118.

- **Feature-completeness pass: eight capability gaps closed.** From the
  workflow-level audit (see `docs/AUDIT_2026-11-17.md` §5):
  - **Active pins survive a restart.** On a real exit the on-screen pins are
    snapshotted as PNGs plus a manifest in `<save_dir>/pins_restore/` and
    restored at their positions on the next launch (toggle in Settings).
  - **Re-annotate a saved capture.** Gallery tiles gained "Edit / annotate",
    loading the image straight back into the capture editor with the whole
    image preselected.
  - **System tray on macOS and Linux** via the cross-platform `tray-icon`
    crate (previously the tray was Windows-only; the app had to quit when the
    window closed). Same menu, commands and mpsc relay on all platforms.
  - **Colour-picker value copy** — Copy HEX / Copy RGB buttons in the dialog.
  - **`ocr_image` MCP tool** — recognize text from a path or base64 image.
  - **Pins snap to monitor edges** while dragging (multi-monitor aware).
  - **Save with a target size** — `SaveOptions.max_kb` lowers JPEG quality and,
    if needed, dimensions until the file fits; Settings slider and CLI
    `--max-kb`.
  - **Gallery batch upload / rename** for selected captures.
- **Horizontal long capture.** Settings → Capture → Direction now offers
  Vertical (default) and Horizontal. Horizontal mode rotates each grabbed frame
  90° before feeding the existing hardened vertical stitcher, then rotates the
  result back — so overlap alignment, sticky-edge stripping and footer handling
  are reused unchanged. Auto mode posts `WM_MOUSEHWHEEL` / `Axis::Horizontal`;
  manual mode works by scrolling sideways yourself. Note: some apps map a bare
  horizontal wheel to zoom — use manual mode there.

### Fixed

- **Global hotkeys work while the window is hidden/minimized (issue #1).**
  Hotkey presses are now captured on the handler thread and wake the egui
  loop, and the app drains them from the hidden-window `logic()` pass by
  restoring a normal `ui()` frame (instead of the broken
  `RequestPaintWhileHidden` path that has no winit event-loop context on
  Windows). A minimized hotkey no longer sits in the channel until the window
  is restored.
- **Pinned-image wheel zoom repaints and middle-click respects gestures
  (issue #1).** Layered pins now repaint through `UpdateLayeredWindow` after
  zoom/reset/thumbnail changes, and middle-click dispatches the configured
  gesture (default Reset) instead of being hard-coded to Close.
- **Watermarks and text annotations no longer vanish on a box without Arial /
  Segoe UI / DejaVu / Tahoma.** The text rasteriser only looked for those four
  file names; when none of them was installed `resolve_path()` returned `None`
  and the watermark was stamped with *no text on it* — silently, because a
  missing face is not an error. The fallback list now also covers Liberation,
  FreeSans, Noto Sans and WenQuanYi, the compiled-in UI subset closes the chain
  as an absolute last resort, and the rasteriser now carries a *chain* of faces
  instead of one: a Latin-only system face no longer turns a Chinese watermark
  into tofu.
- **CLI no longer aborts on hostile input.** `--region` width/height are now
  clamped to 16384 px (a huge value used to make the allocator abort under
  `panic=abort`), and `--filter blur:` / `rotate:` reject non-finite or
  subnormal numbers that crashed image's blur or blanked rotated images.
- **Pin dragging is robust to lost mouse-up and zooming.** A modal right-click
  menu that swallowed `WM_LBUTTONUP` no longer leaves the pin stuck to the
  cursor; zooming mid-drag no longer snaps the window back to a stale position.
- **Cancelling an automation no longer lets an in-flight tick keep saving /
  uploading.** A cancel flag is now checked before each workflow step, and a
  command batch stops immediately after Quit/Restart.
- **GDI DC leak on DIBSection failure** and **tray lock held across a blocking
  shell call** (which could freeze tray interaction when explorer stalled) fixed.
- **Double-click on a pin now works.** The pin window lacked `CS_DBLCLKS` and
  its left-button press entered a modal caption drag that swallowed the second
  click, so `WM_LBUTTONDBLCLK` never fired — voice-note playback and configured
  double-click gestures were dead. Dragging is now tracked manually past a 4px
  threshold, leaving double-click messages free to arrive.
- **A batch of tray commands can no longer stack a capture over a window opened
  by an earlier command in the same batch** (e.g. ShowSettings followed by
  CaptureArea). egui focus only updates next frame, so the guard now tracks
  window-opening commands explicitly instead of re-reading stale focus.

- **Stale single-instance lock no longer blocks startup on macOS/Linux.**
  `kill(pid, 0)` returns `-1` for both "process gone" (ESRCH) and "process
  exists but owned by another user" (EPERM); treating every `-1` as alive made
  a lock left by a crashed instance permanent, so the app could never restart.
  The liveness probe now distinguishes the two by errno.
- **Non-UTF-8 config files are preserved instead of silently discarded.**
  `read_to_string` failing with `InvalidData` used to fall back to defaults
  without moving the bad file aside, so the next save destroyed all settings.
  It is now handled like invalid JSON (backed up to `*.corrupt-<ts>`).
- **`--delay inf` / huge values no longer crash the CLI.** `Duration::from_secs_f32`
  panicked on non-finite/out-of-range values (abort in release builds); the
  argument is now validated to a finite 0–86400 seconds with a clear error.
- **Run-at-startup works with spaces and special characters in the path.**
  Linux `.desktop` `Exec=` is now single-quote escaped and macOS LaunchAgent
  plist paths are XML-escaped. Also removed a duplicate `executable()` that
  broke compilation on non-Windows/macOS/Linux targets.
- **"Always on top" on pins actually toggles now.** The menu command passed
  `SWP_NOZORDER` together with `HWND_TOPMOST`, which Win32 silently ignores;
  the flag is removed (and `SWP_NOSIZE` added so the zero cx/cy can't shrink the pin).
- **Clipboard `CF_HDROP` no longer leaks HGLOBAL / locks the clipboard.** All
  `GlobalLock`/`OpenClipboard`/`EmptyClipboard` failure paths now free the handle
  and close the clipboard; previously other apps could be locked out.
- **Large captures no longer abort on an allocation failure.** `Pixmap::new`
  returning `None` no longer panics in the annotation rasteriser.
- **Tray menu and tooltip stay in sync.** The Pins submenu now keys on the actual
  pin id set (closing #5 and adding #8 previously left a stale `FocusPin(5)`
  row); switching language now refreshes the hover tooltip too.
- **Editing OCR text invalidates the stale translation** shown below it, and
  disabling automation mid-tick no longer pops a completion toast for a cancelled run.
- **Light theme accent buttons are readable again.** `on_accent` computed text
  brightness from the dark-theme colour while the light theme paints a darker
  fill, leaving 5 of 6 accents dark-on-dark; brightness is now computed from the
  actual light fill.

### Changed

- **New app icon: a paper-cut praying mantis holding a screenshot selection.**
  The previous viewfinder-and-pin glyph is replaced by a cut-paper mantis
  framing a dashed selection (camera pendant, viewfinder brackets) on an
  off-white plate. `icon.ico` sizes ≤ 32 px and `tray.ico` use a solid
  silhouette variant so the shape stays readable at tray scale; the White tray
  style now auto-detects plate polarity (the glyph inverts for the light
  plate), and the macOS/Linux tray fallback uses the real artwork instead of a
  procedural square. Regenerate with `python scripts/make_pinsight_icon.py`.

### Docs

- **READMEs fully re-synced with shipped features (both languages).** Added the
  missing global hotkeys (`Ctrl+Shift+K` picker, `Ctrl+Shift+J` control-level
  capture), overlay tools (`L` line, `G` measure, `F` freeform lasso), a
  Control-level capture row, and the new modules in the repository tree.
- **`config.example.json` regenerated from the real serde defaults** (51 → 117
  fields — it had fallen behind by two feature waves). The README config
  section now shows a short excerpt and links to the full file, plus bullets
  for `save_max_kb`, `long_capture_horizontal`, `upload`, `automation`,
  `translate` and `app_keys`. A unit test pins key values.
- **Executable sizes refreshed**: 10.3 MB → 11.6 MB, UPX 3.8 MB → 4.5 MB.
- **`.gitattributes` hides build helpers from the GitHub language bar**
  (`scripts/*.ps1`, `scripts|tools/*.py`, `packaging/*.iss|isl`), so the
  homepage shows the Rust share instead of PowerShell / Python / Inno Setup.

## [0.1.3] - 2026-11-11

### Added

- **Bilingual Windows installer that follows the system language.** The
  Simplified Chinese translation (`ChineseSimplified.isl`) now ships in the repo
  at `packaging/windows/Languages/`, so the Inno Setup installer is built
  bilingual (English + 简体中文) on both local machines and the CI runner.
  Inno Setup auto-selects the language matching the OS UI locale at startup
  (`ShowLanguageDialog=auto`): a zh-CN machine installs in Chinese and an en-US
  machine in English, with no manual pick unless the match is ambiguous.
  (Previously the installer was English-only because the translation was not
  bundled with the build environment.)
- **Image adjustments in the capture editor.** A new toolbar panel adds nine
  pixel-level operations: rotate 90° CW/CCW, rotate 180°, flip horizontally /
  vertically, grayscale, invert, Gaussian blur and emboss; the CLI additionally
  accepts `blur:<sigma>` and `rotate:<degrees>`. Filters change the image itself,
  so they are fully undoable/redoable together with annotations — the history
  now snapshots the bitmap as well as the annotation list. Grayscale and emboss
  preserve the alpha channel. Usable headlessly via `pinsight shot --filter
  <code>` (repeatable, applied in order) and `--list-filters`.
- **Capture automation: schedules, change detection and post-capture workflows.**
  Settings → Capture → Automation adds interval or daily-time capture, a
  monitor that samples a chosen region and captures only when the pixels change
  (with an adjustable threshold and poll cadence), and a configurable workflow
  chain that runs after every capture: `save`, `save:<format>` (JPEG / WebP /
  BMP / TIFF / GIF), `copy_image`, `upload`, `copy_link` (which implies an
  upload) and `notify`. Every step is isolated — one failure does not abort the
  rest — and a `max captures` cap prevents runaway loops. Captures run on a
  worker thread and respect the same "busy / UI open" guards as manual shots.
  The same plan is available headlessly via `pinsight shot --workflow <codes>`
  and `--list-workflow`.
- **One-click upload host presets.** Settings → Output → Upload now offers
  Imgur, SM.MS, Chevereto, S3/R2 (presigned PUT), WebDAV PUT and a generic
  multipart webhook; each fills the URL, method, form field, headers and JSON
  response path for you, leaving only an API key and/or endpoint to fill in.
  `Custom` keeps the free-form HTTP editors. Missing required fields produce a
  clear error before any network request, optional blank credentials are not
  sent, and presigned-PUT/WebDAV links are derived from the request URL (with
  signatures and embedded Basic credentials stripped) because those servers
  reply with an empty body. FTP and SigV4 request signing are intentionally
  **not** included — they need protocols/dependencies the HTTP transport does
  not have; use a presigned URL instead.
- **Window-shadow capture modes.** Settings → Output → Window shadow and
  `pinsight shot --window-shadow <off|system|synthetic>` add three ways to
  capture a whole window: `off` (the previous WGC grab), `system` (read the DWM
  extended frame bounds, expand the rectangle by the real shadow gap plus an
  adjustable margin, then grab that screen region) and `synthetic` (round the
  window's corners and cast a soft shadow onto a transparent canvas). System
  mode deliberately grabs from the screen, so the wallpaper and any overlapping
  window become part of the picture — bring the target window to the front
  first. The DWM insets are scaled into physical pixels so this stays correct
  in the headless CLI, which is DPI-unaware because winit never starts there.
- **Pin tiling and grid alignment.** The tray's "Pins" submenu now offers
  "Arrange pins (grid)" — which tiles every open pin into a non-overlapping grid
  sized to the largest pin and centred inside each cell — and "Align to grid",
  which rounds each pin's position to the snap grid. The grid step is configurable
  in Settings → Pins → Display (default 16 px; 1 disables rounding). The layout
  maths lives in a pure, unit-tested `pin_layout` module and `Pin::move_to` keeps
  the stored coordinates in sync so a restored pin returns to its slot.
- **Voice-note pins with click-to-play.** The tray "Record voice note" action
  now captures the default microphone to a WAV (via ffmpeg), renders a 340×120
  thumbnail card with a play button and a waveform drawn from the audio, and
  pins it with the recording attached. A voice pin plays back through the OS
  default player on **double-click** or via its right-click **"Play voice note"**
  menu item (`PinEvent::Play`). The thumbnail is produced by a pure, unit-tested
  WAV-PCM parser (`voice::parse_pcm`) so the waveform is correct for 8/16/24/32-bit
  mono/stereo files; a plain accent card is used as a fallback when the audio
  cannot be parsed. In-app decoding stays out of scope on purpose.
- **Cursor effects for captures and recordings.** Settings → Capture → Cursor
  effects adds a highlight ring around the live cursor and an expanding ripple on
  every mouse click, burned into screenshots and screen recordings (the existing
  webcam picture-in-picture is unaffected). Colours and ring radius are
  configurable; clicks are detected by polling `GetAsyncKeyState` so the ripple
  works from the recorder worker thread, which has no message pump for a
  low-level mouse hook. The ring/ripple geometry lives in a pure, unit-tested
  `effects` module.
- **Control-level smart capture ("capture the control at the cursor"), cross-platform.**
  A new action snaps the UI control under the cursor instead of a hand-drawn
  region, using each platform's own detection engine: **Windows** hits the point
  with UI Automation first (resolving buttons, inputs, list rows and tabs in
  modern UWP/WinUI/Electron apps whose controls are not real window handles),
  then falls back to a Win32 hit-test for legacy widgets; **macOS** uses the
  Accessibility API (`AXUIElementCopyElementAtPosition`, hand-written FFI with no
  new dependencies) and silently degrades to the window level when the user has
  not granted Accessibility permission; **Linux under X11 or XWayland** walks the
  X11 window tree (`x11rb`, pure Rust, no system libraries) and takes the deepest
  mapped window under the point. The resolved rectangle is grabbed from the
  desktop and opened straight in the annotation editor, so you can crop-tighten,
  mark up and copy/pin/save it like any other capture. A "control capture level"
  setting (Control / Container / Window) chooses how much of the surrounding UI
  is included — Window uses the exact Win32 root-window hit-test on Windows and
  the cross-platform window list elsewhere. Every non-Windows level also falls
  back to the smallest window containing the cursor, so the action still produces
  a sensible capture when the platform engine cannot resolve a widget. Known
  ceilings, stated honestly: modern GTK/Qt widgets are not X11 windows, so on
  Linux they resolve to their nearest mapped ancestor (a true widget-level hit
  would need an AT-SPI/D-Bus bridge); native Wayland exposes no window geometry
  to clients, so there the action degrades to the window-list fallback or reports
  "no control found"; macOS widget-level detection requires the user to grant
  Accessibility permission first. Windows runs the detection on a throwaway MTA
  worker (UIA is a classic COM API that must not block the STA GUI thread)
  bounded by an 800 ms timeout so a hung provider can never freeze the action.
  Reachable from the Capture page, the tray menu and a configurable hotkey
  (default `Ctrl+Shift+J`). The engine lives in a pure, unit-tested `snap`
  module; only the Windows and Linux paths can be compiled and tested locally —
  the macOS path is verified by the CI matrix builds.

### Changed

- **Refined the v0.1.2 logo** (`scripts/make_pinsight_icon.py`): the indigo
  plate now uses a top-lit vertical gradient with a glassy sheen and a crisper
  darker rim; the four viewfinder brackets are slimmer with rounded caps; the
  push-pin has a domed head with gentle volume, a cyan ring plus a solid cyan
  core, and a rounded needle tip. The regenerated `assets/icon.png`, `icon.ico`
  and `tray.ico` propagate to the executable icon, the taskbar and the
  installer bundle via `build.rs`.

### Security

- **Verify downloaded updates with SHA-256.** Every release now ships a
  `PinSight-<version>-sha256.txt` manifest (generated by the publish workflow).
  The in-app updater downloads the matching asset, checks its hash against the
  manifest, and refuses to install on a mismatch or a missing entry (fail-closed).
  Releases that predate the manifest skip verification for backward compatibility.
  This protects against transport corruption and a tampered package; it is not a
  full code-signing chain (signing remains future work).

### Fixed

- **Harden the OCR worker thread.** The Windows OCR pipeline now runs inside
  `catch_unwind`, so a panic in the WinRT path is converted to a clean error
  instead of unwinding across the COM/FFI boundary (undefined behaviour).
- **Make single-instance window raising robust.** `raise_existing()` now
  enumerates top-level windows and matches the running instance by its
  executable image name *and* a "PinSight" title, instead of relying on an
  exact title match. This avoids missing the window when its title changes
  (e.g. during a capture) and prevents grabbing an unrelated app that happens
  to share the name.
- **Skip the current process in single-instance enumeration.**
  `enum_find_window` now ignores windows owned by the just-launched process
  itself. Because `EnumWindows` visits windows in unspecified order, without
  this guard the second launch could match its own window, raise itself, and
  then exit silently — defeating the single-instance check. (Windows only.)
- **Bound the ffmpeg finalise wait during recording.** `Sink::finish()` for
  MP4 used an unbounded `child.wait()`. If ffmpeg stalled while muxing (a
  codec/device hang or a source it never released), the recorder thread — and
  with it the UI's Stop action — would wedge forever. It now polls with a
  30-second deadline, then kills ffmpeg and reports the failure so the clip is
  discarded instead of freezing the app.
- **Fix GIF frame delay at high frame rates.** The delay was computed with
  integer division (`100 / fps`), which truncates to 1 (10 ms ≈ 100 fps)
  for anything above 10 fps, making high-fps GIFs play far too fast. It now
  uses floating-point division and rounding, so e.g. 60 fps yields the correct
  ~17 ms per frame.
- **Cap freeze-frame injection on a long pause.** A single, forgotten pause
  could previously owe up to an hour of duplicate frames (`3600 * fps`),
  bloating the clip. It is now capped at one minute of freeze-frame; beyond
  that the timeline simply runs short rather than inflating the file.
- **Make the in-app updater fail-closed and crash-safe.** Downloads now write
  to a sibling `*.part` file that is removed on any failure (network error,
  cancellation, truncated size, or hash mismatch) and only renamed onto the
  final name once complete and verified — a crash or bad download never leaves
  a half-written asset with the shipped name. A reported `asset.size` is now
  checked against the bytes actually received (previously fail-open when no
  checksum manifest existed), and a failure to spawn the download thread is
  reported immediately instead of silently blocking the UI's poll forever.
- **Pass the live gesture modifier to pin actions.** All pin gesture handlers
  called `pin_gesture_action(ctx, 0, …)` with a hard-coded modifier of `0`,
  so the "no modifier" guard made modified bindings dead code and a Ctrl/Shift/
  Alt + click/scroll could never fire. The handlers now read the actually-held
  modifier via `GetKeyState`, so modifier-specific bindings work and plain
  bindings correctly refuse to fire while a modifier is down.
- **Serialise config saves.** `Config::save()` now takes a process-wide lock
  around its atomic write, so two concurrent writers (e.g. a settings edit and
  a hotkey-triggered toggle) cannot race on the same `*.tmp` and clobber each
  other's fields with a last-writer-wins rename.
- **Timeout the synchronous OCR wait.** The `block_op!` helper that blocks on
  a WinRT async result used an unbounded `recv()`. It now uses a 60-second
  `recv_timeout`, so a stalled recognition cannot hang the calling thread
  indefinitely.
- **Make headless `--window` captures work.** xcap's WGC window capture needs a
  COM apartment / message loop that `pinsight shot` never sets up, so every CLI
  window capture failed with "timed out waiting on channel". It now falls back
  to grabbing the window's physical rectangle from the screen. Like the system
  shadow mode, that fallback can include overlapping windows; the GUI path is
  unaffected because WGC succeeds there.

## [0.1.2] - 2026-11-11

### Added

- **New logo** (`scripts/make_pinsight_icon.py`): a geometry-only mark — a deep
  indigo rounded plate carrying four white **viewfinder corner brackets**
  (the "sight") and a white push-pin at the centre (the "pin"), with a cyan
  brand core on the pin head. The full icon set (`assets/icon.png`, `icon.ico`,
  `tray.ico`) is generated programmatically from one script, replacing the
  previous AI-generated owl concept. No AI/metadata is embedded in the assets,
  and the mark keeps a dark plate + bright marks so the single-colour tray
  extraction still works.

### Changed

- **Accent palette** now carries six brand colours (blue, violet, emerald,
  amber, rose, cyan) instead of being tied to the logo's eye colours, so theming
  is independent of the icon.

### Fixed

- **Text annotation font never refreshed** (`text_font.rs`): `font()` and
  `reload()` referenced two independent `static` fonts, so changing the UI font
  at runtime left the text-rasteriser on the old face. They now share one
  lock-guarded font, and `fonts::PRIMARY_PATH` is a `RwLock` (was `OnceLock`)
  so the resolved primary path is overwritten on every change and reaches the
  rasteriser.
- **Recording Esc hook leaked** (`record.rs`): the low-level keyboard hook that
  captures Esc while another window is focused was only released when the UI
  polled the final recorder update. The recorder thread now sets the `done`
  flag on exit, so the hook is always unhooked even if the app closes
  mid-recording.
- **Font enumeration aborted on one bad registry entry** (`fonts.rs`): the
  `RegEnumValueW` loop broke on *any* error, so a single over-long value could
  hide every font listed after it. It now breaks only on `ERROR_NO_MORE_ITEMS`
  and skips other errors.
- **Integer overflow in buffer sizing / indexing** (`capture.rs`, `pin.rs`):
  several `width * height * 4` and `y * w + x` expressions were computed in
  `i32` before the cast to `usize`, which could overflow for very large
  surfaces and corrupt the layered-window DIB. Dimensions are now widened to
  `usize` before multiplying.

## [0.1.1] - 2026-11-10
Maintenance release: a long series of correctness and hardening fixes since
0.1.0 (config recovery, hotkey/tray input boundaries, recording truncation
reporting, `.part` atomic publishing, MCP/PDF/decorate input validation, and
moving PDF export off the UI thread), plus an automatic per-commit dev build.

### Added

- **Rounded-corner captures**: optional radius (0–100 px) in Settings, applied
  last so borders and shadows are rounded too; anti-aliased 1 px corner edge.
- **Global colour-picker hotkey** (`Ctrl+Shift+K`): opens the eyedropper from
  anywhere; rebindable in Settings > Controls.
- **Measure tool** (`G`): drag a line to read its pixel length and angle; the
  readout is burned into the saved image with the UI font.
- **QR codes**: a toolbar button decodes every QR code in the selection on a
  worker thread (copy / open-link actions), and a tray + Settings entry opens a
  generator window with live preview and copy / save / pin actions. Uses the
  pure-Rust `qrcode` + `rqrr` crates — no OS dependency, works on every target.
- **OCR translation**: a Translate button on the OCR panel, with three
  providers — the free Google endpoint, DeepL (API key), and a custom
  LibreTranslate-compatible endpoint for networks where the first two are
  unreachable. Network failures show localised, actionable messages.
- **Freeform (lasso) selection** (`F`): drag any polygon; the bounding box
  drives the toolbar and handles while the saved image is masked to the path
  with a scanline fill, so copy / save / pin / decorations all honour it.
- **Post-recording trim**: after a recording ends (or from the tray), a dialog
  picks the `[start, end)` window in seconds and writes a new `*-trim.*` file
  beside the original — ffmpeg re-encode for MP4, the pure-Rust GIF editor for
  GIF recordings. The source file is never modified.
- **Repeat last area** (`Ctrl+Shift+P`): re-grabs the previous overlay
  selection straight to the clipboard without re-selecting; falls back to a
  normal region capture when nothing has been selected yet.
- **Per-group pin hotkeys**: each pin group can bind its own global hotkey
  (edited next to the group selector) to toggle that group's visibility.
- **Recording countdown** (`record_countdown`, 0–10 s): the status pill shows
  "starting in N s" before frame 0; stopping during the countdown cancels
  quietly instead of raising an error toast.
- **Pause-aware recording timer**: the HUD clock now freezes while paused
  (it used to keep counting wall-clock time), and switches to `H:MM:SS`
  past an hour.
- **Pause frame backfill**: resuming after a pause repeats the last held
  frame to fill the gap, so MP4 timelines stay aligned with wall-clock time
  instead of fast-forwarding through the pause.
- **Global toggle-pins hotkey** (`Ctrl+Shift+H`): a seventh action that shows
  or hides every open pin — the Snipaste-style F3 toggle.
- **Owl logo** (`scripts/make_owl_icon.py`): a geometry-only owl whose eyes are
  camera focus rings — amber left iris, cyan right iris. The icon set
  (`assets/icon.png`, `icon.ico`, `tray.ico`) is generated from one script.
- **Selection corners read as owl eyes**: the four corner handles of the
  capture overlay draw as focus rings (white ring + accent iris + dark pupil)
  instead of plain squares; edge midpoints keep the square handles.
- **Wing-fold entrance**: the freeze overlay's dim mask eases in over ~180 ms
  (ease-out quad), like a pair of wings folding over the screen.
- **Cyan accent**: a sixth accent preset (the owl's right-eye colour), with
  full light/dark palette entries and localised labels.
- **Bilingual README**: an English README mirrors the Chinese one; both hero
  sections cross-link via "English · 简体中文" (now `README.md` + `README.zh-CN.md`).


- **Upload**: a configurable share step (`src/upload.rs`). An HTTP backend posts
  the PNG as multipart (POST) or a raw body (PUT) to any endpoint — image host,
  OSS pre-signed URL, WebDAV — and extracts the link from a JSON field; a local
  backend writes a copy to a folder and returns its path. Wired to the editor
  toolbar (`OverlayAction::Upload`, run off the UI thread) and to
  `pinsight shot --upload`, which prints the URL on stdout and copies it to the
  clipboard in the GUI.
- **Custom notification sound**: `capture_sound_copy`/`capture_sound_save` can
  now play a user-chosen WAV/MP3 (settings: browse/reset) instead of the default
  system beep.
- **Record with audio**: `record_audio` + `audio_device` feed the microphone
  (or loopback) into the recorder via ffmpeg — Windows DirectShow (auto-detects
  the first input device when the name is blank), macOS AVFoundation, Linux
  PulseAudio — muxed as AAC. Falls back to silent video with a warning when no
  device or ffmpeg is available.
- **Voice notes**: `pinsight voice --out file.wav --seconds N` records the
  default microphone to a mono 44.1 kHz WAV via ffmpeg, and the tray gained
  "Record voice note" (duration from `voice_seconds`, saved to the capture
  folder). In-app playback is not included.
- **GIF editor** (`src/gifedit.rs`): pure-Rust decode/encode on top of the `gif`
  crate — **trim** a frame range, **crop** every frame to a rectangle, and burn
  **text** (CJK-friendly, five anchor positions, transparent overlay via
  `text_font::render_text_overlay`); **convert to MP4** (H.264) via ffmpeg. A new
  in-app "GIF" page (file picker, operation, parameters, run off the UI thread,
  open result) and tray "Edit GIF" action drive it; the CLI gained
  `pinsight gif <trim|crop|text|mp4> <INPUT> [OPTIONS]`.
- **Capture delay**: a 0–30 s countdown before a capture, so menus, tooltips and
  hover states can be caught. The main window stays visible during the countdown
  (the toast is readable) and only parks right before the grab.
- **Window capture**: `capture::list_windows` / `grab_window` enumerate and grab
  a top-level window cross-platform (`xcap::Window`). The capture page has a
  "Capture window" button that opens a picker; the CLI gained
  `pinsight shot --window <id>` and `--list-windows`.
- **Line tool** in the annotation editor (`L`), alongside the existing pen,
  highlighter, mosaic and numbered-step tools; the recording overlay also got it.
- **Capture history / gallery**: a new page lists every image in the capture
  folder as a thumbnail grid (newest first, one-second scan cache), with
  click-to-pin and a right-click menu to pin or delete.
- **Save decorations** (Output tab): optional border frame, soft drop shadow
  (separable box blur, cast by the framed image) and a text/image watermark
  (tile / centre / four corners, adjustable opacity, size and margin). Applied
  inside `util::save_image`, so every save path — region, window, clipboard-as-
  file — gets the same look.
- **Export to PDF**: a self-contained PDF 1.4 writer (`src/pdf.rs`, no extra
  dependency — images are stored losslessly with `FlateDecode`). One image per
  page, A4, landscape for wide captures; tall/long captures are split across
  several pages so text stays readable. Transparency is flattened over white.
  CLI: `pinsight pdf <img...> --out book.pdf`. Gallery page: tick items and
  "Export PDF" writes them via a save dialog.
- Overlay magnifier: a 5–31 px zoomed grid next to the cursor with the sampled
  colour and its coordinates. The colour value format is configurable (HEX /
  RGB / HSL) and the panel flips to stay on screen near an edge.
- "Capture the mouse cursor": the cursor is composited into area and full-screen
  captures. Windows has no API that returns a cursor as RGBA, so the shape is
  recovered by drawing it once on black and once on white and solving for
  alpha — which keeps monochrome, colour and anti-aliased cursors intact.
- Restorable pins: closing a pin keeps its bitmap and geometry, and the last
  N (0–50, default 5) can be brought back from the pins page, the tray menu, or
  by closing everything at once.
- Tray icon style: automatic (follows the taskbar theme), white glyph, colour,
  or a custom PNG. Switching rebuilds the icon in place, no restart.
- "Restart as administrator" in the settings: relaunches through the UAC prompt
  via `ShellExecuteW`/`runas`.

- Text annotation tool (`T`): click, type, Enter places it, Escape cancels.
  The rasteriser outlines glyphs with `ab_glyph` from the same font file the UI
  renders with, so the saved PNG matches the preview; the toolbar's stroke
  slider doubles as the font-size control.
- Pin right-click menu (Windows): copy image, save as, zoom presets, always on
  top, click-through, close and destroy, plus the live pixel size — the pin is
  no longer a window you can only get rid of with the middle mouse button.
- `pinsight shot` headless capture, scrot/maim style: `--region`, `--monitor`,
  `--out`, `--clipboard`, `--delay`, `--list-monitors`. It never creates a
  window or a GL context, so it works in scripts and remote sessions.
- **Text recognition (OCR)**: the capture editor's toolbar gained an "OCR"
  button that recognises the text inside the current selection (or the whole
  capture) with the OS-native offline engine and shows the result in a floating
  panel with a one-click "Copy text". The CLI gained `pinsight shot --ocr`, which
  prints the recognised text to stdout and the saved image path to stderr (so the
  text stream stays machine-readable). Recognition runs on a worker thread, and
  the flat word list is regrouped into lines by baseline for readable output.
  The engine is platform-specific and always offline:
  - **Windows**: `Windows.Media.Ocr` (ships with every Windows 10/11 install and
    works with the user's display language and installed language packs). The
    WinRT call runs on an MTA apartment because blocking the STA GUI thread would
    deadlock.
  - **macOS**: Apple Vision `VNRecognizeTextRequest` — offline, ships with macOS,
    nothing to bundle.
  - **Linux**: Tesseract via the system `libtesseract` (option "L1" — linked, not
    bundled); language packs such as `tesseract-ocr-<lang>` must be installed, and
    the feature degrades to a clear install hint when they are missing.
- Recording a hotkey now refuses a combination another action already owns,
  with a localised message instead of a phantom "already in use" conflict.
- ARM64 release builds: `aarch64-pc-windows-msvc` and
  `aarch64-unknown-linux-gnu` joined the release matrix.
- Localised tooltips for the annotation colour swatches and the stroke slider;
  every tool button already carried its name and shortcut.
- Idle memory: the working set is handed back to the OS eight seconds after
  startup and whenever the window is hidden to the tray — the Task Manager
  number drops from ~89 MB to ~5 MB while idle.
- Undo/redo for overlay annotations: `Ctrl+Z` / `Ctrl+Y` (plus `Ctrl+Shift+Z`,
  which some input methods claim first — hence the documented `Ctrl+Y`).
  A snapshot-based `History` keeps append, delete-last and move consistent;
  the toolbar gained matching Undo/Redo buttons that dim when empty.
- Numbered annotation tool (`N`): click places an auto-incrementing step
  marker. The digits are drawn as seven-segment vector strokes, so preview and
  rasteriser share one code path and no font is shipped to the rasteriser.
- Single-instance guard: a Windows named mutex, or a PID-checked lock file on
  macOS/Linux. A second launch raises the running instance (Windows) and exits
  instead of registering a second set of global hotkeys. `--mcp` deliberately
  never takes the slot so the MCP server can run beside the GUI.
- Windows notification-area icon with a localised context menu (capture area /
  full screen / pin clipboard / long capture / record / save last / show /
  quit). Every row shows its shortcut, and the icon re-arms itself when
  Explorer restarts.
- Custom background image for the main window: native file picker, Gaussian
  blur radius, dimming veil and cover / contain / stretch fit. The choice is
  persisted and restored on the next launch.
- Settings page split into Appearance / Output / Hotkeys / About slices; the
  open slice is remembered across restarts (`settings_tab`).
- In-UI hotkey recording: click "Record" on a row and press the new
  combination (Esc cancels). Bindings are re-registered live — no restart —
  and conflicts are still reported per row with a localised reason.
- "Run at sign-in" support: Windows `HKCU\...\Run`, Linux
  `~/.config/autostart/*.desktop`, macOS launch agent. Best effort per
  platform, with the reason logged when it fails.
- Portable mode: `--portable`, `PINSIGHT_PORTABLE=1`, or a `pinsight.portable`
  marker file next to the executable keeps `config.json` and captures inside
  the install folder. No registry entries and no `%APPDATA%` writes.
- Packaging: `scripts/package.ps1` builds a portable zip and an Inno Setup
  installer (`packaging/windows/pinsight.iss`) whose directory page lets the
  user choose the install location; the release workflow builds Windows,
  macOS and Linux artefacts.
- Cross-platform pin windows: non-Windows platforms render pins through an
  egui viewport (`pin_viewport.rs`) with the same drag / zoom / opacity /
  click-through behaviour as the Win32 pins.
- Redrawn application icon set (PNG, ICO and a multi-resolution tray ICO),
  generated from vectors so it stays sharp at every size.
- Release profile tuned for footprint: fat LTO, one codegen unit and stripped
  symbols (`[profile.release]`), and system fonts are memory-mapped instead of
  copied into the heap, so a 20 MB CJK face costs no private commit.
- Interface overhaul: icon navigation rail, capture tiles with shortcut badges,
  pin cards, settings cards, status bar, and a hand-painted 24×24 vector icon
  set. Every control is drawn with `egui::Painter`, so it stays sharp at any DPI.
- Appearance settings: follow-system / light / dark theme, five accent colours,
  text scale from 85% to 135%, applied instantly and persisted.
- Localisation into seven languages (Simplified Chinese, Traditional Chinese,
  English, Japanese, Korean, French, German) with automatic detection of the
  Windows UI language. All strings live in a single table, so a missing
  translation is a compile error.
- Font selection: automatic language-aware system font with a CJK fallback, plus
  sans / serif / mono / custom-file options. The settings page reports the font
  pair that was actually resolved.
- Redesigned capture toolbar: dark glass panel with tool icons, colour swatches,
  stroke slider, a size readout and primary/secondary action pills. It docks
  below the selection and keeps itself on screen.
- Hotkey failures are now classified (`in use` / `invalid`) and surfaced as a
  localised reason, with a per-row status dot in settings.
- HDR capture fix: a `hdr_fix` preference routes captures through the SDR (GDI)
  path on displays running in HDR mode, where Windows.Graphics.Capture returns
  washed-out (over-bright) frames. Detection is by DXGI colour-space overlap, so
  only regions over an actual HDR output switch; SDR monitors are untouched.
- Long-screenshot tuning, all in Capture settings: `long_scroll_ticks`
  (auto-scroll notches per step), `long_scroll_delay_ms` (settle time after a
  scroll — longer for smooth-scroll pages), `long_diff_threshold` (how still a
  frame must be before it counts as "did not move"), `long_idle_limit` and
  `long_manual_idle_limit` (still-sample patience in auto vs. manual mode), and
  `long_max_frames` (hard sampling cap so a stuck scroll cannot loop forever).
- Recording annotation layer: live vector marks — arrow, rectangle, ellipse,
  text and emoji — drawn on a click-through canvas covering exactly the recorded
  region. The desktop compositor burns them into every frame the recorder grabs,
  so the output carries the marks without the recorder knowing anything about
  them. The toolbar has colour swatches, a stroke/size slider, undo/redo and
  clear.
- Background-job HUD moved into its own always-on-top, transparent pill window.
  The recording pill shows a pulsing dot, elapsed `mm:ss`, an optional limit, and
  Pause/Resume + Annotate + Stop; the long-capture pill shows stitched frame
  count, current height and a Stop. Living outside the main window keeps them
  visible while the main window is parked off-screen during a capture.
- `Esc` now stops an active recording — the same key that cancels a capture or
  selection, so ending a session never depends on remembering a separate
  shortcut.

### Changed

- License changed from MIT to **Apache-2.0** (adds an explicit patent grant and
  trademark/attribution terms). A `NOTICE` file records the copyright.
- Settings got a visual overhaul. Controls are right-aligned in every row
  instead of trailing a fixed-width label (which left a dead 300 px gap), the
  eight tabs are an underline strip rather than a plate of pills, cards are
  capped at a readable width and centred, row spacing is tighter, and the
  scrollbar is a thin neutral handle instead of a near-black stripe.
- Every checkbox is now a switch (`ui::toggle`): a 42×24 track with an animated
  knob, accent-filled when on, with a hover and focus state.
- Sliders are drawn by the app (`ui::slider`): thin track, accent fill, round
  knob, value in a quiet badge. `egui::Slider` mirrors itself inside a
  right-to-left row, which made the knob grow the wrong way — the custom one
  always reads left-to-right.
- Colour pickers show their hex value next to a bordered swatch
  (`ui::color_field`), so white is visible on a white card.
- Packaging can now UPX-compress every artefact from one switch:
  `scripts/package.ps1 -Upx` compresses the staged exe *and* makes the Inno
  Setup installer bundle that compressed copy (the `.iss` takes the exe path via
  `/DPinsightExe=`), so the installed binary is ~2.5 MiB rather than ~7.2 MiB.
  `tools/_repackage_portable.py` always emits both a plain and a `-upx` zip;
  `PINSIGHT_UPX_ONLY=1` limits it to the UPX one. The release workflow gained a
  `upx` dispatch input that installs UPX per OS and compresses before packaging.
- Long-capture stitching no longer copies the whole image on every frame. The
  stitched output is now a growable row buffer (`Stitch`) appended in place
  (amortised O(n) instead of the old O(n²) reallocate-and-copy), which matters
  for tall captures of hundreds of frames; the single `RgbaImage` conversion
  happens once at the end. The overlap search also runs coarse-to-fine: a
  strided scan locates the few candidate peaks and only their neighbourhoods
  are compared at full resolution, cutting the per-frame alignment work without
  changing the resulting offset.


- Closing the main window now keeps PinSight running in the tray instead of
  quitting, so the global hotkeys stay live. The behaviour is configurable
  (`close_to_tray`), and "Quit" in the tray menu always exits the process.
- Rebinding hotkeys reuses the live `GlobalHotKeyManager` — the old set is
  unregistered, then the new one registered — instead of building a second
  manager, which used to fail with "already registered" for most rows.
- The selection outline and handles follow the accent colour instead of a fixed
  red.
- Pin cards are painted from a single rectangle instead of nested layouts, which
  makes the metadata, zoom readout and action strip line up regardless of label
  length.

### Fixed

- Review pass (code / UI / features):
  - The **Line** tool had no configurable shortcut — `Tool::ALL` advertised
    `(L)` but `AppKeys`, the keyboard handler and Settings all omitted it.
    Added end-to-end; the toolbar now prints the *user's* bindings and
    `AppKeys::default()` derives them from `Tool::shortcut()`.
  - The DeepL/API-key field cloned its buffer every frame and only committed
    on focus loss, so typed characters were discarded; it now binds the config
    field directly.
  - Lasso masking was `O(width × height × vertices)` on the GUI thread and
    could freeze on a 4K frame. Replaced with a per-scanline even-odd fill and
    verified pixel-for-pixel against the reference implementation.
  - `TranslatePrefs` lacked `#[serde(default)]`: configs written before the
    new `endpoint` field would fail to load on upgrade. Added a regression test.
  - Re-running OCR kept the previous translation (and an in-flight job could
    overwrite it); OCR and QR panels shared one anchor and overlapped exactly;
    the QR button's hover text was a "scanning…" status string.
  - The QR generator uploaded a GPU texture every frame; it now caches the
    texture and rebuilds only when the code changes.
  - QR decoding skipped the 2× upscale on 4K frames due to the pixel cap,
    missing small codes. Added overlapping tiled 2× scanning with a time budget.
  - DeepL `target_lang` rejects bare `EN`/`PT`/`ZH`; mapped to `EN-US`,
    `EN-GB`, `PT-BR`, `PT-PT`, `ZH-HANS`, `ZH-HANT` and kept valid region codes.
  - Misc UI: the per-group hotkey box looked editable but discarded input, the
    app-key record button said "Record/stop recording", the translation hint
    used a hardcoded grey, the toolbar was too narrow for 12 tools, and the
    rounded-corner arc sampled pixel corners instead of centres.
- The **annotation toolbar** window is now excluded from WGC like the HUD
  pills, so a full-screen recording no longer bakes the toolbar into the video
  (the annotation canvas stays visible so marks are still recorded).
- The pin-group rename box could panic (`unwrap` on a slot the same frame
  had just cleared); the draft now lives in a local variable.


- **Non-Windows builds compile again.** The tray field on `PinSightApp` was the
  one remaining unconditional reference to the Windows-only `tray` module, so
  the macOS build failed with `unresolved import crate::tray`. Non-Windows
  targets now compile a no-op `tray` stub with the same public surface
  (`Tray` / `TrayItem` / `set_wake`), so the app builds and simply runs
  without a notification-area icon, exactly like a Windows machine whose
  shell refused the icon. The macOS OCR backend also compiles against
  `objc2` 0.6 again (`AnyThread::alloc`, `VNRequestTextRecognitionLevel::Accurate`,
  associated-function call form for the `Allocated`-taking constructors, and
  `NSArray::to_vec().first()` instead of a Rust-style `first`).
- **Linux release build works.** `eframe` is built with
  `default-features = false`, so winit's `x11`/`wayland` backends had to be
  enabled explicitly (winit 0.30 otherwise fails with "platform not
  supported"); the release job moved to ubuntu-24.04 (22.04's pipewire 0.3.48
  is too old for the `libspa` crates `xcap` pulls in) and installs the system
  libraries the build actually links (`libpipewire-0.3-dev`,
  `libtesseract-dev`, `libgbm-dev`). The Linux OCR imports were hoisted to
  module scope so all three Tesseract helpers can name `LepTess`/`Lang`.
- **Release workflow**: the artefact upload now accepts `dist/*.zip` or
  `dist/*.tar.gz` — macOS/Linux package a tarball and previously tripped
  `if-no-files-found: error` after a successful build. The Linux ARM
  cross-build is removed from the matrix for now — it needs a full arm64
  sysroot (wayland, pipewire, gtk plus a cross linker) that pkg-config will
  not pick up without multiarch setup; Windows ARM still builds natively.


- The tray menu did nothing at all — not even Quit. The app runs with
  `ControlFlow::Wait`, so an idle window never repaints, and `poll_tray` only
  ran inside the update pass: commands sat in the queue until the user happened
  to move the mouse over the window. The tray now wakes the UI after queueing a
  command, and "Open PinSight" restores the window from the tray thread itself.
- The release exe had no embedded icon or version block (generic blank icon in
  Explorer and Task Manager). `build.rs` now compiles a small `.rc` with the
  SDK's `rc.exe` — located by scanning Windows Kits, so no registry lookup.
- Language names in the picker are translated into the current UI language
  instead of being listed in their own script. That removes the last tofu case
  (Korean behind a Chinese/Latin face) *and* saves ~16 MB: egui copies font
  bytes, so the CJK/Korean fallbacks are now loaded only for the languages that
  need them.
- Text annotations no longer parse the 16 MB font at startup — the rasteriser
  face is parsed on the first annotation that actually needs it.
- Switching the UI language showed tofu boxes for every CJK language name in
  the picker: the CJK fallback face was only installed when the *current*
  language needed it, but the picker lists every language in its own script.
  The fallback is now always installed (memory-mapped, so it costs no private
  commit).
- The tray menu's "Quit" item was intercepted by the close-to-tray handler and
  only hid the window; the process never exited. A `quitting` flag now marks
  the intent so the close is allowed through.
- xcap's Windows backend (Windows.Graphics.Capture) can hand back an all-black
  frame — observed on some remote sessions and driver states. A uniformly black
  capture is now retried with a GDI screen blit, and the frame with content
  wins; a genuinely black screen is unaffected.
- Pressing Esc while recording a hotkey showed a red "needs at least one
  modifier" error; it now shows a neutral "recording cancelled" message.
- The "last capture" card stayed empty after pinning or saving; it is now
  populated for every capture outcome.
- The output folder field clipped long paths; it now grows with the card.
- Hotkey conflicts leaked the backend's `Debug` output into the status bar; they
  are reported as a localised reason instead.
- Removed the temporary `tracing::info!` scaffolding from the capture path.
  `RUST_LOG=pinsight=debug,eframe=debug` shows both PinSight and backend records.
- Long screenshots duplicated the captured content every frame (the stitched
  image repeated the same slice over and over). `find_overlap` indexed the
  accumulated output by the shared `min` height, which for a tall accumulated
  image read a *middle* row instead of its bottom edge, so the overlap band
  never matched and the whole frame was appended. It now reads the band from the
  bottom of the accumulated image and the top of the new frame (regression
  tests cover the tall-`prev` case).
- PinSight's own always-on-top progress pill (scrolling capture, area capture
  **and** recording) was baked into captures, and on stitched slices / area
  grabs it appeared as a solid black rectangle. Root cause: the `xcap`
  dependency was declared without its `wgc` feature, so `xcap` silently fell
  back to **GDI BitBlt** for every capture — and GDI cannot composite a layered
  (transparent) window, so the pill's alpha landed as 0,0,0 and surfaced as pure
  black. `WDA_EXCLUDEFROMCAPTURE` (set every UI frame) was therefore a no-op:
  only Windows.Graphics.Capture honours it. The `wgc` feature is now enabled, so
  the default capture path runs on WGC, which drops the excluded pill from the
  frame entirely — no black rectangle and no hide/show flicker (recordings get
  the same fix for free, with a one-time affinity re-assert at worker start so
  the first frame cannot race the first UI frame). The GDI path is now only used
  for HDR displays and as the black-frame retry; there the pill is hidden around
  the grab (see below).
- Long screenshots still looked like several grabs glued together after the
  pill fix: the overlap detector ranked candidates by the *number* of matching
  rows, so when the page scrolled a long way (leaving only a small remaining
  overlap of 100–400 px) a coincidental wrong offset could out-vote the real
  one and the worker would append a whole duplicate slice. The detector now
  ranks by *coverage* — the longest unbroken run of matching rows as a share of
  the informative rows — which is ≈1.0 for the true offset and short for any
  wrong one no matter how many scattered votes it collects. Blank rows are
  still skipped (they match everywhere) and a foreign window over the region
  only costs a local run break, not the whole alignment. Verified against real
  screen pixels (11/11 offsets, including 600/900 px scrolls) and eight Rust
  regression tests.
- Long screenshots left a solid black rectangle where the scrolling-capture
  progress pill was, on HDR displays (where the GDI / SDR capture path is used).
  GDI's `BitBlt` cannot composite a layered (transparent) window and surfaces it
  as pure black, and the previous hide-then-grab wrapper trusted
  `IsWindowVisible` — which flips false the instant `ShowWindow(SW_HIDE)` is
  issued — so it grabbed before DWM had recomposited the desktop without the
  window. It now waits out a couple of desktop frames after hiding and
  re-asserts the hide every few milliseconds to counter egui's viewport repaint
  loop re-showing the pill, so the window is gone from the captured frame.
- Long screenshots dropped slices and showed blank seams when the user scrolled
  faster than the worker sampled: in manual mode the 420 ms settle delay was
  dead time during which content scrolled past uncaptured. Manual mode now
  samples quickly (~30 ms) so consecutive frames always overlap the previous
  one, and a duplicate-overlap guard compares each candidate's appended band
  against the stitched seam and tries the next-larger overlap when an
  under-estimated offset would re-paste already-captured rows (the "repeated
  content" report). The guard ignores blank bands so it never false-positives on
  mostly-empty pages.
- Long screenshots pasted a duplicate copy of the page when the user paused to
  read: the aligner compared the new frame against the *tall accumulated
  output*, whose bottom is no longer a full frame after a partial append, so a
  static frame could not reach a full-height overlap and matched a spurious
  offset instead. Alignment now uses the previous **full frame** as the
  reference, and a frame that is essentially unchanged is detected before
  aligning, so a still page contributes nothing (and, in manual mode, the job
  now tolerates ~30 s of stillness before ending instead of 4.5 s).
- Long screenshots pasted a second copy when the user scrolled back up: the
  aligner only searched downward, and a reverse scroll can also produce a weak,
  coincidental forward match, so the frame was stitched as new content.
  Forward and reverse matches are now both measured and compared by quality
  (`coverage × votes`); a reverse scroll that is stronger and covers at least
  half the frame is skipped, while a genuine downward scroll keeps its solid
  forward match. (Regression tests cover static, reverse and forward scrolls.)
- Long screenshots repeated sticky chrome (browser nav bar, editor tab strip,
  terminal status bar) down the stitched image on large scrolls: the overlap
  could fall inside the header, so the appended band started with it. Fixed
  bands at the top **and bottom** of the region are now detected by comparing
  consecutive frames at the same rows; blank rows are ignored so mostly-white
  pages are not mistaken for chrome. The header is stripped from the appended
  band (and a frame whose overlap lands inside it is dropped, since that
  alignment is untrustworthy); a fixed footer is lifted out of the stitched body
  and re-attached once at the very end. This only runs inside the long-capture
  loop — single-shot captures are untouched.
- Long screenshots waited out the full manual idle timeout (~30 s) after
  reaching the bottom. A best-effort scrollbar reader now detects a thumb at the
  end of its track and ends the capture after a few still frames. It only ever
  shortens an already-idle wait (never cuts a mid-page pause) and returns false
  for overlay/auto-hidden scrollbars, which fall back to the normal timeout.
- Release profile now uses `panic = "abort"` (drops the unwind runtime and
  `.eh_frame` tables) and `opt-level = "s"` (optimise for size — this is an
  I/O-bound GUI tool, so the few percent of runtime it costs is invisible). The
  release exe is now **7.2 MiB** (was 11.2 MiB). The remaining bulk is the
  egui/eframe GUI stack, the ~1.4 MiB bundled default fonts (Latin + mono +
  emoji), and the image codec set for the multi-format save — all kept because
  removing them would drop features. `tools/_repackage_portable.py` now also
  emits `PinSight-0.1.0-portable-upx.zip` (2.5 MiB exe) for people who want the
  smallest download; UPX-packed binaries can trip antivirus heuristics, so the
  plain package stays the default.
- Upload failed out of the box with "upload is disabled in the configuration":
  the config defaulted to disabled and there was no settings UI. It now defaults
  to enabled with the local backend (copies into `<save_dir>/uploaded`), falls
  back to that folder when none is set, and the Output tab gained an Upload card
  (enable, HTTP/local backend, URL, method, form field, raw/JSON response and
  JSON key, local folder picker).
- Recording stuttered the live cursor: the capture loop called
  `xcap::Monitor::all()` on every frame (15–30×/s), which starved the
  compositor. The monitor is now resolved once before the loop.
- The recording annotation layer's emoji palette drew blank buttons: the build
  only enabled `default_fonts`, so egui's font chain had no emoji glyphs. It now
  enables `monochrome_emoji_fonts` (NotoEmoji + emoji-icon-font).
- Text annotations in the recording layer could never be committed: the
  multiline `TextEdit` swallowed Enter as a newline. Plain Enter now commits and
  Shift+Enter inserts a newline.

### Docs

- **README refresh** to match the public GitHub project: hero now mirrors the repo
  tagline (screenshot · annotation · pin · long-capture · recording · OCR · GIF
  editing · upload · MCP, no WebView) with an English line; the feature table
  marks text annotation, OCR, GIF editing, upload and voice-note recording as
  done (voice-note playback still pending), removes the duplicate/⏳ single-instance
  row, fixes the clone URL (`yiqiui/PinSight`), and the roadmap now checks off the
  completed items while keeping `MCP ocr_image` and voice-note playback open.

## [0.1.0] - 2026-10-22

### Added

- Native region capture with a frozen-screen overlay, eight resize handles and
  drag-to-move selection.
- Annotation tools: rectangle, ellipse, arrow, pen, highlighter and mosaic.
  Rasterised with `tiny-skia` at source resolution.
- Native Win32 pin windows: borderless, always-on-top, draggable, wheel zoom,
  `Ctrl+wheel` opacity, middle-click/Esc close and click-through mode.
- Clipboard image pinning (`Ctrl+Shift+V`).
- Experimental scrolling long screenshots with overlap detection and stitching.
- Region recording to GIF, or H.264/MP4 when `ffmpeg` is available.
- Six global hotkeys, conflict reporting and JSON configuration.
- MCP stdio server (`--mcp`) exposing capture, pin, recording, long-screenshot
  and status tools.
- Dark/light theme, output folder shortcuts, pin management panel.
- Unit tests for hotkey parsing, overlap detection and annotation rasterisation.
- Architecture documentation and CI workflow.

### Known limitations

- Pin windows are Windows-only in this release.
- Text annotations, OCR, tray icon and single-instance mode are not implemented.
- Long screenshots are sensitive to fixed headers, sticky elements and animation.

[0.1.0]: https://github.com/yiqiui/PinSight/releases/tag/v0.1.0
[0.1.1]: https://github.com/yiqiui/PinSight/releases/tag/v0.1.1
