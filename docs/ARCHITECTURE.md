# DevClean Monorepo 架构设计

> **架构目标**：用单一 Rust Workspace 统一承载 Desktop GUI、CLI、以及后续的 MCP Server / 规则包生态；保证所有安全不变量沉淀在无 UI 依赖的 `crates/` 层，可独立单元测试、跨平台演进与 Open-Core 分发。

---

## 1. Monorepo 目录布局

```text
devclean/
├── Cargo.toml                  # Workspace 根配置、依赖版本锁、统一 lints 与 release profile
├── rust-toolchain.toml         # 锁定 Rust 工具链（stable + rustfmt + clippy）
├── README.md                   # 产品定位与快速开始
├── SECURITY.md                 # 安全宪章与威胁模型
├── docs/
│   ├── ARCHITECTURE.md         # 本文档：Monorepo 分层与核心机制
│   └── PRODUCT_STRATEGY.md     # 产品战略、AI 治理规划与商业化方案
├── crates/                     # 可复用领域库（严禁依赖 GUI/CLI 框架）
│   ├── core/                   # devclean-core：扫描、规则、隔离区清理、回滚、项目画像、验签
│   ├── rules/                  # (P1 规划) 独立声明式规则 Schema 与社区规则包构建
│   └── mcp/                    # (P1 规划) 只读 MCP Server，供 AI Coding Agent 调用
├── apps/                       # 可交付应用层（仅做协议适配、参数解析与视图绑定）
│   ├── desktop/                # devclean-app：Tauri v2 桌面端宿主
│   ├── cli/                    # devclean-cli：命令行与自动化入口
│   └── ui/                     # 桌面端前端界面（零构建静态资产，支持平滑升级）
├── design/                     # 交互原型与视觉稿
└── .github/workflows/
    └── ci.yml                  # 自动化 test / clippy / fmt
```

---

## 2. 依赖方向与分层红线

```mermaid
flowchart TD
    UI["apps/ui (WebView UI)"] --> Desktop["apps/desktop (Tauri IPC)"]
    CLI["apps/cli (Clap CLI)"] --> Core["crates/core (devclean-core)"]
    Desktop --> Core
    MCP["crates/mcp (P1 只读 MCP)"] -.-> Core
    Core --> Rules["crates/rules (P1 规则 Schema)"]
```

- **严格单向依赖**：`apps/*` 只能依赖 `crates/*`，`crates/core` 永远不依赖 `tauri` 或 `clap`。
- **统一门面（Facade）**：所有外部入口（Tauri IPC Commands、CLI、未来 MCP）只能通过 `devclean_core::AppService` 发起业务操作，不得绕过安全校验直接访问底层文件系统。
- **Workspace 级质量约束**：根 `Cargo.toml` 通过 `[workspace.lints]` 强制 `unused_must_use = "deny"`、`unsafe_op_in_unsafe_fn = "warn"` 和 Clippy 检查。

---

## 3. 核心安全机制：同卷隔离区（Per-Volume Quarantine）

### 问题背景
在 Windows 环境下，开发者常将代码仓库放在 `D:\`、`E:\` 等数据盘，而 `AppData` 位于 `C:\`。标准 `fs::rename` 无法跨卷移动，直接拷贝又会导致大体积 `node_modules` 清理缓慢且占用双倍磁盘空间。

### 解决方案
1. **卷根解析（`platform::volume_root`）**：识别驱动器盘符（`D:\`）、长路径（`\\?\D:\...`）及 UNC 共享根（`\\server\share\`），通过 `same_volume` 判断目标路径与默认隔离区是否同卷。
2. **动态隔离根（`CleanService::quarantine_root_for`）**：
   - 同卷目标：继续使用 `<data_dir>\quarantine\<batch_id>\`（完全兼容旧批次）。
   - 跨卷目标：在目标卷根自动建立 `<volume_root>\.devclean-quarantine\<batch_id>\`，保证 `fs::rename` 始终为**原子、零拷贝、毫秒级**操作。
3. **防二次扫描**：`.devclean-quarantine` 已写入 `rules::is_protected_component` 全局保护列表，扫描器与项目发现器永远跳过隔离区。
4. **多卷安全门（`CleanService::is_valid_quarantine_path`）**：
   - `restore_batch` 与 `purge_batch` 执行前，必须逐项验证 manifest 中的 `quarantined_path` 是否严格位于合法隔离根子目录内（拒绝 `..` 路径穿越、拒绝 `<batch_id>evil` 前缀欺骗、拒绝任意外部路径）。
   - `purge_batch` 仅删除校验通过的精确批次隔离根，并在跨卷 `.devclean-quarantine` 变空时自动清理空目录。

---

## 4. 演进路线（从单机 Windows 到跨平台 AI 治理台）

- **P0**：Monorepo 落地、同卷隔离区、AI Agent & 本地模型规则组、WSL2/Docker 只读探测。
- **P1**：拆出 `crates/mcp`（只读 MCP Server）与 `skills/devclean/SKILL.md`，接入孤儿 Git Worktree 与本地趋势快照。
- **P2**：基于 `platform.rs` 预留的 `#[cfg(not(windows))]` 适配层补齐 macOS / Linux 支持与发布流水线。
