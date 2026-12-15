# DevClean

**AI 时代开发者的安全磁盘治理台（Safe Disk Governance for AI-Native Developers）**

> 看得懂你的代码栈与 AI Agent，敢清、能撤、不坏环境。

DevClean 是一个基于 **Rust + Tauri v2** 构建的开源开发者磁盘治理工具（Desktop GUI + CLI）。不同于激进的“一键深度清理”软件，DevClean 把**可逆性、硬保护与透明代价**作为不可妥协的工程底线。

---

## 五条安全宪章

1. **绝不直接永久删除**：默认移入同卷隔离区（支持跨盘原子移动，零拷贝），先落盘带 SHA-256 校验的批次清单再执行移动，支持整批一键撤销；确认无误后手动 Purge 才真正释放空间。
2. **L3 硬保护不可绕过**：`.git`、`.env`、IDE 配置、`state.vscdb`、`Local Storage`、`IndexedDB`、AI 会话记录与凭据由代码级硬保护，远程规则包无法削弱。
3. **不虚报释放体积**：区分“逻辑占用”与“物理去重释放体积”（针对 pnpm 硬链接做 file identity 去重），并明确告知每一项的重建代价。
4. **不提权、不杀进程**：检测到运行中应用进程锁仅阻断提示；WSL2 / Docker 等系统级占用仅做只读盘点与命令引导。
5. **零隐私上传与规则验签**：路径、项目名与文件内容永不离开本机；在线规则包强制 Ed25519 验签，规则权限升级需二次确认。

---

## Monorepo 结构

- `crates/core` (`devclean-core`)：核心领域引擎（扫描、探测、规则、同卷隔离区清理、回滚、项目与孤儿 Worktree 画像、WSL2/Docker 只读探测、Ed25519 验签）
- `crates/mcp` (`devclean-mcp`)：只读 MCP Server（JSON-RPC 2.0 over stdio），供 Claude Code / Cursor / Antigravity 等 AI Agent 调用诊断
- `apps/cli` (`devclean-cli`)：命令行工具，支持 `--json` 输出与 `devclean mcp`
- `apps/desktop` (`devclean-app`)：Tauri v2 桌面客户端宿主
- `apps/ui`：桌面端前端界面
- `skills/devclean/SKILL.md`：AI Agent Skill 定义
- `docs/`：[架构设计](docs/ARCHITECTURE.md) | [产品与商业化规划](docs/PRODUCT_STRATEGY.md)

---

## 快速开始

需要 Rust 1.85+（仓库已提供 `rust-toolchain.toml`）：

```bash
# 运行全部单元测试
cargo test --workspace

# 运行 CLI 只读扫描 / 环境探测 / 孤儿 Worktree 发现
cargo run -p devclean-cli -- scan
cargo run -p devclean-cli -- env
cargo run -p devclean-cli -- projects --worktrees-only

# 启动只读 MCP Server（供 AI Agent 接入）
cargo run -p devclean-cli -- mcp

# 启动桌面端（开发环境）
cargo run -p devclean-app
```

---

## 安全模型与许可

- 安全设计详情见 [SECURITY.md](SECURITY.md)
- 开源许可：MIT License
