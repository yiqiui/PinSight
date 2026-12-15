# PinSight AI 时代界面优化（M1）

> Status: Implemented (M1, P0 → P2)
> Created: 2026-12-15

## 1. 背景与目标

PinSight 已具备截图/标注/贴图/长截图/录屏/OCR/GIF/上传/MCP 等完整能力，但主界面信息密度偏“工具面板”，AI 能力分散为功能点，用户首屏难以形成“截图后下一步做什么”的闭环。

**目标（M1）**：在不改捕获/录屏引擎的前提下，重构主界面信息架构与关键交互，让产品从“截图工具”升级为“截图 → 理解 → 行动”的桌面视觉工作台。

**成功标准**
- 首屏 3 秒内可识别主动作（截图）与次动作（贴图/长截图/录屏）。
- 截图完成后的结果处理路径 <= 2 次点击（复制/保存/钉住/OCR/上传）。
- 深浅色、7 语言、8–16pt 字号下无布局破损；现有热键/托盘/贴图行为不回归。
- 视觉风格：**A 冷静专业**（中性底 + 单强调色，少装饰、强对比、工具感）。

## 2. 范围

### In Scope
- 主窗口首页（`app.rs` + `ui.rs`）信息架构重排：主动作区、快速动作区、最近结果区、状态栏。
- 统一“结果 Action Bar”组件（复制/保存/钉住/OCR/翻译/上传/打开目录）。
- 空状态与文案改写（任务导向，AI 时代表达），7 语言 key 补齐。
- 首次启动轻引导（热键提示 + 一次演示入口，可关闭并记忆）。
- 主题/间距/卡片层级微调（风格 A），图标与状态色一致性。

### Out of Scope
- 不改截图/录屏/长截图/OCR 引擎实现。
- 不引入 WebView/新 UI 框架/云账号。
- 不做完整“自然语言命令面板”和云端对话（留 M2）。

## 3. 设计

### 3.1 架构 / 信息流

```mermaid
flowchart LR
    A[主窗口首页] --> B[主动作: 区域截图]
    A --> C[次动作: 全屏/贴图/长截图/录屏]
    A --> D[最近结果卡片]
    D --> E[Action Bar]
    E --> F[复制/保存/钉住]
    E --> G[OCR/翻译]
    E --> H[上传/打开目录]
    B --> I[Overlay 选区/标注]
    I --> D
```

布局（桌面优先）：
- 顶部：品牌 + 一句话价值（“截取、理解、行动”）+ 全局搜索/命令入口占位（M2）。
- 中部左：主按钮“区域截图”（强调色实心）+ 热键提示；右：全屏/剪贴板贴图/长截图/录屏 2x2 快捷卡。
- 下部：最近结果（缩略图 + 时间 + 尺寸 + 动作条）；空状态给出“按 Ctrl+Shift+X 开始”。
- 侧栏保留但降噪：仅保留 捕获 / 贴图 / 历史 / 设置 / 关于；设置项不堆首页。

### 3.2 关键接口 / 组件

```rust
// ui.rs
pub struct ActionBarState {
    pub can_ocr: bool,
    pub can_translate: bool,
    pub uploading: bool,
}

pub fn action_bar(ui: &mut egui::Ui, state: &ActionBarState) -> Option<Action> {
    // 返回 Copy/Save/Pin/Ocr/Translate/Upload/OpenFolder
}

pub fn quick_action_card(ui: &mut egui::Ui, icon: Icon, title: &str, hint: &str, accent: bool) -> Response;
pub fn recent_result_card(ui: &mut egui::Ui, item: &CaptureHistoryItem, pal: &Palette) -> Option<Action>;
```

```rust
// config.rs (新增最小字段，默认不破坏旧配置)
pub struct UiPrefs {
    pub onboarding_done: bool, // 默认 false
    pub home_layout_v2: bool,  // 默认 true，便于回退
}
```

文案原则（AI 时代）：动词优先、结果导向（“提取文字”“翻译选区”“钉到屏幕继续用”），避免纯技术名词堆叠。

### 3.3 数据模型变化
- `config.json` 增加 `ui_prefs`（serde default），兼容旧配置。
- 不改历史记录/图片文件结构。

### 3.4 错误处理
- OCR/翻译/上传失败：在 Action Bar 原位给出非阻塞 toast + 可重试，不弹模态。
- 缺少依赖（如 OCR 引擎不可用）时按钮置灰并给出原因提示。

## 4. 文件级变更清单

| 文件 | 动作 | 说明 |
|---|---|---|
| `src/app.rs` | modify | 首页布局重排、接入 Action Bar/最近结果/引导状态 |
| `src/ui.rs` | modify | 新增 quick_action_card / action_bar / recent_result_card / 空状态组件 |
| `src/theme.rs` | modify | 风格 A：中性层级、强调色收敛、卡片阴影/边框统一 |
| `src/i18n.rs` | modify | 新增首页/Action Bar/引导文案 key（7 语言） |
| `src/config.rs` | modify | `UiPrefs`（onboarding_done/home_layout_v2）含 serde default |
| `docs/plans/ai-era-ui-redesign.md` | create | 本设计文档 |

## 5. 测试计划
- 构建：`cargo check`（本机/云开发机）；`cargo fmt --check`。
- 手动（Windows 主路径）：区域截图→标注→复制/保存/钉住；OCR/翻译/上传；热键唤起；托盘菜单；深浅色与 4 种字号；中英语言切换。
- 回归：贴图缩放/透明度/点穿/恢复；长截图与录屏入口可达。

## 6. 发布与回滚
- 通过 `ui_prefs.home_layout_v2` 保留回退开关（配置层可关回旧布局逻辑）。
- 单独提交 UI 变更，便于 revert。

## 7. 风险与待确认
- `app.rs`/`ui.rs` 体积大，需小步改动避免行为回归。
- OCR/翻译可用性因平台而异，UI 必须优雅降级。
- **待确认（默认已按此执行）**：M1、风格 A（冷静专业）；CNB NPC review 可选。

## 8. P0 → P2 落地清单（复核 CodeBuddy 评审意见）

### P0（M1 目标成立的必要条件）

- [x] **首屏 1 个真主动作**：`ui::hero_action` 横跨整列的实心强调色 hero 卡（大标题 + 一句话 + 快捷键徽标）；
      「窗口截图」从 header 的 `primary_button` 降级为 tile；6 个次动作分「开始」「工具」两组，3+3 无孤卡。
- [x] **去掉重复入口**：首页不再有「保存最近截图」tile（最近截图卡片的 Action Bar 已经有 Save）。
- [x] **空状态可点**：`recent_empty` 下方直接给 `primary_button(区域截图)`；首次引导卡三步
      （① 按快捷键框选 ② 标注/识别/翻译 ③ 复制/保存/钉住）+「下次不再显示」，
      状态存 `config.ui_prefs.onboarding_done`（`#[serde(default)]` 兼容旧配置）。
- [x] **热键注册失败升到首屏**：首页顶部 warn 卡片显示 `hotkey_failure_message()` + 「去设置」直达 Controls tab。
- [x] **浅色对比度达标**：Emerald/Cyan/Rose 浅色填充加深、success/warn/danger 取更深的色值，
      `accent_soft` 从 alpha 26 降到 20；新增 `theme::contrast_ratio` / `relative_luminance` / `flatten`，
      单测 `light/dark_theme_*_clears_aa` 断言 accent、状态色、weak 文本均 ≥ 4.5:1（含 `accent_soft` 合成后的颜色）。
- [x] **自定义 accent 守卫**：`Accent::resolve_light` 迭代加深自定义色直到对白底 ≥ 4.5:1；
      `on_accent` 改为按 WCAG 比值取黑/白（单测 `custom_accent_is_darkened_until_it_clears_aa`）。
- [x] **8–16pt 真的跟着缩放**：`ui::scaled(ui, px)` 按 `body_size/13.5` 缩放所有手写字号；
      `app.rs` / `overlay.rs` / `hud.rs` / `picker.rs` 的硬编码 `.size(n)` 全部改走它（含 overlay 的
      `pill_button` 与 `show_ocr_panel`）。
- [x] **几何由字号推导**：`action_tile_height_for(body, small)` / `hero_action_height_for` 取「够放两行描述」
      与旧下限（92 / 84）的较大值；`icon_button` 边长随字号增长（下限 28）；
      overlay 工具栏宽度随字号缩放并 clamp 到屏幕内。纯函数单测覆盖 8/9/16pt。
- [x] **可访问性措辞收敛**：目标是「键盘可达 + 焦点可见 + AA 对比度」。自绘控件
      （`action_tile` / `hero_action` / `action_button` / `link_button` / `icon_button` / `nav_button` /
      `tabs` / `segmented` / `swatch_row` / colour swatch / `pill_button`）挂 `widget_info()`
      并画焦点环；不宣称读屏器全覆盖（eframe 未开 accesskit 特性）。
- [x] **Action Bar 统一**：`ui::action_bar` + `ui::ActionBarState` 供首页最近截图使用，动作与 overlay
      工具栏同名同图标（复制/保存/贴图/编辑/识别/翻译/上传/打开目录）；
      overlay 工具栏补 `ov_translate`（无 OCR 结果时先 OCR 再翻译，`start_translate_flow`）。
      首页的 OCR / 翻译按一次就够：`edit_last_with(LastEdit::Ocr/Translate)` 打开编辑器时
      已调用 `request_ocr` / `request_translate`，不用再点第二次。
- [x] **禁用态有原因**：`ocr::available()`（Linux 探 Tesseract，其余平台随系统）+
      `TranslatePrefs::is_configured()`；上传关闭时点上传直接跳到 设置 → 输出。
- [x] **AI 型动作不抢默认 Enter**：`Intent::default_action` 仍是 Copy；OCR / 翻译是「复制旁边的第二主按钮」。

### P1

- [x] **命名对齐**：`tab_about` / `sec_about` 都叫「关于」；侧栏宽度只有 84px，"Capture history" 会被截成
      「Capture…」，所以侧栏保留短名（「历史」「GIF」）+ hover tooltip 显示完整页面标题
      （`nav_button_with_tip`，tooltip 直接取 `history_title` / `gif_title` / `settings_title`），
      保证「侧栏 ↔ 页面标题」语义一致且不截断。
- [x] **文案从机制改结果**：`tagline` 改「截取 · 理解 · 行动」；`act_area_desc` /
      `act_long_desc` / `act_record_desc` / `act_pin_desc` / `capture_subtitle` 改为结果导向。
- [x] **相对时间可读**：`relative_age()` → 「12 秒前 / 3 分钟前 / 2 小时前」，7 语言 key `ago_seconds/minutes/hours`。
- [x] **Toast 分档**：成功 2.5s / 失败 8s，加 ✓/× 图标与手动关闭。
- [x] **点击目标**：overlay 颜色块 18 → 24px 命中区（视觉 chip 仍 18px）。
- [x] **截断可读**：`action_tile` 描述被 `…` 截断时挂全文 tooltip。
- [x] **错误色不再硬编码**：overlay 的 `Color32::from_rgb(255,120,120)` 改 `p.danger`。

### P2

- [x] **字体子集**：改完文案后重跑 `tools/subset_ui_font.py`，并新增单测
      `fonts::tests::embedded_subsets_cover_every_ui_string` 从 i18n 表反查缺字。
  脚本新增 Linux 上从 Noto Sans CJK 构建韩文子集、Hangul 优先归入 ko 面的规则。
- [x] **i18n 7 语言一次补齐**：新增 key 全部 7 列填满（宏按位置展开，漏一个就编译失败）。
- [x] **`config.example.json` 更新**：新增 `ui_prefs`（117 → 118 字段），README 双语文案同步。
- [x] **`docs/plans/` 落地**：本文件即设计文档，P0 验收点以上面的勾选项为准。

## 8.1 顺带修掉的存量 bug（不改功能语义）

- Linux 上 `tray-icon` 会因未调用 `gtk::init()` 直接 panic（改前在当前主线复现：启动即崩）；
  现在 Linux 在装托盘前初始化 GTK，失败则降级为无托盘继续运行，不再崩溃。

## 9. 未纳入本轮（M2）

- 完整自然语言命令面板、云端对话。
- accesskit 读屏器全覆盖（需要给 eframe 打开 accesskit 特性并补齐语义树）。
- 菜单/托盘项的可访问性标注。
