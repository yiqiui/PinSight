# PinSight AI 解读 + MCP 完善

> Status: Implemented
> Created: 2026-12-16

## 1. 背景

Issue #1 收尾时的追问：「其中的 ai 和 mcp 功能呢，实现了吗，怎么设置也没有相关的设置的」。

核对代码后的结论：

- **MCP 只是「半个」**：`src/mcp.rs` 有一个能用的 stdio server（10 个工具），但
  `config.mcp_enabled` 是**保留字段**（README 明写"是否启动 MCP 由 `--mcp` 决定"），
  设置页没有任何入口 —— 用户找不到开关，也无法在不开命令行参数的情况下让客户端连上。
- **AI 完全缺失**：仓库里没有视觉模型调用，没有相关设置项，覆盖层工具栏和首页 Action Bar
  都没有「问模型」的入口。

## 2. 目标

1. 让 AI 能力**存在且可配置**：任何 OpenAI 兼容的视觉端点都能用，不绑定厂商。
2. 让 MCP 从「只有 `--mcp`」变成**能在设置页开关、能两种传输**的东西。
3. 三端一致（mac / win / linux，linux x86 + arm）：全部走纯 Rust、纯 HTTP，无平台专属依赖。
4. 所有既能功能不回归；不引入 WebView、不引入 async runtime、不引入 SDK。

## 3. 设计

### 3.1 数据模型（`src/config.rs`）

```rust
pub struct AiPrefs {          // 新增，#[serde(default)] 兼容旧配置
    pub enabled: bool,        // 默认 false
    pub base_url: String,     // "https://api.openai.com/v1"
    pub api_key: String,      // 本地端点可为空
    pub model: String,        // "gpt-4o-mini"
    pub prompt: String,       // 留空 = 内置默认指令
    pub max_tokens: u32,      // 512
    pub max_side: u32,        // 1280，上传前缩放的最长边
    pub timeout_secs: u32,    // 60
    pub include_ocr: bool,    // true
}

pub mcp_enabled: bool,        // 从「保留字段」变成真开关
pub mcp_http_enabled: bool,   // 新增
pub mcp_http_port: u16,       // 新增，默认 8712
```

`AiPrefs::is_configured()` / `blocked_reason()` 决定 UI 上的可用性与禁用原因，
契约与已有的 `TranslatePrefs::is_configured()` 保持一致。

### 3.2 AI 客户端（`src/ai.rs`，新文件）

- 一次 `POST {base}/chat/completions`，`messages[1].content` 是
  `[text, image_url]` 两段，标准 OpenAI 视觉消息格式。
- `is_local_endpoint()`：`127.0.0.1` / `localhost` / `::1` 时不需要 API key（Ollama、LM Studio）。
- `fit_within()` + `prepare_image()`：按 `max_side` 等比缩小；PNG 超过 3 MiB 回退 JPEG。
- `parse_response()`：同时吃 `content` 为字符串和分段数组两种形态；把端点的 `error.message`
  透出，而不是报一个空答案。
- 错误分级：`config` / `key` / `url` / `network` / `response` / `image`，UI 侧
  `ai_error_text()` 本地化，CLI / MCP 直接给 `TAG: 详情`。
- `PRESETS`：OpenAI / OpenRouter / 通义千问 VL / GLM-4V / Ollama / 自定义，供设置页下拉。

### 3.3 入口（四处，共用一份客户端）

| 入口 | 代码位置 | 行为 |
|---|---|---|
| 覆盖层工具栏 `AI` pill | `overlay.rs` `start_ai` / `show_ai_panel` | 分析选区（无选区 = 整图），结果面板：回答 / 复制 / 重新提问 |
| 首页 Action Bar `AI` | `ui.rs` `Action::Ai` + `app.rs` `LastEdit::Ai` | 打开编辑器并自动开始分析（`request_ai`） |
| CLI | `cli.rs` `run_ai` | `pinsight ai <图片> [--prompt] [--model] [--json]` |
| MCP | `mcp.rs` `ai_analyze` | 客户端传图片 + 可选 `prompt` / `ocr_text`，端点密钥用 PinSight 自己的配置 |

禁用态一律「置灰 + hover 说明原因」，与 OCR / 翻译 / 上传同一契约。
`Intent::default_action` 仍是 Copy —— AI 不抢 Enter。

### 3.4 MCP（`src/mcp.rs`）

- 抽出 `Server { ui_tx, save_dir, requests, headless, wake }`，`handle_message` 统一处理
  单条 JSON-RPC，`handle_body` 处理「单条 or 批量」；stdio 与 HTTP 共用同一个实现，
  工具列表不可能抄歪。
- **stdio**：`--mcp` 或 `config.mcp_enabled` 启动。
- **HTTP**：`start_http()` 只绑 `127.0.0.1`，`POST /mcp`（JSON-RPC 2.0 + 批量）、
  `GET /health`、`OPTIONS`（CORS 预检）、请求体 32 MiB 上限、可 `stop()` 停止
  （设置页开关即时生效，无需重启）。
- **`wake` 钩子**：GUI 空闲时不会主动重绘，MCP 请求会一直躺在 channel 里等到超时；
  `Server::wake` 让每个请求先 `ctx.request_repaint()` 再阻塞等回复。
- **`headless`**：`pinsight mcp-http` 无窗口运行时，需要 GUI 的工具（截图/贴图/录屏/get_status）
  立刻返回明确错误，`ocr_image` / `ai_analyze` / `long_screenshot` 照常工作。
- 新工具 `ai_analyze`；工具数 10 → 11。

### 3.5 设置页

新增 **设置 → AI** 标签（位于「更新」与「关于」之间），两张卡：

- **AI 分析**：启用 / 服务商预设 / API 地址 / API 密钥 / 模型 / 指令 / 回答长度 /
  图片最长边 / 超时 / 附带 OCR 文字 + **测试连接**（发一张 64×64 生成图，只为验证端点可用）。
- **MCP 服务**：随界面启动 stdio 开关、HTTP 开关、端口、实时状态行、
  已暴露工具数、复制客户端命令、两段说明。

「关于」页增加 MCP（两种传输的实时状态）与 AI 两行。

### 3.6 兼容与回归

- 旧 `config.json` 没有 `ai` 块：`#[serde(default)]` 填默认值，有单测守。
- `config.example.json` 118 → 121 字段，有单测解析整份示例配置。
- 新增 i18n key 7 语言全部填满（宏按位置展开，漏一个即编译失败）；
  字体子集重跑（新增 21 个字形）。
- 首页 hero / tiles / 覆盖层现有按钮一律不动，AI 是「新增一格」。

## 4. 验证

| 项 | 方式 | 结果 |
|---|---|---|
| 编译 | `cargo check --all-targets` | 通过 |
| 格式 | `cargo fmt --all --check` | 通过 |
| Lint | `cargo clippy --all-targets` | 32 条，与改动前基线持平（新代码 0 条） |
| 单测 | `cargo test --all-targets` | 286 passed / 0 failed（新增 30 个） |
| AI 客户端 | 本地 mock `/chat/completions`：正常 / 401 / 不可达 / 图片缩放 / JPEG 回退 | 全部通过 |
| MCP stdio | `pinsight --mcp` 管道喂 NDJSON | 11 工具 + initialize 正确 |
| MCP HTTP | 真 socket：`/health`、`/mcp`、批量、通知 202、坏 JSON 400、404、端口占用报错 | 全部通过 |
| 设置页 | Xvfb + xdotool 实跑截图：AI 标签 9 项、MCP 卡、测试连接成功态、开关即时生效、关于页 | 逐张看过 |
| CLI | `pinsight ai`（正常 / 错 key / 未启用 / 不可达）、`pinsight mcp-http` | 全部通过 |

## 5. 三端支持

无平台专属代码：HTTP 走 `reqwest`（已有依赖），HTTP server 走 `std::net`，
图片编解码走 `image`（已有依赖）。mac / win / linux 与 linux arm 的差异仅是
`cfg` 门控的既有模块，本轮未触碰。macOS 交叉编译需 Apple C 工具链，
本地 Linux 环境无法执行，留待 CI 的 macOS job 确认。

## 6. 风险

- **`api_key` 存在 `config.json` 明文**：与本项目 `translate.key`、`upload` token 处理一致；
  没有引入系统钥匙串（三端实现差异大，会引入平台依赖）。
- **HTTP 端点在回环上是免鉴权的**：任何本机进程都能调用截图/贴图工具。
  这与「本机进程本来就能读屏」一致，且已明确只绑 `127.0.0.1`、设置页写明「不对外暴露」。
- **一次请求的耗时**：模型可能要几秒到几十秒；UI 全程在工作线程上，不阻塞重绘，
  已在面板上给「思考中…」。
