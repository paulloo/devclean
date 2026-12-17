<div align="center">

# DevClean

**Safe Disk Governance Cockpit for AI-Native Developers**

[English](README.md) | [简体中文](README.zh-CN.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-10B981.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](rust-toolchain.toml)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-blue.svg)](#quick-start)

<br/>

<img src="design/devclean-pro-cover.jpg" alt="DevClean Pro — Safe Disk Governance for AI Developers" width="820" />

</div>

> **Understands your code stack and AI Agents — clean safely, migrate losslessly, roll back anytime, never break your environment.**

DevClean is an open-core, local-first disk governance cockpit built with **Rust + Tauri v2 + React** (Desktop Cockpit + CLI + Read-Only MCP Server). Unlike aggressive black-box cleaners, DevClean treats **reversibility, hard protections, and transparent rebuild costs** as non-negotiable engineering boundaries.

---

## Core Capabilities

- **Lossless Migration Engine (NTFS Directory Junction / POSIX Symlink)**  
  Move multi-gigabyte developer and AI assets off your system drive (`C:` / `/`) to a secondary drive or external SSD **without deleting a single byte**: HuggingFace, Ollama, ModelScope, LM Studio, PyTorch, pnpm, Cargo, Rustup, uv, Gradle, Maven, NuGet, Go mod, Conda, Android SDK, Xcode `DerivedData`, `CoreSimulator`, and VS Code / Cursor workspaces. Runs without UAC, persists SHA-256 verified manifests, blocks running process locks without killing apps, and supports **1-click lossless rollback**.
- **High-Tech Precision Cockpit UI**  
  Obsidian-carbon dark engineering telemetry interface featuring an **Orbital HUD** real-time drive gauge, live **Junction Data-Conduit** flow, **`Ctrl+K` Command Palette**, **30-day local growth trend**, and a slide-over rules & settings drawer. Zero external CDNs, strict offline Tauri CSP.
- **L1 / L2 / L3 Risk Tiers & Per-Volume Quarantine**  
  Every cleanup defaults to an atomic, zero-copy move into a **per-volume quarantine** backed by a SHA-256 manifest. Roll back an entire batch in one click; disk space is permanently reclaimed only when you explicitly type `PURGE`.
- **Read-Only MCP Server for AI Agents**  
  Exposes 5 strictly read-only MCP tools over stdio (`devclean_scan_summary`, `devclean_list_ai_bloat`, `devclean_inspect_projects`, `devclean_probe_environments`, `devclean_inspect_migration`) so Claude Code, Cursor, Codex, or Antigravity can diagnose disk bloat safely without ever executing destructive commands.
- **System Tray & Low-Disk Sentinel**  
  Optional lightweight tray residence with periodic read-only disk monitoring. Alerts gently when free space drops below your configured threshold — never silently deletes files.
- **Desensitized AI Disk Health Report Card**  
  Export a zero-PII, zero-path PNG report card from the desktop app or run `devclean report` in the CLI to share your reclaimed gigabytes safely.

---

## Five Safety Charters

1. **Never Permanently Delete by Default**: All cleanups move atomically to a per-volume quarantine with a SHA-256 manifest; full batch rollback is always one click away.
2. **Unbypassable L3 Hard Protections**: `.git`, `.env`, IDE configs, `state.vscdb`, `Local Storage`, `IndexedDB`, AI chat histories, `skills/`, `CLAUDE.md`, `AGENTS.md`, `mcp.json`, and credentials are protected in Rust code — remote rulesets cannot weaken them.
3. **Honest Space Accounting**: Distinguishes logical size from deduplicated physical release (e.g., pnpm hard links via OS file identity) and surfaces rebuild costs before you act.
4. **No Silent Escalation, No Process Killing**: Running IDE/Agent process locks block cleanup/migration safely instead of force-killing your tools. WSL2 VHDX compaction and Docker pruning are read-only probes with official command guidance.
5. **Zero Cloud Telemetry & Signed Rulesets**: File paths, project names, and contents never leave your machine. Online ruleset updates require Ed25519 signature verification.

---

## Quick Start

### Download Prebuilt Installers
Grab the latest Windows (`.msi` / `.exe`), macOS Universal (`.dmg`), Linux (`.AppImage`), or standalone CLI binary from **[GitHub Releases](https://github.com/paulloo/devclean/releases)**.

### Build from Source
Requires Rust 1.85+ and Node.js 20+:

```bash
# Run full workspace unit tests
cargo test --workspace

# Build the React cockpit bundle
npm --prefix apps/ui install
npm --prefix apps/ui run build

# Launch the Desktop Cockpit
cargo run -p devclean-app
```

### CLI Commands

```bash
# Inspect drives & heavy developer/AI assets eligible for lossless migration
devclean migrate list
devclean migrate run hf_cache --to D:
devclean migrate rollback <migration_id>

# Read-only cache scan, WSL2/Docker probe, orphan Git worktrees, and desensitized report
devclean scan
devclean env
devclean projects --worktrees-only
devclean report

# Pro Deep Governance: detect duplicate 64MB+ local AI model weights (GGUF / Safetensors)
devclean dedup

# Offline Ed25519 Pro/Team license management
devclean license status
devclean license activate "<DEVCLEAN-...>"

# Start the read-only MCP Server over stdio
devclean mcp
```

### Connect to Claude Code / Cursor / Antigravity (MCP)

Add DevClean to your MCP configuration:

```json
{
  "mcpServers": {
    "devclean": {
      "command": "devclean",
      "args": ["mcp"]
    }
  }
}
```

---

## Open-Core Editions & Pro License {#pro}

DevClean follows a transparent **Open-Core** model: the core safety engine, L1/L2/L3 cleanup, quarantine rollback, 17+ preset lossless migrations, CLI, and read-only MCP server are **100% open source (MIT) and free forever**.

| Capability | Community (Free · MIT) | Pro ($29 One-Time) | Team ($79 / seat / yr) |
| :--- | :---: | :---: | :---: |
| L1/L2/L3 Safe Cleanup & Per-Volume Quarantine | Included | Included | Included |
| 17+ Preset Dev & AI Lossless Migrations | Included | Included | Included |
| CLI, Read-Only MCP Server & Desensitized Report Card | Included | Included | Included |
| **Duplicate AI Model Weight Detector (Full Paths)** | Summary only | **Included** | **Included** |
| **Custom Directory Lossless Migration** | — | **Included** | **Included** |
| **Windows + macOS Multi-Device License** | 1 device | **Up to 3 devices** | **Seat-based** |
| **100% Offline Ed25519 License (No Account/Login)** | — | **Included** | **Included** |
| **Enterprise Self-Signed Ruleset & Audit Export** | — | — | **Included** |

- **Perpetual Fallback**: Pro is a **one-time purchase** that includes 1 full year of updates. Versions released within your update window remain usable forever — no recurring subscription lock-in.

### How to Activate Pro {#activate-pro}

1. After purchase, your offline Ed25519 license key (`DEVCLEAN-...`) is emailed automatically from `license@dabang.dev`.
2. Open DevClean → click **Settings (规则库 / 设置)** at the bottom-left → paste your key under **Pro / Team Offline License** → click **Activate** (100% offline cryptographic verification).
3. Or activate via CLI: `devclean license activate "<YOUR_KEY>"`.

### Refund Policy & Support
- **14-day no-questions-asked refund**: email **license@dabang.dev** with your order ID for a full refund.
- Bug reports and feature requests: [GitHub Issues](https://github.com/paulloo/devclean/issues).

---

## Monorepo Layout

- `crates/core` (`devclean-core`): Core Rust domain engine (scanning, lossless migration, per-volume quarantine, duplicate model detector, orphan Git worktrees, WSL2/Docker probes, local trends, Ed25519 verification).
- `crates/mcp` (`devclean-mcp`): Strictly read-only MCP Server (JSON-RPC 2.0 over stdio, 5 tools).
- `apps/cli` (`devclean-cli`): Cross-platform CLI with `--json` output, `migrate`, `dedup`, `report`, `license`, and `mcp`.
- `apps/desktop` (`devclean-app`): Tauri v2 desktop host with native system tray and low-disk sentinel.
- `apps/ui`: Offline-first React 18 + Vite 6 + TypeScript cockpit UI.
- `services/license-worker`: Zero-cost Cloudflare Worker for automated Ed25519 license issuance (Creem / Gumroad / Afdian).
- `skills/devclean/SKILL.md`: Agent Skill specification.
- `docs/`: [Architecture](docs/ARCHITECTURE.md) | [Product Strategy](docs/PRODUCT_STRATEGY.md) | [Security Policy](SECURITY.md)

---

## License

MIT License — see [LICENSE](LICENSE) and [SECURITY.md](SECURITY.md).
