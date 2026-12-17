//! Read-only Model Context Protocol (MCP) server over stdio (JSON-RPC 2.0).
//!
//! Safety contract:
//! - Strictly read-only: exposes only diagnostic tools (`scan_summary`,
//!   `list_ai_bloat`, `inspect_projects`, `probe_environments`).
//! - Never exposes `clean`, `purge`, or `restore` to an autonomous agent;
//!   destructive or state-changing actions remain human-confirmed via CLI/GUI.

use anyhow::Result;
use devclean_core::model::ProjectSuggestion;
use devclean_core::service::{default_project_roots, AppService};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub const PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
}

impl JsonRpcResponse {
    fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Value, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// Run the stdio JSON-RPC loop until EOF.
pub fn serve_stdio(service: &AppService) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_line(service, trimmed) {
            let encoded = serde_json::to_string(&resp)?;
            writeln!(out, "{encoded}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle a single JSON-RPC line. Returns `None` for notifications (requests
/// without an `id`), matching JSON-RPC 2.0 semantics.
pub fn handle_line(service: &AppService, raw: &str) -> Option<Value> {
    let req: JsonRpcRequest = match serde_json::from_str(raw) {
        Ok(r) => r,
        Err(e) => {
            return serde_json::to_value(JsonRpcResponse::err(
                Value::Null,
                -32700,
                format!("parse error: {e}"),
            ))
            .ok();
        }
    };

    // Notifications (no `id`) must not receive a response.
    let id = req.id?;

    let response = match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "devclean-mcp",
                    "version": devclean_core::APP_VERSION
                }
            }),
        ),
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": tool_definitions() })),
        "tools/call" => handle_tool_call(service, id, &req.params),
        other => JsonRpcResponse::err(id, -32601, format!("method not found: {other}")),
    };

    serde_json::to_value(response).ok()
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "devclean_scan_summary",
            "description": "Read-only scan of developer caches, AI Agent/local model caches, and rebuildable project artifacts. Returns deduplicated physical vs logical footprints and top candidates. Never deletes files.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "description": "Max top candidates to return (default 20, max 100)."
                    }
                }
            }
        },
        {
            "name": "devclean_list_ai_bloat",
            "description": "Read-only scan focused specifically on AI Agents (Claude Code, Codex, Gemini CLI, MCP/npx, Cursor, Windsurf, Trae) and local AI models/frameworks (Hugging Face, ModelScope, PyTorch, Triton, Whisper). Never deletes files.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "devclean_inspect_projects",
            "description": "Read-only discovery of developer projects and linked Git worktrees (including orphan worktrees left by coding agents). Reports rebuildable artifact sizes and dirty-state protection. Never deletes projects.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "roots": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional root directories to scan; defaults to auto-detected developer roots."
                    },
                    "worktrees_only": {
                        "type": "boolean",
                        "description": "When true, only return linked Git worktrees."
                    }
                }
            }
        },
        {
            "name": "devclean_probe_environments",
            "description": "Read-only probe of heavy runtime environments: WSL2 ext4.vhdx physical disk usage and Docker system df space/reclaimable breakdown. Never compacts or prunes anything.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "devclean_inspect_migration",
            "description": "Read-only inspection of fixed local drives (C:/D: free/total space) and heavy developer/AI assets eligible for lossless NTFS Directory Junction migration (HuggingFace, Ollama, pnpm, Cargo, Rustup, Android SDK, VS Code/Cursor). Never moves or modifies files.",
            "annotations": { "readOnlyHint": true, "destructiveHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }
    ])
}

fn handle_tool_call(service: &AppService, id: Value, params: &Value) -> JsonRpcResponse {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return JsonRpcResponse::err(id, -32602, "missing tool name");
    };
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let result = match name {
        "devclean_scan_summary" => call_scan_summary(service, &args),
        "devclean_list_ai_bloat" => call_list_ai_bloat(service),
        "devclean_inspect_projects" => call_inspect_projects(service, &args),
        "devclean_probe_environments" => call_probe_environments(service),
        "devclean_inspect_migration" => call_inspect_migration(service),
        _ => return JsonRpcResponse::err(id, -32602, format!("unknown tool: {name}")),
    };

    match result {
        Ok(payload) => {
            let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into());
            JsonRpcResponse::ok(
                id,
                json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                }),
            )
        }
        Err(msg) => JsonRpcResponse::ok(
            id,
            json!({
                "content": [{ "type": "text", "text": msg }],
                "isError": true
            }),
        ),
    }
}

fn call_scan_summary(service: &AppService, args: &Value) -> std::result::Result<Value, String> {
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    let report = service.scan().map_err(|e| e.to_string())?;
    let mut top = report.candidates.clone();
    top.sort_by(|a, b| b.size_physical.cmp(&a.size_physical));
    top.truncate(limit);

    Ok(json!({
        "read_only": true,
        "ruleset_version": report.ruleset_version,
        "totals": report.totals,
        "warnings": report.warnings,
        "top_candidates": top,
        "next_step_hint": "To clean safely via per-volume quarantine, ask the user to confirm and run `devclean clean --rules <rule_id>` or review in the DevClean desktop app."
    }))
}

fn is_ai_rule(rule_id: &str) -> bool {
    const PREFIXES: [&str; 15] = [
        "claude",
        "codex",
        "gemini",
        "chatgpt",
        "cursor",
        "windsurf",
        "trae",
        "opencode",
        "mcp.",
        "huggingface.",
        "modelscope.",
        "torch.",
        "triton.",
        "whisper.",
        "ai.",
    ];
    let lower = rule_id.to_ascii_lowercase();
    PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn call_list_ai_bloat(service: &AppService) -> std::result::Result<Value, String> {
    let report = service.scan().map_err(|e| e.to_string())?;
    let mut items: Vec<_> = report
        .candidates
        .into_iter()
        .filter(|c| is_ai_rule(&c.rule_id))
        .collect();
    items.sort_by(|a, b| b.size_physical.cmp(&a.size_physical));
    let total_physical: u64 = items.iter().map(|c| c.size_physical).sum();

    Ok(json!({
        "read_only": true,
        "ai_candidate_count": items.len(),
        "ai_total_physical_bytes": total_physical,
        "items": items,
        "protected_note": "AI sessions, skills, CLAUDE.md, AGENTS.md, mcp.json, memory and credentials are L3 hard-protected and never selectable."
    }))
}

fn call_inspect_projects(service: &AppService, args: &Value) -> std::result::Result<Value, String> {
    let roots: Vec<PathBuf> = args
        .get("roots")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect()
        })
        .filter(|v: &Vec<PathBuf>| !v.is_empty())
        .unwrap_or_else(default_project_roots);
    let worktrees_only = args
        .get("worktrees_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let all = service.projects(&roots).map_err(|e| e.to_string())?;
    let meta = service.project_result().map_err(|e| e.to_string())?;
    let orphan_worktrees = all
        .iter()
        .filter(|p| p.suggestion == ProjectSuggestion::OrphanWorktree)
        .count();
    let projects: Vec<_> = all
        .into_iter()
        .filter(|p| !worktrees_only || p.is_worktree)
        .collect();

    Ok(json!({
        "read_only": true,
        "roots_scanned": meta.roots_scanned,
        "dirs_visited": meta.dirs_visited,
        "truncated": meta.truncated,
        "warnings": meta.warnings,
        "orphan_worktree_count": orphan_worktrees,
        "projects": projects
    }))
}

fn call_probe_environments(service: &AppService) -> std::result::Result<Value, String> {
    let report = service.probe_environments();
    Ok(json!({
        "read_only": true,
        "environments": report
    }))
}

fn call_inspect_migration(service: &AppService) -> std::result::Result<Value, String> {
    let overview = service.migration_overview();
    Ok(json!({
        "read_only": true,
        "drives": overview.drives,
        "recommended_target_drive": overview.recommended_target_drive,
        "total_migratable_bytes": overview.total_migratable_bytes,
        "total_migrated_bytes": overview.total_migrated_bytes,
        "assets": overview.assets,
        "next_step_hint": "To losslessly migrate an asset via NTFS Directory Junction, ask the user to confirm and run `devclean migrate run <asset_id> --to <drive>` or use the DevClean desktop cockpit."
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_service() -> AppService {
        AppService::boot().expect("boot AppService")
    }

    #[test]
    fn initialize_and_list_readonly_tools() {
        let svc = test_service();
        let init = handle_line(
            &svc,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .expect("initialize response");
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(init["result"]["serverInfo"]["name"], "devclean-mcp");

        // Notifications must not produce a response.
        assert!(handle_line(
            &svc,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .is_none());

        let tools = handle_line(
            &svc,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .expect("tools/list response");
        let list = tools["result"]["tools"].as_array().unwrap();
        assert_eq!(list.len(), 5);
        assert!(list
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true));
        assert!(list
            .iter()
            .all(|t| t["annotations"]["destructiveHint"] == false));
    }

    #[test]
    fn unknown_tool_returns_invalid_params_error() {
        let svc = test_service();
        let resp = handle_line(
            &svc,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"devclean_delete_all"}}"#,
        )
        .expect("error response");
        assert_eq!(resp["error"]["code"], -32602);
    }

    #[test]
    fn ai_rule_classifier_matches_agent_and_model_rules() {
        assert!(is_ai_rule("claude-code.caches"));
        assert!(is_ai_rule("huggingface.hub"));
        assert!(is_ai_rule("mcp.npx-cache"));
        assert!(!is_ai_rule("npm.cache"));
    }
}
