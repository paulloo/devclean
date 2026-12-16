<p align="left">
  <img src="design/logo.svg" alt="DevClean Logo" width="64" height="64" />
</p>

# DevClean

**AI 时代开发者的安全磁盘治理驾驶舱（Safe Disk Governance for AI-Native Developers）**

> 看得懂你的代码栈与 AI Agent，敢清、敢搬、能撤、不坏环境。

DevClean 是一个基于 **Rust + Tauri v2** 构建的开源开发者磁盘治理工具（Desktop Cockpit + CLI + Read-Only MCP Server）。不同于激进的黑盒清理软件，DevClean 把**可逆性、硬保护与透明代价**作为不可妥协的工程底线。

---

## 核心能力

- **开发者重资产无损搬家引擎（NTFS Directory Junction）**：一键将 C 盘的 HuggingFace、Ollama、ModelScope、LM Studio、PyTorch、pnpm、Cargo、Rustup、uv、Gradle、Maven、NuGet、Go mod、Conda、Android SDK、VS Code / Cursor 工作区无损迁至 D/E 盘，免 UAC、零数据丢失、带 SHA-256 校验清单与一键回迁。
- **高密度极客驾驶舱 UI**：暗黑曜石精密仪表盘，集成 **Orbital HUD 双环实时水位计**、**NTFS Junction 实时数据流管线**、**`Ctrl+K` 极客指令面板**、**近 30 天本地趋势曲线**与滑出式规则设置抽屉。
- **L1 / L2 / L3 硬分级与同卷隔离区**：默认移入同卷隔离区（毫秒级原子移动，零拷贝），先落盘 SHA-256 清单再移动；支持整批撤销，确认后手动 `PURGE` 才永久释放。
- **AI Agent 只读 MCP Server**：内置 5 个严格只读 MCP 工具（`devclean_scan_summary`、`devclean_list_ai_bloat`、`devclean_inspect_projects`、`devclean_probe_environments`、`devclean_inspect_migration`），供 Claude Code / Cursor / Antigravity 直接诊断。
- **脱敏 AI 磁盘体检战报卡**：一键导出不含任何用户名与路径的高清 PNG 战报图或 CLI 文本战报（`devclean report`）。

---

## 五条安全宪章

1. **绝不直接永久删除**：所有清理必经同卷隔离区与 SHA-256 清单，支持整批一键撤销。
2. **L3 硬保护不可绕过**：`.git`、`.env`、IDE 配置、`state.vscdb`、AI 会话记录、Skills 与凭据由代码级硬保护，远程规则包无法削弱。
3. **不虚报释放体积**：区分逻辑占用与物理去重释放体积（针对 pnpm 硬链接做 file identity 去重），并明示重建代价。
4. **不提权、不杀进程**：检测到运行中进程锁只拦截并提示；WSL2 / Docker 仅做只读盘点与命令引导。
5. **零隐私上传与规则验签**：路径、项目名与文件内容永不离开本机；在线规则包强制 Ed25519 验签。

---

## Monorepo 结构

- `crates/core` (`devclean-core`)：核心引擎（扫描、无损搬家引擎、同卷隔离区、项目与孤儿 Worktree、WSL2/Docker 只读探测、本地趋势、Ed25519 验签）
- `crates/mcp` (`devclean-mcp`)：只读 MCP Server（JSON-RPC 2.0 over stdio，5 个诊断工具）
- `apps/cli` (`devclean-cli`)：命令行工具（支持 `--json`、`migrate`、`report`、`mcp`）
- `apps/desktop` (`devclean-app`)：Tauri v2 桌面客户端（已配置 Windows MSI / NSIS 打包）
- `apps/ui`：零外部 CDN、严格 CSP 的极客驾驶舱前端
- `video/`：基于 Stitch 设计稿构建的 Remotion 产品演示视频工程
- `skills/devclean/SKILL.md`：AI Agent Skill 定义
- `docs/`：[架构设计](docs/ARCHITECTURE.md) | [产品与商业化规划](docs/PRODUCT_STRATEGY.md)

---

## 快速开始

需要 Rust 1.85+（仓库已提供 `rust-toolchain.toml`）：

```bash
# 运行全部单元测试
cargo test --workspace

# 扫描 C/D 盘与可无损搬家重资产 / 执行搬家 / 一键回迁
cargo run -p devclean-cli -- migrate list
cargo run -p devclean-cli -- migrate run hf_cache --to D:
cargo run -p devclean-cli -- migrate rollback <migration_id>

# 只读扫描 / 环境探测 / 孤儿 Worktree / 生成脱敏战报
cargo run -p devclean-cli -- scan
cargo run -p devclean-cli -- env
cargo run -p devclean-cli -- projects --worktrees-only
cargo run -p devclean-cli -- report

# 启动只读 MCP Server（供 AI Agent 接入）
cargo run -p devclean-cli -- mcp

# 启动桌面端驾驶舱
cargo run -p devclean-app
```

### 预览或渲染 Remotion 产品演示视频

```bash
cd video
npm install
npm run dev    # 打开 Remotion Studio 实时预览
npm run build  # 渲染 out/devclean-walkthrough.mp4
```

---

## 安全模型与许可

- 安全设计详情见 [SECURITY.md](SECURITY.md)
- 开源许可：MIT License
