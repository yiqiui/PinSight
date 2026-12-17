# PinSight 版本号规则

本项目遵循 [Semantic Versioning 2.0.0](https://semver.org/lang/zh-CN/)（SemVer），并配合 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 维护变更记录。

## 版本格式

`vMAJOR.MINOR.PATCH`（Git tag / GitHub Release）  
`MAJOR.MINOR.PATCH`（`Cargo.toml` 的 `[package].version`，为唯一版本源）

示例：`v0.1.4` / `0.1.4`

## 何时递增

> 原则：**不是每个提交都改版本号**。日常开发只写入 `CHANGELOG.md` 的 `[Unreleased]`；只有在“准备发布”时才提升版本号。

### 0.x 阶段（当前阶段）

项目尚未承诺稳定 API/配置兼容，按下列规则递增：

| 变更类型 | 递增 | 示例 |
|---|---:|---|
| 新功能、明显的交互/行为变化、配置语义变化、可能影响现有使用方式的调整 | `MINOR`（`0.x.0`） | 新增截图模式、MCP 新动作、热键/配置行为调整、录制能力增强 |
| Bug 修复、兼容性修复、性能/安全修补、文档/CI/构建/发布链路修复（不新增用户功能） | `PATCH`（`0.0.x`） | 修复后台热键无响应、修复贴图缩放、修复同步/CI 问题 |

> `0.x` 阶段允许在 `MINOR` 中包含不兼容变更，但必须在 CHANGELOG 中明确标注 **Breaking/Changed** 与迁移说明。

### 1.0.0 及以后

| 变更类型 | 递增 | 示例 |
|---|---:|---|
| 不兼容变更：配置/数据格式不兼容、移除或破坏既有命令/行为/默认语义 | `MAJOR`（`x.0.0`） | 配置键改名且无兼容、MCP action 契约破坏性变更 |
| 向后兼容的新功能 | `MINOR`（`x.y.0`） | 新增标注工具、新增上传目标 |
| 向后兼容的问题修复/小改进 | `PATCH`（`x.y.z`） | 崩溃修复、边界条件修复、性能优化 |

## 发布流程（与现有 CI/Release 对齐）

发版时在同一个提交中完成以下变更（由 `main` push 触发 release 工作流）：

1. 更新 `Cargo.toml` 的 `[package].version`（唯一源）。
2. 同步版本号到：
   - `Cargo.lock`（`pinsight` 包版本）
   - `README.md` / `README.zh-CN.md` 的版本徽章
   - `packaging/windows/pinsight.iss` 的 `AppVersion`
3. 更新 `CHANGELOG.md`：
   - 将 `[Unreleased]` 中本次发布内容整理到新章节 `## [X.Y.Z] - YYYY-MM-DD`
   - 保留空的 `[Unreleased]`（可选，但推荐）
4. 提交信息建议：`chore(release): bump version to vX.Y.Z`
5. 推送到 `main`：
   - 版本号**未变化**：release 工作流就地替换该版本 Release 的资产（不新建 Release/tag）
   - 版本号**已提升**：release 工作流创建新 Release/tag 并发布资产

> release 工作流会校验：Cargo.toml / README 徽章 / Inno Setup 版本一致，且 `CHANGELOG.md` 存在对应 `## [X.Y.Z]` 章节；不满足会直接失败。

## CHANGELOG 编写约定

- 日常 PR/提交：把用户可感知的变化写入 `[Unreleased]` 对应分类（`Added/Changed/Fixed/Removed/Security`）。
- 发版时：把 `[Unreleased]` 归档为版本章节，描述“用户能感知到的变化”，不要只写内部提交名。
- 同步/CI/构建类改动：若不发版则只留在 `[Unreleased]`；若随版本发布则归入该版本的 `Changed/Fixed`。

## 提交信息建议（可选但推荐）

推荐使用 Conventional Commits，便于回顾与生成发布说明：

- `feat:` -> 通常对应 `MINOR`
- `fix:` -> 通常对应 `PATCH`
- `docs:` / `ci:` / `build:` / `refactor:` / `test:` / `chore:` -> 通常不单独发版；随下一次发布进入对应版本
- 破坏性变更：在正文或 footer 标注 `BREAKING CHANGE:`，并按 0.x/1.x 规则提升版本

## 快速判定

- “用户能用到的新能力” -> 发版时升 `MINOR`（0.x 阶段）
- “只修坏的/让它更稳” -> 发版时升 `PATCH`
- “旧用法必须改” -> `1.0+` 升 `MAJOR`；`0.x` 升 `MINOR` 并写明 Breaking/迁移
- “只是 CI/文档/内部重构，没准备发布” -> 不改版本号，只记 `[Unreleased]`
