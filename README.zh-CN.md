<div align="center">

# DevClean

**AI 时代开发者的安全磁盘治理驾驶舱（Safe Disk Governance for AI-Native Developers）**

[English](README.md) | 简体中文

[![License: MIT](https://img.shields.io/badge/License-MIT-10B981.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](rust-toolchain.toml)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-blue.svg)](#快速开始)

<br/>

<img src="design/devclean-pro-cover.jpg" alt="DevClean Pro — AI 开发者安全磁盘治理驾驶舱" width="820" />

</div>

> **看得懂你的代码栈与 AI Agent，敢清、敢搬、能撤、不坏环境。**

DevClean 是一个基于 **Rust + Tauri v2 + React** 构建的开源开发者磁盘治理工具（Desktop 极客驾驶舱 + CLI + 只读 MCP Server）。不同于激进的黑盒清理软件，DevClean 把**可逆性、硬保护与透明代价**作为不可妥协的工程底线。

---

## 核心能力

- **开发者重资产无损搬家引擎（NTFS Directory Junction / POSIX 符号链接）**：一键将系统盘的 HuggingFace、Ollama、ModelScope、LM Studio、PyTorch、pnpm、Cargo、Rustup、uv、Gradle、Maven、NuGet、Go mod、Conda、Android SDK、Xcode `DerivedData`、`CoreSimulator`、VS Code / Cursor 工作区无损迁至 D/E 盘或外接 SSD，免 UAC、零数据丢失、带 SHA-256 校验清单与**一键回迁**。
- **高密度极客驾驶舱 UI**：暗黑曜石精密仪表盘，集成 **Orbital HUD 实时水位表**、**无损联接数据流管线**、**`Ctrl+K` 极客指令面板**、**近 30 天本地趋势曲线**与滑出式规则设置抽屉，零外部 CDN、严格离线 CSP。
- **L1 / L2 / L3 硬分级与同卷隔离区**：默认移入同卷隔离区（毫秒级原子移动，零拷贝），先落盘 SHA-256 清单再移动；支持整批撤销，确认后手动输入 `PURGE` 才永久释放。
- **AI Agent 只读 MCP Server**：内置 5 个严格只读 MCP 工具（`devclean_scan_summary`、`devclean_list_ai_bloat`、`devclean_inspect_projects`、`devclean_probe_environments`、`devclean_inspect_migration`），供 Claude Code / Cursor / Antigravity 直接诊断。
- **系统托盘轻量驻留与低空间哨兵**：关闭窗口可选最小化到托盘后台守护，定时只读巡检系统盘水位，低于阈值温和提醒、绝不静默删文件。
- **脱敏 AI 磁盘体检战报卡**：一键导出不含任何用户名与路径的高清 PNG 战报图或 CLI 文本战报（`devclean report`）。

---

## 五条安全宪章

1. **绝不直接永久删除**：所有清理必经同卷隔离区与 SHA-256 清单，支持整批一键撤销。
2. **L3 硬保护不可绕过**：`.git`、`.env`、IDE 配置、`state.vscdb`、AI 会话记录、Skills、`CLAUDE.md`、`AGENTS.md`、`mcp.json` 与凭据由代码级硬保护，远程规则包无法削弱。
3. **不虚报释放体积**：区分逻辑占用与物理去重释放体积（针对 pnpm 硬链接做 file identity 去重），并明示重建代价。
4. **不提权、不杀进程**：检测到运行中进程锁只拦截并提示；WSL2 / Docker 仅做只读盘点与命令引导。
5. **零隐私上传与规则验签**：路径、项目名与文件内容永不离开本机；在线规则包强制 Ed25519 验签。

---

## 快速开始

### 直接下载安装包
前往 **[GitHub Releases](https://github.com/paulloo/devclean/releases)** 下载 Windows（`.msi` / `.exe`）、macOS Universal（`.dmg`）、Linux（`.AppImage`）或独立 CLI 可执行文件。

### 从源码构建
需要 Rust 1.85+ 与 Node.js 20+：

```bash
# 运行全部单元测试
cargo test --workspace

# 打包 React 前端驾驶舱
npm --prefix apps/ui install
npm --prefix apps/ui run build

# 启动桌面端驾驶舱
cargo run -p devclean-app
```

### 常用 CLI 命令

```bash
# 扫描多盘水位与可无损搬家重资产 / 执行搬家 / 一键回迁
devclean migrate list
devclean migrate run hf_cache --to D:
devclean migrate rollback <migration_id>

# 只读扫描 / WSL2 & Docker 探测 / 孤儿 Worktree / 生成脱敏战报
devclean scan
devclean env
devclean projects --worktrees-only
devclean report

# Pro 深度治理：跨平台侦测重复存储的 64MB+ 本地大模型权重（GGUF / Safetensors）
devclean dedup

# 离线 Ed25519 Pro / Team 授权管理
devclean license status
devclean license activate "<DEVCLEAN-...>"

# 启动只读 MCP Server（供 Claude Code / Cursor / Antigravity 接入）
devclean mcp
```

---

## 版本对比与 Pro 离线授权 {#pro}

DevClean 采用透明的 **Open-Core** 模式：核心安全引擎、L1/L2/L3 清理、同卷隔离区回滚、17 类预置无损搬家、CLI 与只读 MCP 永久开源免费（MIT）。

| 能力 | 社区版（永久免费 · MIT） | Pro 专业版（¥99 / $29 买断） | Team 团队版（¥399 / $79 席位/年） |
| :--- | :---: | :---: | :---: |
| L1/L2/L3 安全清理与同卷隔离区回滚 | 完整包含 | 完整包含 | 完整包含 |
| 17+ 预置开发者/AI 重资产无损搬家 | 完整包含 | 完整包含 | 完整包含 |
| CLI、只读 MCP Server 与脱敏战报卡 | 完整包含 | 完整包含 | 完整包含 |
| **同模型多份重复权重侦测（完整路径）** | 仅汇总体积 | **完整解锁** | **完整解锁** |
| **自定义任意目录无损搬家** | — | **完整解锁** | **完整解锁** |
| **Windows + macOS 多设备授权** | 单机 | **最多 3 台设备** | **按席位授权** |
| **100% 离线 Ed25519 验签（免登录）** | — | **完整包含** | **完整包含** |
| **企业自签名规则源与审计导出** | — | — | **完整包含** |

- **买断制承诺**：Pro 含 1 年持续更新，到期后历史版本**永久可用**，无强制订阅。
- **激活方式**：打开 DevClean → 左下角「规则库 / 设置」→ 在「Pro / Team 离线授权」粘贴 `DEVCLEAN-...` 授权码点击「激活」（纯离线验签）。
- **退款与支持**：支持 **14 天无理由退款**，发送订单号至 **license@dabang.dev** 即可办理。

---

## Monorepo 结构

- `crates/core` (`devclean-core`)：核心引擎（扫描、无损搬家、同卷隔离区、重复大模型侦测、孤儿 Worktree、WSL2/Docker 探测、本地趋势、Ed25519 验签）
- `crates/mcp` (`devclean-mcp`)：只读 MCP Server（JSON-RPC 2.0 over stdio，5 个诊断工具）
- `apps/cli` (`devclean-cli`)：命令行工具（支持 `--json`、`migrate`、`dedup`、`report`、`license`、`mcp`）
- `apps/desktop` (`devclean-app`)：Tauri v2 桌面端宿主（含系统托盘与低空间哨兵）
- `apps/ui`：零外部 CDN、严格 CSP 的 React 18 + Vite 6 + TypeScript 驾驶舱前端
- `services/license-worker`：Cloudflare Worker 自动签发 Ed25519 离线授权码服务（兼容 Creem / Gumroad / 爱发电）
- `skills/devclean/SKILL.md`：AI Agent Skill 定义
- `docs/`：[架构设计](docs/ARCHITECTURE.md) | [产品与商业化规划](docs/PRODUCT_STRATEGY.md) | [安全白皮书](SECURITY.md)

---

## 许可协议

MIT License — 详见 [LICENSE](LICENSE) 与 [SECURITY.md](SECURITY.md)。
