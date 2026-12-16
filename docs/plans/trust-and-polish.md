# PinSight 体验打磨（M2：可撤销的删除 + 桌面惯例）

> Status: Implemented
> Created: 2026-12-16

## 1. 背景

M1（首页重构）和 AI/MCP 落地后，产品能力已经齐全。继续用「微信 / 抖音 / Gmail /
macOS 自带应用」这套尺子量一遍，剩下的差距不再是功能缺失，而是**桌面软件的
基本预期**：

| 用户预期（微信 / Gmail / macOS） | PinSight 原状 |
| --- | --- |
| 删掉的东西还能找回来 | 「删除所选」一次点击，40 个文件直接 `remove_file`，不可恢复，连确认都要按两次才有保护 |
| 相册按时间分组 | 168px 缩略图平铺，倒序但没有日期分割，「昨天」和「上个月」挨在一起 |
| 点图片 = 打开这张图 | 点缩略图是**贴到屏幕上**，而 README 写的「回到标注器」只能右键 |
| 应用自己的窗口有快捷键 | 只有全局热键，主窗口里换页必须用鼠标 |
| 图片能拖进来 | 系统已经把路径给了我们，代码里从没读过 `dropped_files` |
| 窗口大小会被记住 | 每次启动都回到 900×660，图库一多就挤 |
| 空状态给出下一步 | 空图库是一行灰字（首页 M1 已改，图库页没跟上） |

## 2. 目标

补齐这些**桌面惯例**，不改任何已有能力。验收口径：

- 删除可撤销，撤销窗口足够长（10 s，与 Gmail 的 undo bar 一致）。
- 图库按日期分组，单击进编辑器，贴图/删除降到 hover 才出现的角标按钮。
- 主窗口有自己的快捷键，且在被搜索框占用焦点时仍然可用。
- 拖图片文件进窗口能打开；非图片给出原因。
- 窗口尺寸跨会话记住，越界值 clamp，脏数据退回默认。
- 所有新文案进 7 语言表 + 字体子集；无新增 clippy 警告。

## 3. 设计

### 3.1 回收站（`src/trash.rs`，新增）

```
data_dir/trash/<原文件名>      # 放在 data_dir 下，不污染 save_dir
```

- `move_to_trash(path, dir)`：`rename` 优先（同卷原子），跨卷退化为 copy + remove。
  重名不覆盖，取 `-1` / `-2` 后缀。
- `restore(trash_path, original)`：原目录被删了就重建；目标被占也取空位。
- `prune(dir, PRUNE_AGE=7d)`：启动时清理，防止无限增长。这是「几分钟的安全网」，
  不是第二图库。

Toast 侧：`Toast` 增加 `undo: Option<ToastUndo>`，其中 `ToastUndo` 携带
`Vec<(垃圾桶路径, 原路径)>`。状态栏在消息与关闭之间插入「撤销」按钮；
点击后 `undo_delete` 逐个还原并汇报「N 张已恢复 / 恢复失败」。

### 3.2 Toast 生命周期分档

| 类型 | 时长 |
| --- | --- |
| 普通成功确认 | 2.5 s |
| 带「撤销」 | **10 s** |
| 错误 | 8 s |

2.5 s 只够「看一眼」，不够「发现按钮 → 决定 → 点」；Gmail 的 undo bar 大约 10 s。

### 3.3 图库（`history_page`）

- `HistoryBucket`：Today / Yesterday / ThisWeek / ThisMonth / Older，按**本地日历日**
  切分（23:59 和 00:01 要分到不同组）。`history_bucket()` 是纯函数，4 个单测。
- 分组标题只在多于一个分组时出现，避免只有一组时多一行噪音。
- 缩略图单击 = 打开编辑器；左上角仍是勾选框；右上角 hover 出「贴图 / 删除」角标。
  三者命中区互斥（沿用原有「carve out」写法）。
- hover tooltip 显示文件名 + 相对时间。
- `relative_age` 补 `ago_days`：超过 24 h 不再显示「1080 小时前」。
- 空状态改成与「贴图」页同形的卡片（图标 + 标题 + 说明 + 主按钮）。
- 搜索无结果时给「清除搜索」链接。

### 3.4 窗口快捷键

`handle_window_keys`（只在主窗口有焦点时跑）：

| 键 | 行为 |
| --- | --- |
| `Ctrl+1…5` / `Cmd+1…5` | 截图 / 历史 / 贴图 / GIF / 设置 |
| `Ctrl+F` / `Cmd+F` | 跳历史页并聚焦搜索框 |

- 用 `Modifiers::COMMAND`，egui 自动区分 Ctrl / Cmd。
- 搜索框有焦点时**不拦截**（浏览器里 `Ctrl+1` 也是切标签页）；弹模态时拦截。
- 模态清单：截图 overlay、取色器、窗口选择器、裁剪对话框、配置迁移、
  历史页重命名、贴图分组重命名、二维码生成器、热键录制 / 应用键录制。
- `focus_history_search` 一次性标志：按键时搜索框还没被画出来，得下一帧再 `request_focus`。

### 3.5 拖放

`handle_dropped_files` 读 `i.raw.dropped_files[].path()`，取第一个
`is_image_file()` 命中的路径丢给 `edit_history_file`；一个都没有就 toast 说明原因。
已有会话在跑时直接拒绝，不覆盖。

### 3.6 窗口尺寸

`ui_prefs.window_size: Option<[f32; 2]>`（`#[serde(default)]` 兼容旧配置）。

- 每帧采样 `viewport().inner_rect`，`on_exit` 里比较后写入（不在拖动时逐像素写盘）。
- `restored_window_size()`：clamp 到 720×520 … 3840×2400；0 / 负数 / NaN / Inf 返回
  `None`（退回 900×660 默认值）。
- `main.rs` 用它设 `with_inner_size`。

### 3.7 顺手修的存量问题

- 最近截图卡片的 `path` / `×` 是两个硬编码英文 glyph，7 语言里都不可翻译 →
  改成有 tooltip 的图标按钮 + 本地化的忽略按钮。
- 图库页搜索无结果时除了提示没有任何出路。

## 4. 文件级变更

| 文件 | 动作 | 说明 |
| --- | --- | --- |
| `src/trash.rs` | create | 回收站：move_to_trash / restore / prune / dir + 5 单测 |
| `src/app.rs` | modify | Toast.undo、delete_captures / undo_delete、图库分组 + hover 动作、handle_window_keys、handle_dropped_files、窗口尺寸采样与持久化 + 4 单测 |
| `src/config.rs` | modify | `UiPrefs::window_size`、`WINDOW_MIN/MAX`、`restored_window_size` + 4 单测 |
| `src/main.rs` | modify | 启动时用记住的窗口尺寸；`mod trash` |
| `src/i18n.rs` | modify | 新增 12 个 key × 7 语言 |
| `assets/pinsight_ui*.ttf` | modify | 重跑 `tools/subset_ui_font.py` |
| `config.example.json` | modify | `ui_prefs.window_size: null` |
| `README.md` / `README.zh-CN.md` | modify | 窗口快捷键小节、图库/拖放/撤销说明 |
| `CHANGELOG.md` | modify | Unreleased 段落 |

## 5. 验证

- `cargo fmt --all --check` 通过。
- `cargo clippy --all-targets` 与基线**逐条 diff 为空**（无新增警告）。
- `cargo test --all-targets`：**全绿**（无失败项）。此前那两条与环境相关的失败已修：
  - `decorate::tests::watermark_text_renders_pixels` 不是测试问题，是产品缺陷：文字着色器
    的兜底字体只列了 Arial / Segoe UI / DejaVu / Tahoma，机器上一个都没有时
    `resolve_path()` 返回 `None`，水印和文字标注就**静默不渲染**。现在兜底表补了
    Liberation / FreeSans / Noto Sans / WenQuanYi，并再挂一份编译进二进制的内嵌 UI 子集
    做最后一道；同时字体从「一个面」变成「一条链」，系统面只有拉丁字形时中文水印照样能画。
  - `autorun::tests::upload_then_copy_link_uses_one_upload` 依赖剪贴板，无显示服务器的
    box（CI 容器、ssh）会因 X11 报错而失败，现仅在剪贴板可用时断言「已复制」。
- Xvfb 实跑（openbox + xdotool 驱动）逐项确认：Ctrl+1/2/3/4/5 切页、Ctrl+F 聚焦搜索、
  图库日期分组、hover 角标、删除 → Undo toast（10 s）→ 恢复「1 restored」、
  空状态卡片（中英）、设置 → 应用内快捷键的窗口快捷键列表、
  窗口尺寸改变后重启回到 1150×820。
