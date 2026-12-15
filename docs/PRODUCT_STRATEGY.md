# DevClean 产品战略、优化方案与商业化规划

> **产品定位**：AI 时代开发者的安全磁盘治理台（Safe Disk Governance for AI-Native Developers）
> **核心主张**：看得懂你的代码栈与 AI Agent，敢清、能撤、不坏环境。
> **文档基线**：基于 `devclean` 当前 `v0.1.0`（Rust Core + CLI + Tauri v2 Desktop）代码现状制定。

---

## 一、产品重新定位与目标

### 1.1 为什么重构定位？

传统的“磁盘清理工具”赛道（CCleaner、CleanMyMac、WizTree、npkill、kondo）已经高度饱和，存在三个结构性困境：
1. **低频**：用户只在 C 盘爆红时才想起来打开一次。
2. **信任危机**：开发者极其害怕“一键清理”误删 `.env`、未提交代码、pnpm 硬链接、IDE 配置或 AI 聊天记录。
3. **对 AI 时代失明**：2025–2026 年，中重度开发者本地普遍同时运行多个 AI IDE（Cursor/Windsurf/Trae）、Coding Agent（Claude Code/Codex/Gemini CLI/OpenCode）、MCP Server 和本地模型（Ollama/HuggingFace/ModelScope）。磁盘膨胀速度比传统时代快 2–3 倍，但传统清理工具对 **Agent Worktree、MCP 缓存、模型下载碎片、Browser Agent 截屏/Trace** 几乎完全盲区。

DevClean 现有的 Rust 内核已经建好了行业罕见的安全底座（L1/L2/L3 硬分级、Ed25519 规则验签、SHA-256 批次清单、隔离区整批回滚、物理去重口径）。**战略上不需要重造轮子，而是把“极客级安全底座”与“AI-Native 开发栈痛点”结合，抢占“AI 时代开发者磁盘治理第一心智”。**

### 1.2 目标用户画像

| 用户群体 | 核心痛点 | 核心诉求 |
| :--- | :--- | :--- |
| **AI-Native 全栈 / 独立开发者**（核心种子） | 同时装了多个 AI IDE、Coding Agent、Node/Rust/Python 栈，C 盘/Mac 512G 频繁告急 | 看清到底谁吃了空间；敢一键清缓存，绝不丢会话、Skills、凭据和代码 |
| **多 Agent 重度用户** | 频繁开 Git Worktree、跑 Playwright/Browser MCP，残留大量孤儿副本、截图和临时包 | 自动揪出孤儿 Worktree 与 Agent 垃圾，持续控制磁盘膨胀 |
| **本地 AI / ML 开发者** | HuggingFace / ModelScope / Ollama / PyTorch 缓存动辄 50–200GB，`.venv` 到处都是 | 按模型/环境粒度看清占用，安全清理 `.incomplete` 残留和废弃环境 |
| **研发效能 / 安全合规团队**（中后期 B 端） | 研发机磁盘告警、员工乱装第三方流氓清理软件导致数据泄露或误删 | 统一签名规则包分发、只读审计、可控回滚、零数据上传 |

### 1.3 不可动摇的五条安全宪章（品牌护城河）

这五条在现有代码中已基本落地，应升级为对外公开的**产品安全白皮书**：
1. **绝不直接永久删除**：所有清理必经隔离区（Quarantine）或回收站，先落盘带 SHA-256 校验的 manifest 再移动；真正释放空间需显式 Purge。
2. **L3 硬保护不可绕过**：凭据、`.git`、`.env`、IDE 配置、AI 会话历史、Agent Memory、`CLAUDE.md` / `skills/` 等由代码级硬保护，远程规则包无法削弱。
3. **不虚报释放体积**：明确区分“逻辑体积”与“物理去重释放体积”（如 pnpm 硬链接），并在清理前明示“重建代价（Rebuild Hint）”。
4. **不提权、不杀进程**：检测到运行中进程锁只阻断并提示，不强杀 IDE/Agent；系统级高危操作（WSL2 VHDX 压缩、Docker prune）只做只读探测与命令引导。
5. **零隐私上传**：路径、项目名、文件内容永不离开本机；规则更新强制 Ed25519 验签，且权限升级（Escalation）必须经用户二次确认。

### 1.4 竞品错位矩阵

| 维度 | 通用清理（CleanMyMac / 360） | 开源工具（npkill / kondo） | 空间分析（WizTree / DaisyDisk） | **DevClean** |
| :--- | :--- | :--- | :--- | :--- |
| 懂开发栈与硬链接 | 弱，常误报或误删 | 单一栈，无全局视图 | 不懂语义，全靠人肉判断 | **原生理解多语言 + 硬链接去重** |
| AI Agent & 模型治理 | 几乎空白 | 空白 | 只能看文件夹大小 | **一等公民：Agent / MCP / 模型专项** |
| 安全性与可逆性 | 黑盒删除，难以回滚 | 直接 `rm -rf` | 直接删除 | **L1/L2/L3 + 隔离区整批回滚 + 验签** |
| CLI & Agent 互操作 | 无 | 仅 CLI | 无 | **GUI + JSON CLI + MCP/Skill** |

---

## 二、详细产品说明

### 2.1 产品形态（三位一体）

1. **Desktop App（Tauri v2）**：面向日常可视治理的主界面，强调“看清构成 → 审阅后果 → 隔离清理 → 随时撤销”。
2. **CLI（`devclean`）**：面向极客、脚本、CI 与无头机器，支持 `--json` 结构化输出，完整复用 `devclean-core`。
3. **AI Agent Skill / MCP Server（新增）**：把 `devclean` 的**只读诊断能力**暴露给 Claude Code / Cursor / Antigravity / Codex 等 Agent。开发者可以直接在对话框里问：“帮我看看我电脑被哪些开发缓存和 AI 垃圾占满了？”——Agent 调用 `devclean` 生成带重建代价的诊断报告，而**写操作（清理/Purge）默认仍需人工确认或跳回 GUI 审批**。

### 2.2 核心功能模块全景

```mermaid
flowchart LR
    Core["devclean-core (Rust 安全引擎)"]
    Core --> M1["1. 空间总览与趋势透镜"]
    Core --> M2["2. 分级缓存与产物清理 (L1/L2/L3)"]
    Core --> M3["3. AI Agent 与本地模型治理中心"]
    Core --> M4["4. 项目与孤儿 Worktree 画像 (只读)"]
    Core --> M5["5. 容器与虚拟化只读探测 (WSL2/Docker)"]
    Core --> M6["6. 隔离区审计、回滚与规则验签"]
```

#### 模块 1：AI Agent 与本地模型治理中心（差异化核心）

将 AI 相关清理从零散的 Electron 缓存升级为独立的一级分类，按风险严格分层：

| 分类 | 具体目标 | 分级 | 说明与重建代价 |
| :--- | :--- | :---: | :--- |
| **Coding Agent 运行时垃圾** | Claude Code（`~/.claude/debug`、`shell-snapshots`、过期 `file-history`、`statsig`）、Codex（`~/.codex/log`）、Gemini CLI（`~/.gemini/tmp`）、OpenCode / Cline / Antigravity 日志与 Crashpad | **L1** | 纯日志与临时快照，不影响会话、配置和 Skills |
| **MCP 运行时临时缓存** | `~/.npm/_npx`、`uv` archive 缓存、各 MCP Server 临时目录 | **L1** | 下次启动 MCP 时按需重新拉取 |
| **AI IDE 壳子缓存** | Cursor / Windsurf / Trae / Claude Desktop / ChatGPT Desktop 的 `Cache`、`Code Cache`、`GPUCache`、`logs`、`Crashpad` | **L1** | 重启自动重建；会话与登录态受 L3 保护 |
| **模型下载中断残留** | HuggingFace `blobs/*.incomplete`、ModelScope / Ollama / LM Studio 的 `.part` / `.partial` 碎片 | **L1** | 未完成下载的废片，可直接安全清理 |
| **Browser / CUA Agent 媒体残留** | Playwright MCP / Browser-use / Stagehand 等生成的历史截屏 PNG、trace zip、DOM 快照与独立浏览器缓存 | **L2** | 清理后丢失历史调试录屏/截图；可按“超过 N 天”筛选 |
| **孤儿 Git Worktree 与多副本产物** | Agent 自动创建但分支已合并/长期未活跃的 worktree 及其内部重复的 `node_modules` / `target` | **L2** | 仅对无未提交改动（clean）的 worktree 给建议，不删脏目录 |
| **本地模型权重与 AI 框架缓存** | HuggingFace Hub、ModelScope、Ollama 孤儿 blobs、`~/.cache/torch`、`~/.triton/cache`、`NVIDIA/ComputeCache`、`~/.cache/whisper` | **L2** | 体积 10GB–200GB 级，按单个模型/目录粒度展示，标明重新下载耗时 |
| **本地代码索引 / 向量缓存** | IDE / Agent 生成的本地 embedding 索引、tree-sitter 缓存 | **L2** | 可重建，但重建耗 CPU 或 Token，默认不勾选 |
| **AI 核心资产硬保护** | 会话记录（`conversations` / `chats` / `threads` / `~/.claude/projects`）、`skills/`、`CLAUDE.md`、`AGENTS.md`、`mcp.json`、Memory SQLite、OAuth 凭据 | **L3** | **代码级永不可选、永不删除** |

#### 模块 2：传统开发栈缓存与项目产物（补齐大户）
- 在现有 Node / Rust / Go / Python / Java / .NET / Dart / PHP 基础上补齐：
  - **Python**：Conda / Mamba `pkgs/` 缓存（支持 `conda info --json` 探测）、项目内 `.venv` / `venv`（L2，标明需重新 `uv sync` / `pip install`）。
  - **Rust**：`sccache` 缓存、`~/.cargo/advisory-db`。
  - **Windows 开发生态**：`Scoop` / `WinGet` / `vcpkg` 下载缓存、`%LOCALAPPDATA%\CrashDumps`、Android SDK `.temp` 与旧 `build-tools`。
  - **macOS 开发生态（P2）**：Xcode `DerivedData`、`CoreSimulator/Caches`、`iOS DeviceSupport`、Homebrew cache、CocoaPods / SwiftPM cache。

#### 模块 3：环境占用只读精准探测（把“未探测”变成真实数字）
- **WSL2**：只读读取 Windows 注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`，解析各发行版 `BasePath` 下 `ext4.vhdx` 的真实物理大小，展示具体 GB 数 + 一键复制安全压缩指引。
- **Docker Desktop**：通过白名单只读命令 `docker system df --format json` 获取 Images / Containers / Local Volumes / Build Cache 的精确体积与可回收量，提供精准的 `docker builder prune` 命令复制（坚持不代执行高危删除）。

#### 模块 4：项目与 Worktree 健康画像（只读）
- 保持“永不直接删除项目本体”的原则，升级项目视图：
  - 区分**普通项目**与 **Git Worktree**（识别 `.git` 文件指针，标出所属主仓库与分支状态）。
  - 增加“仅清理该项目的可重建产物（`node_modules` / `target` / `.venv`）”快捷跳转，打通“项目扫描 → 缓存清理”闭环。

#### 模块 5：本地趋势快照与满盘预警（从低频变中频）
- 每次扫描后本地持久化轻量级摘要快照（仅存规则 ID、分类体积与时间戳，不存敏感路径明细）。
- 在“空间总览”展示 **7/30 天磁盘增长曲线**、**增长最快的 Top 3 类别**（例如：“本周 HuggingFace 缓存增加 18.4 GB”），以及**低空间阈值提醒**。

---

## 三、分阶段技术与产品优化方案

### Phase 0（P0，2–3 周）：修体验硬伤 + 立 AI 差异化 + 开源准备

> 目标：消除 Windows 真实使用阻塞，打出“最懂 AI 开发栈”的第一张牌，达到可公测/开源发布标准。

1. **修复跨盘隔离区阻塞（核心架构优化）**
   - **现状问题**：`crates/core/src/clean.rs` 中 `fs::rename` 无法将 `D:\repos\...\node_modules` 移动到 `C:\Users\...\DevClean\quarantine\`。
   - **优化方案**：实现**同卷隔离区（Per-Volume Quarantine）**——解析目标路径的卷根（如 `D:\`），在目标卷建立隔离目录（如 `D:\.devclean-quarantine\<batch_id>\`），确保 `fs::rename` 始终是原子同卷移动（毫秒级、零拷贝、不占额外空间）；`purge_batch` 与 `restore_batch` 同步增加多卷隔离根白名单校验，防止 manifest 篡改越权删除。
2. **落地 AI Agent & 本地模型规则组（Builtin Ruleset v2.0）**
   - 在 `rules.rs` 新增 `category` 字段（如 `PackageManager` / `IDE` / `AIAgent` / `LocalModels` / `ProjectArtifacts`），UI 支持按“AI Agent / 本地模型”独立筛选和卡片展示。
   - 接入上述 AI Agent L1/L2 规则、L3 显式保护词表（补充 `skills`, `claude.md`, `agents.md`, `mcp.json`, `memory`）以及 HuggingFace / ModelScope / Ollama / PyTorch / Conda / `.venv` 规则。
3. **打通 WSL2 & Docker 只读探测**
   - 在 `crates/core/src/env_probe.rs` 新增只读环境探测模块：解析 Lxss 注册表获取 `ext4.vhdx` 真实大小；允许白名单执行 `docker system df --format json`。
   - 更新 `ui/index.html` 的“环境占用”页与“空间总览”，将真实的 WSL2 / Docker 体积纳入全景视图（标明只读，不计入一键清理释放量）。
4. **工程与文档补齐**
   - 编写中英双语 `README.md` 与 `SECURITY.md`（把 L1/L2/L3、SHA-256 manifest、Ed25519 验签、硬链接去重讲清楚）。
   - 配置 GitHub Actions：自动跑 `cargo test`、构建签名的 Windows MSI / NSIS 安装包与独立 CLI 二进制。

### Phase 1（P1，4–6 周）：Agent 生态融合 + 高频留存能力

> 目标：让 DevClean 融入 AI Agent 工作流，并从“一次性工具”升级为“持续治理台”。

1. **发布 `devclean` MCP Server & Agent Skill**
   - 基于 `crates/cli` 新增 `devclean mcp` 子命令（stdio 模式），暴露只读工具：`scan_summary`、`list_ai_bloat`、`inspect_projects`、`check_environments`。
   - 提供标准 `SKILL.md`，让 Claude Code / Cursor / Antigravity / Codex 用户一键安装，实现“对话式磁盘诊断”。清理动作通过生成确认计划（Plan ID）或拉起 Desktop App 审批，守住安全底线。
2. **孤儿 Git Worktree 专项扫描**
   - 增强 `projects.rs`：识别 Git worktree（`.git` 为文件且含 `gitdir:`），检测关联分支是否已合并、是否干净（无未提交变更）、以及内部重复产物大小，给出安全清理建议。
3. **本地快照与趋势分析（落地 v1.3 规划）**
   - 本地写入轻量 JSONL / SQLite 历史快照，在总览页展示近 30 天占用变化与“本周增长最快黑洞”。
4. **用户规则与白名单持久化完善**
   - 支持在 GUI/CLI 中持久化自定义排除路径、项目扫描根目录、L2 规则开关以及本地自定义 JSON 规则文件（无需等官方发版）。

### Phase 2（P2，6–10 周）：跨平台放量与自动化体验

> 目标：拿下 macOS 开发者核心市场，打开 Pro 版付费空间。

1. **macOS 完整支持**
   - `platform.rs` 已预留 `#[cfg(not(windows))]` 骨架，补齐 macOS 进程检测（`pgrep` / `sysinfo`）、`probe.rs` Unix 命令名、以及 macOS 专属规则库（`~/Library/Caches`、`~/Library/Application Support/Claude|Cursor|Windsurf`、Xcode `DerivedData`、`CoreSimulator`、Homebrew、Ollama `~/.ollama/models`）。
   - 输出 Universal Binary（Apple Silicon + Intel）签名 DMG。
2. **Linux CLI + AppImage 支持**
   - 满足云开发机、WSL 内部和 Linux 桌面开发者需求。
3. **后台轻量驻留与托盘预警（可选开启）**
   - 系统托盘图标 + 每周定时只读扫描；当可清理空间超过阈值（如 > 20GB）或剩余磁盘低于 10% 时温和通知。

---

## 四、商业化方案

### 4.1 商业模式选择：为什么必须是 Open-Core？

对于开发者磁盘清理工具，**闭源几乎无法建立初始信任**（开发者不敢让闭源二进制去删自己的开发目录）。但纯靠开源捐赠又难以持续维护几十种工具与 AI Agent 的路径演进。

因此最健康的模式是 **Open-Core（MIT/Apache-2.0 开源核心引擎与基础版 + 闭源/商业授权 Pro & Team 增值能力）**，参考 Raycast、TablePlus、OrbStack、Bruno 的成功路径。

### 4.2 版本切分与定价策略

| 能力维度 | **Community（开源免费）** | **Pro（个人专业版）** | **Team（研发团队版）** |
| :--- | :--- | :--- | :--- |
| **定位** | 建立信任、扩大装机量、社区共建规则 | 重度开发者 & macOS/Win 双机党 | 中小研发团队 / 安全合规要求企业 |
| **核心扫描与安全清理** | 完整 L1/L2/L3 引擎、隔离区回滚、硬链接去重 | 包含全部 | 包含全部 |
| **内置规则库** | 完整主流开发栈 + 基础 AI 工具规则 | 优先更新最新 AI Agent/模型规则 | 支持企业自定义私有规则包 |
| **CLI 与基础 MCP** | 完整 CLI + 只读 MCP Server | 完整 CLI + 高级 MCP 诊断 | 完整 CLI + 静默部署参数 |
| **持续治理与趋势** | 单次扫描 | **30/90 天空间趋势、增长归因、定时托盘体检与低空间预警** | 团队级磁盘健康汇总（脱敏，不含路径） |
| **AI 深度治理** | 基础目录级清理 | **模型粒度去重分析、孤儿 Worktree 一键托管、按天数自动筛选 Agent 截屏/日志** | 统一 AI 工具缓存治理策略 |
| **多端与同步** | 单机本地配置 | **Windows + macOS 全平台授权（最多 3 台设备）、加密配置同步** | 席位管理 + MDM/Intune 分发包 |
| **安全与合规** | 基础 Ed25519 官方规则验签 | 同左 | **企业自签名规则源（自有 Ed25519 私钥）+ 合规审计日志导出** |
| **建议定价（海外）** | $0 | **$29 买断（含 1 年更新）** 或 **$4/月（$36/年）** | **$8 / 席位 / 月**（按年 $79/席位） |
| **建议定价（国内）** | ¥0 | **¥99 买断（含 1 年更新）** 或 **¥68/年** | **¥399 / 席位 / 年** |

> **定价逻辑说明**：
> - 个人 Pro 采用 **“买断含 1 年更新，到期后旧版本永久可用（类似 JetBrains / TablePlus / CleanMyMac 极客版）”**，这是开发者群体接受度最高、反感最低的付费模式。
> - Team 版直接复用你们已经写好的 **Ed25519 规则签名 + 批次审计 manifest** 架构，几乎不需要额外重造基础设施。

### 4.3 增长飞轮与冷启动打法（GTM）

1. **第一波种子爆发（P0 完成后）**：
   - **病毒式传播钩子——“AI 磁盘体检报告卡”**：在 GUI/CLI 增加一键生成**脱敏分享卡片**（隐藏所有用户名和路径，只展示：“我的开发机被 AI Agent 和缓存吃了 64.2 GB：HuggingFace 31G / Claude Code & MCP 8.4G / 14 个孤儿 Worktree 15.8G / node_modules 9G”）。这种可视化战报在 X / V2EX / 掘金 / Reddit (`r/LocalLLaMA`, `r/ClaudeAI`, `r/rust`) 极易引发开发者晒图传播。
   - **技术硬核文章造势**：发一篇深度技术文《我们为什么用 Rust + Ed25519 + SHA-256 清单重写一个“不敢乱删”的开发者磁盘治理工具》，精准打中 Hacker News / 阮一峰周刊 / 掘金首页。
2. **第二波生态借势（P1 完成后）**：
   - 将 `devclean` 上架到 **MCP Registry / Smithery / Cursor Directory / Claude Code Skills 列表**，借 AI Agent 生态的自然搜索流量获客。
   - 开放社区规则 PR 仓库（`devclean-rules`），每当出现新的热门 AI 工具（新 IDE、新 Agent），社区就能贡献规则，官方审核后用 Ed25519 签名发布，形成极强的生态粘性。
3. **第三波商业转化（P2 macOS 发布后）**：
   - 在 **Product Hunt** 正式发布 `DevClean 1.0 (macOS + Windows)`，主打“CleanMyMac 的开源安全极客平替 + AI Agent 磁盘治理”。
   - 对早期 GitHub Star 用户 / 内测用户开放 5 折早鸟买断券，完成首批冷启动营收验证。

### 4.4 6–12 个月阶段里程碑（KPI）

| 阶段 | 时间 | 产品里程碑 | 业务 / 社区目标 |
| :--- | :--- | :--- | :--- |
| **M1：验证期** | 第 1 个月 | P0 上线（同卷隔离区 + AI Agent/模型规则 + WSL2/Docker 探测 + 开源发布） | GitHub 500–1,000 Stars；收集 50+ 真实开发者环境反馈 |
| **M2：破圈期** | 第 2–3 个月 | P1 上线（MCP/Skill + 孤儿 Worktree + 趋势快照 + 脱敏体检卡片） | GitHub 3,000+ Stars；周活设备 2,000+；社区贡献规则 20+ 条 |
| **M3：商业化启动** | 第 4–6 个月 | P2 上线（macOS 正式版 + Pro 买断授权 + Product Hunt 发布） | Pro 转化率 2%–4%；首批付费用户 300–500 人，验证 PMF |
| **M4：规模化** | 第 7–12 个月 | Team 自签名规则源与审计版上线 | 稳定的个人 Pro 现金流 + 签下 5–10 家中小型研发团队试点 |

---

## 五、立即行动建议（Next Step）

如果认可这份方向，建议按以下顺序直接进入工程落地，每一步都能立竿见影：
1. **先改架构硬伤**：实现 `clean.rs` 的**同卷隔离区（Per-Volume Quarantine）**，彻底解决 Windows 跨盘清理失败问题。
2. **再上核心卖点**：在 `rules.rs` + `artifacts.rs` 中新增 **AI Agent / 本地模型规则组**（含 `category` 分组与 L3 保护词表扩充）以及 **WSL2 / Docker 只读探测**。
3. **最后补门面**：写好 `README.md` 与 `SECURITY.md`，把现有的硬核安全能力完整呈现出来。
