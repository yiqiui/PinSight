# PinSight AI 时代界面优化（M1）

> Status: In Progress (M1 first pass landed)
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
