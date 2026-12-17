# PinSight 完整性打磨（M3：图库能清空、能走键盘、哑掉的按钮有出路）

> Status: Implemented
> Created: 2026-12-17

## 1. 背景

M1（首页重构）、M2（可撤销删除 + 桌面惯例）、AI/MCP 落地之后，再按「微信 /
抖音 / Gmail / macOS 自带应用」这套标准量一遍，剩下的差距只剩三类：

| 用户预期 | PinSight 原状 |
| --- | --- |
| 相册能清空，且清空能后悔 | 图库没有「清空」；托盘菜单那个「清空截图历史」清的是**内存里的最近列表**，文件一个不动 |
| 相册能用键盘走 | 方向键在图库里什么都不做，Enter 也不打开；只有鼠标能点 |
| 哑掉的按钮告诉我怎么修 | Action Bar 上一个灰掉的 OCR / 翻译 / AI / 上传，只有 hover tooltip 说明原因，点了没反应 |
| 每个页面长得像同一个应用 | GIF 编辑页是 `egui::Heading` + 默认 `selectable_label` / `DragValue` / `Slider`，是唯一一个不用自家卡片与分段控件的页面 |

## 2. 目标

- 图库能清空，与删除同一条安全链路（回收站 + 10 s 撤销条 + 两步确认）。
- 图库方向键导航：`←→↑↓` 移动焦点环，`Enter` 打开，列数跟随窗口宽度。
- 灰掉的 Action Bar pill：能修的直达设置，修不了的保持惰性但 tooltip 说清楚。
- GIF 页与其它页面同一套卡片 / 分段控件 / 主按钮 / 结果卡片。

## 3. 设计

### 3.1 清空图库（`history_page`）

- 工具栏最右侧一个 `Clear all` link，与批量操作隔开（批量操作只作用于选区）。
- **两步确认**：第一下把 label 换成 `Clear all 14?` 并在旁边显示红字
  「再按一次，把 14 张截图全部移入回收站」。状态 `history_clear_armed`，
  选区变化 / 切页 / 任何一次删除都重置。
- 真删走 `delete_captures()`：移入 `data_dir/trash`，toast 带 **Undo**（10 s）
  和「去把它找回来」的完整链路。与单张/批量删除完全同一条路，不另开分支。
- 空图库不渲染那个按钮（`files.is_empty()` 早退）。

### 3.2 图库方向键导航

- `history_focus: Option<usize>`，索引进**过滤后**的列表（搜索也算）。
- 只在用户按了方向键之后才有值：`None` 表示没有键盘光标，不会抢焦点、
  不会让 Enter 误开图片。
- 列数由 `available_width` 现算：`floor((w + gap) / (tile_w + gap)).max(1)`。
- `←` / `→` 减/加 1，`↑` / `↓` 减/加一列，结果 clamp 在 `0..len-1`。
- 光标画成 accent 描边（`rect.expand(2.0)`，`StrokeKind::Outside`），
  不用底色 wash —— 那是选中（勾选）的语言，两件事不能长得一样。
- 搜索框有焦点时不拦截（`ui.memory(|m| m.focused().is_some())`）。
- 搜索框右侧一行灰字 `Arrow keys browse · Enter opens`，7 语言。

### 3.3 灰掉的 pill 有出路

`Action::settings_tab(&ActionBarState) -> Option<SettingsTab>`：

| Action | 灰掉时去哪 |
| --- | --- |
| Ocr | Output（仅当 OCR 引擎可用，缺 key / 缺配置） |
| Translate | Output |
| Ai | Ai |
| Upload | Output |

OCR 缺**引擎**（Linux 装 tesseract / macOS 无 Vision 之类）时没有设置能修，
所以那种情况返回 `None`：pill 保持惰性，只有 tooltip 解释。

`ui::action_button_dimmed()` 把「不可用」与「不可点」拆成两个参数：
dimmed 的 pill 仍然拿 `Sense::click()`，hover 时文字还是弱化色，
点下去不是执行，而是跳到上面那张表对应的 tab。

### 3.4 GIF 页

- `page_header` + `ScrollArea` + 一张 card（`section_header` → `field_row` →
  `ui::segmented` → `ui::primary_button`）。
- 操作选择从 `selectable_label` 改成 `ui::segmented`，与其它页的分段控件一致。
- 结果（成功 / 失败）改成卡片：带 ✓ / ✗ 图标，右侧「打开」link。
- `gif_input` 文案由「输入 GIF」改「GIF 文件」——卡片标题已经是「输入 GIF」，
  两行重了。
- 逻辑不变：`start_gif_job()` 是把原来的内联线程代码原样抽出来。

## 4. 文件级变更

| 文件 | 动作 | 说明 |
| --- | --- | --- |
| `src/app.rs` | modify | `history_clear_armed`、清空图库、`history_focus` 方向键导航 + 焦点环、Action Bar 灰度跳设置、GIF 页重写 + `start_gif_job()` |
| `src/ui.rs` | modify | `Action::settings_tab()`、`action_button_dimmed()`（dimmed 可点击）、`action_bar` 使用它 |
| `src/i18n.rs` | modify | 新增 5 个 key × 7 语言（`hist_clear_all*`、`hist_keys_hint`），`gif_input` 改词 |
| `assets/pinsight_ui*.ttf` | modify | 重跑 `python tools/subset_ui_font.py` |
| `CHANGELOG.md` | modify | Unreleased 段 |

## 5. 验收

- [x] `cargo fmt --all --check`
- [x] `cargo clippy --all-targets -- -D warnings`（与改前逐条 diff 为空）
- [x] `cargo test --all-targets`：313 passed / 0 failed
- [x] Xvfb 实跑：清空图库两步确认 → `6 deleted` + Undo → 点 Undo → `6 restored`
- [x] Xvfb 实跑：方向键在图库里出现焦点环、Enter 进入编辑器
- [x] Xvfb 实跑：灰掉的 OCR pill 点击后落在 设置 → 输出（引擎不可用时保持惰性）
- [x] Xvfb 实跑：GIF 页（en 9pt / zh 16pt）无裁切、与其它页同形
- [x] 16pt 中文首页 / 图库 / GIF 页无裁切、无重叠
