---
name: devclean
description: Diagnose developer disk bloat safely using DevClean (L1/L2/L3 cache classification, AI Agent & local model caches, orphan Git worktrees, WSL2 VHDX, and Docker space). Use when the user asks why their disk is full, wants to inspect developer/AI cache usage, or wants safe cleanup recommendations without breaking code, credentials, or AI sessions.
---

# DevClean — Safe Disk Governance Skill

Use DevClean to perform **read-only** developer disk diagnostics and produce safe, explainable cleanup plans.

## Safety Contract (Non-Negotiable)

1. **Read-Only by Default**: Never run destructive cleanup (`devclean clean` or `devclean purge`) autonomously. Always present findings, L1/L2 levels, physical deduplicated sizes, and rebuild consequences first, and let the user explicitly execute or confirm.
2. **Respect L3 Hard Protections**: Never suggest deleting `.git`, `.env`, IDE configs, AI session histories, `skills/`, `CLAUDE.md`, `AGENTS.md`, `mcp.json`, memory stores, credentials, or `.devclean-quarantine`.
3. **Honest Space Accounting**:
   - Distinguish **logical size** vs **physical deduplicated release** (e.g., pnpm hard links).
   - Never add WSL2 `ext4.vhdx` or Docker internal sizes into the cache cleanup "expected release" total.
   - Remind the user that moving items into quarantine does not immediately free disk space until they explicitly purge the batch after verifying everything works.

## Preferred Invocation Order

### 1. Via MCP Server (Recommended when configured)

Configure in Claude Code / Cursor / Antigravity MCP settings:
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

Available read-only MCP tools:
- `devclean_scan_summary` — Global caches, AI caches, and project artifacts (deduplicated physical size + top candidates).
- `devclean_list_ai_bloat` — Focused view of AI Agents (Claude Code, Codex, Gemini CLI, MCP/npx, Cursor, Windsurf, Trae) and local models (Hugging Face, ModelScope, PyTorch, Triton, Whisper).
- `devclean_inspect_projects` — Projects and linked Git worktrees (`worktrees_only: true` to focus on orphan coding-agent worktrees).
- `devclean_probe_environments` — WSL2 `ext4.vhdx` physical footprint and `docker system df` breakdown.
- `devclean_inspect_migration` — Live fixed drive capacities (`C:` / `D:`) and heavy developer/AI assets eligible for lossless NTFS Directory Junction migration (HuggingFace, Ollama, pnpm, Cargo, Rustup, Android SDK, VS Code/Cursor).

### 2. Via CLI (Fallback when MCP is not attached)

```bash
devclean scan --json
devclean migrate list --json
devclean env --json
devclean projects --worktrees-only
devclean report
devclean rules
```

## How to Report Findings to the User

Group findings clearly into:
1. **L1 Safe Caches** (auto-rebuilt, low rebuild cost)
2. **L2 Rebuildable Artifacts & Local Models** (high rebuild/redownload cost; highlight `.venv`, `node_modules`, `target`, Hugging Face / ModelScope weights)
3. **Orphan Git Worktrees** (only clean & merged/stale worktrees; never suggest removing dirty worktrees)
4. **Heavy Runtimes (Read-Only)** (WSL2 `ext4.vhdx` and Docker `reclaimable`, with manual commands)

End with the exact safe command the user can run themselves (e.g., `devclean clean --rules npm.cache,claude-code.caches` or `git -C <main_repo> worktree remove <path>`).
