use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use devclean_core::clean::CleanMode;
use devclean_core::model::{RulePackage, ScanReport};
use devclean_core::rules::RuleRegistry;
use devclean_core::service::{default_project_roots, AppService};
use devclean_core::update;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "devclean", version, about = "Developer disk cleanup, safely")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Show runtime configuration and ruleset version
    Status,
    /// Read-only scan: list cleanable candidates and the two size metrics
    Scan {
        #[arg(long)]
        json: bool,
    },
    /// List active and protected rules
    Rules,
    /// Clean by rule id. Runs a fresh scan first, then requires confirmation.
    Clean {
        #[arg(long, value_delimiter = ',')]
        rules: Vec<String>,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        recycle_bin: bool,
    },
    /// List cleanup batches and their status
    Batches,
    /// Restore a batch from the quarantine
    Restore { batch_id: String },
    /// Permanently delete a batch's quarantine copy to actually free disk space
    Purge {
        batch_id: String,
        #[arg(long)]
        yes: bool,
    },
    /// Read-only project and Git worktree discovery (never deletes anything)
    Projects {
        #[arg(long)]
        root: Vec<PathBuf>,
        /// Show only linked Git worktrees (e.g. created by coding agents)
        #[arg(long)]
        worktrees_only: bool,
    },
    /// Reveal a discovered project directory in the OS file manager
    Open {
        path: PathBuf,
        /// Discovery root; defaults to the parent directory of `path`.
        #[arg(long)]
        root: Vec<PathBuf>,
    },
    /// Check for a signed ruleset update
    Update {
        #[arg(long)]
        apply: bool,
    },
    /// Sign a ruleset with a local Ed25519 secret (offline tooling helper)
    Sign {
        file: PathBuf,
        #[arg(long)]
        secret: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Read-only probe of WSL2 VHDX and Docker space usage
    Env {
        #[arg(long)]
        json: bool,
    },
    /// Show local privacy-preserving scan history and 30-day growth trend
    History {
        #[arg(long)]
        json: bool,
    },
    /// Run the read-only MCP (Model Context Protocol) server over stdio
    Mcp,
    /// Inspect or clear the anonymous telemetry queue
    Telemetry {
        #[arg(long)]
        clear: bool,
    },
    /// Lossless migration of developer & AI heavy assets via NTFS Directory Junction
    Migrate {
        #[command(subcommand)]
        action: MigrateAction,
    },
    /// Generate a privacy-safe, desensitized disk health share card (zero paths or PII)
    Report,
    /// Pro Deep Governance: detect & losslessly hardlink duplicate local AI model weights
    Dedup {
        #[arg(long)]
        json: bool,
        /// Pro: losslessly hardlink same-volume copies for the given duplicate fingerprint
        #[arg(long)]
        apply: Option<String>,
        /// List persisted lossless hardlink deduplication manifests
        #[arg(long)]
        manifests: bool,
        /// Roll back a deduplication manifest by ID back to independent physical files
        #[arg(long)]
        rollback: Option<String>,
    },
    /// Offline Ed25519 Pro/Team license management
    License {
        #[command(subcommand)]
        action: LicenseAction,
    },
}

#[derive(Subcommand)]
enum LicenseAction {
    /// Show current license tier and status
    Status,
    /// Activate an offline Ed25519 signed Pro/Team license key
    Activate { key: String },
    /// Generate a fresh Ed25519 keypair for signing Pro/Team licenses
    Keygen,
    /// Issue 1 or N offline signed license keys (ready for Afdian / Lemon Squeezy import)
    Issue {
        /// 32-byte hex Ed25519 secret key (from `devclean license keygen`)
        #[arg(long)]
        secret: String,
        /// Tier: pro or team
        #[arg(long, default_value = "pro")]
        tier: String,
        /// Holder email or batch label prefix
        #[arg(long, default_value = "earlybird")]
        holder: String,
        /// Max devices allowed
        #[arg(long, default_value_t = 3)]
        devices: u32,
        /// Optional update validity in days (omit for perpetual updates)
        #[arg(long)]
        valid_days: Option<i64>,
        /// Number of keys to generate in batch (1-5000)
        #[arg(long, default_value_t = 1)]
        count: usize,
    },
}

#[derive(Subcommand)]
enum MigrateAction {
    /// Scan fixed drives and heavy developer/AI assets
    List {
        #[arg(long)]
        json: bool,
    },
    /// Losslessly migrate an asset by ID to another drive (e.g. --to D:)
    Run {
        asset_id: String,
        #[arg(long)]
        to: String,
    },
    /// Roll back a migrated asset by manifest ID back to its original path
    Rollback { migration_id: String },
    /// Inspect NTFS Junction / POSIX symlink health for all active migrations
    Health {
        #[arg(long)]
        json: bool,
    },
    /// Repair a missing or overwritten empty junction/symlink by manifest ID
    Repair { migration_id: String },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut service = AppService::boot().context("failed to start DevClean")?;

    match cli.command {
        Commands::Status => {
            println!("{}", serde_json::to_string_pretty(&service.app_status())?);
        }
        Commands::Scan { json } => {
            let report = service.scan()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_report(&report);
            }
        }
        Commands::Rules => {
            let package = service.rules();
            println!("ruleset {}: {} rules", package.version, package.rules.len());
            for rule in &package.rules {
                println!(
                    "  [{}{}] {:<24} tool={:<12} paths={}",
                    rule.level.as_str(),
                    if rule.protected { " protected" } else { "" },
                    rule.id,
                    rule.tool,
                    rule.paths.len()
                );
            }
        }
        Commands::Clean {
            rules,
            yes,
            recycle_bin,
        } => {
            if rules.is_empty() {
                anyhow::bail!("--rules is required, e.g. --rules npm.cache,pnpm.store");
            }
            if recycle_bin {
                service.mode = CleanMode::RecycleBin;
                println!("mode: Windows Recycle Bin (recovery relies on the OS)");
            }
            let report = service.scan()?;
            let ids: Vec<String> = report
                .candidates
                .iter()
                .filter(|c| c.selectable() && rules.contains(&c.rule_id))
                .map(|c| c.id.clone())
                .collect();
            if ids.is_empty() {
                println!(
                    "no selectable candidates matched {:?}; nothing was changed",
                    rules
                );
                return Ok(());
            }
            let confirmation = service.prepare(&ids)?;
            println!(
                "about to move {} items, estimated release {} (L3 excluded: {})",
                confirmation.items.len(),
                human(confirmation.expected_release),
                confirmation.l3_excluded
            );
            for item in confirmation.items.iter().take(10) {
                println!(
                    "  [{}] {}  {}",
                    item.level.as_str(),
                    human(item.size),
                    item.path.display()
                );
            }
            if !yes {
                print!("type 'yes' to continue: ");
                use std::io::Write;
                std::io::stdout().flush()?;
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                if line.trim() != "yes" {
                    println!("cancelled; nothing was changed");
                    return Ok(());
                }
            }
            let batch = service.clean(&ids)?;
            println!(
                "batch {} -> {:?}: {} succeeded, {} failed, released {}",
                batch.batch_id,
                batch.status,
                batch.totals.succeeded,
                batch.totals.failed,
                human(batch.totals.expected_release)
            );
            println!("restore with: devclean restore {}", batch.batch_id);
        }
        Commands::Batches => {
            for batch in service.batches()? {
                println!(
                    "{}  {:?}  items={} ok={} fail={} released={}",
                    batch.batch_id,
                    batch.status,
                    batch.totals.items,
                    batch.totals.succeeded,
                    batch.totals.failed,
                    human(batch.totals.expected_release)
                );
            }
        }
        Commands::Restore { batch_id } => {
            let batch = service.restore(&batch_id)?;
            println!(
                "batch {} -> {:?}; restored items are marked Restored",
                batch.batch_id, batch.status
            );
        }
        Commands::Purge { batch_id, yes } => {
            println!("warning: this permanently deletes the quarantine copy of {batch_id}");
            println!("         the batch can no longer be restored, but disk space is freed");
            if !yes {
                print!("type 'yes' to continue: ");
                use std::io::Write;
                std::io::stdout().flush()?;
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                if line.trim() != "yes" {
                    println!("cancelled; nothing was changed");
                    return Ok(());
                }
            }
            let batch = service.purge_batch(&batch_id)?;
            println!(
                "batch {} -> {:?}: quarantine removed, disk space reclaimed",
                batch.batch_id, batch.status
            );
        }
        Commands::Projects {
            root,
            worktrees_only,
        } => {
            let roots = if root.is_empty() {
                default_project_roots()
            } else {
                root
            };
            if roots.is_empty() {
                println!("no project roots found; pass --root <dir> explicitly");
            }
            let projects = service.projects(&roots)?;
            let meta = service.project_result()?;
            let shown: Vec<_> = projects
                .iter()
                .filter(|p| !worktrees_only || p.is_worktree)
                .collect();
            let orphan_wt_count = projects
                .iter()
                .filter(|p| p.suggestion == devclean_core::model::ProjectSuggestion::OrphanWorktree)
                .count();
            println!(
                "{} shown ({} total projects, {} orphan worktrees) | {} roots | {} dirs visited | truncated={}",
                shown.len(),
                projects.len(),
                orphan_wt_count,
                meta.roots_scanned,
                meta.dirs_visited,
                meta.truncated
            );
            for project in shown {
                let wt_tag = if project.is_worktree {
                    " [WORKTREE]"
                } else {
                    ""
                };
                println!(
                    "  {:<28} {:<12} {:>6} days  total={} rebuildable={}  {:?}{}",
                    project.name,
                    project.kind,
                    project.activity_days.unwrap_or(0),
                    human(project.total_size),
                    human(project.rebuildable_size),
                    project.suggestion,
                    wt_tag
                );
                println!(
                    "      {}  [{}]  git={} dirty={}",
                    project.path.display(),
                    project.manifests.join(", "),
                    project.is_git_repo,
                    project.has_uncommitted_changes
                );
                if project.is_worktree {
                    let branch = project.worktree_branch.as_deref().unwrap_or("unknown");
                    let main_str = project
                        .worktree_main_repo
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "unknown".into());
                    println!(
                        "      worktree branch={} merged={} main={}",
                        branch, project.worktree_merged, main_str
                    );
                }
            }
            for warning in &meta.warnings {
                println!("  warning: {warning}");
            }
            println!("note: project discovery is read-only and offers no delete action");
            println!("      use `devclean open <path>` to reveal a discovered project");
        }
        Commands::Open { path, root } => {
            let roots = if root.is_empty() {
                path.parent()
                    .map(|p| vec![p.to_path_buf()])
                    .unwrap_or_default()
            } else {
                root
            };
            // The open-directory whitelist is per-process, so discovery has to
            // run first. Only paths that appear in the result can be opened.
            service.projects(&roots)?;
            service.open_project_location(&path.to_string_lossy())?;
            println!("opened in file manager: {}", path.display());
        }
        Commands::Update { apply } => {
            let status = service.update_check()?;
            println!(
                "{} -> {:?}: {} (offline={})",
                status.current_version, status.incoming_version, status.message, status.offline
            );
            for change in &status.changes {
                println!(
                    "  {:?} {} {:?}->{:?} confirm={}",
                    change.kind,
                    change.rule_id,
                    change.from_level,
                    change.to_level,
                    change.needs_confirmation
                );
            }
            if apply && status.update_available {
                let confirmed: Vec<String> = status
                    .changes
                    .iter()
                    .filter(|c| !c.needs_confirmation)
                    .map(|c| c.rule_id.clone())
                    .collect();
                let applied = service.apply_update(&confirmed)?;
                println!("applied {} rule changes", applied.len());
            }
        }
        Commands::Sign {
            file,
            secret,
            output,
        } => {
            let text = std::fs::read_to_string(&file)?;
            let mut package: RulePackage = serde_json::from_str(&text)?;
            package.signature = Some(update::sign_package(&package, &secret)?);
            std::fs::write(&output, serde_json::to_string_pretty(&package)?)?;
            println!("signed ruleset written to {}", output.display());
        }
        Commands::Env { json } => {
            let report = service.probe_environments();
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("=== WSL2 (read-only) ===");
                println!(
                    "  {} | total={}",
                    report.wsl.note,
                    human(report.wsl.total_bytes)
                );
                for d in &report.wsl.distros {
                    println!(
                        "  - {:<24} {:>10}  {}",
                        d.name,
                        human(d.size_bytes),
                        d.vhdx_path.display()
                    );
                }
                println!("=== Docker (read-only) ===");
                println!(
                    "  {} | total={} | reclaimable={}",
                    report.docker.note,
                    human(report.docker.total_bytes),
                    human(report.docker.reclaimable_bytes)
                );
                for item in &report.docker.items {
                    println!(
                        "  - {:<16} count={:<4} size={:<10} reclaimable={}",
                        item.kind, item.total_count, item.size_text, item.reclaimable_text
                    );
                }
            }
        }
        Commands::History { json } => {
            let trend = service.scan_history()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&trend)?);
            } else {
                println!(
                    "{} snapshots recorded (privacy-safe aggregate totals only)",
                    trend.snapshots.len()
                );
                if trend.snapshots.len() >= 2 {
                    let sign = if trend.delta_bytes >= 0 { "+" } else { "-" };
                    println!(
                        "30d delta: {}{}",
                        sign,
                        human(trend.delta_bytes.unsigned_abs())
                    );
                    if let Some(cat) = &trend.fastest_growing_category {
                        println!(
                            "fastest growing category: {} (+{})",
                            cat,
                            human(trend.fastest_growing_delta.unsigned_abs())
                        );
                    }
                }
                for snap in trend.snapshots.iter().rev().take(10) {
                    println!(
                        "  {}  candidates={:<4} release={:<10} logical={}",
                        snap.ts.format("%Y-%m-%d %H:%M"),
                        snap.candidate_count,
                        human(snap.expected_release),
                        human(snap.size_logical)
                    );
                }
            }
        }
        Commands::Mcp => {
            devclean_mcp::serve_stdio(&service)?;
        }
        Commands::Telemetry { clear } => {
            if clear {
                service.clear_telemetry()?;
                println!("telemetry queue cleared");
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&service.telemetry_status())?
                );
            }
        }
        Commands::Migrate { action } => match action {
            MigrateAction::List { json } => {
                let overview = service.migration_overview();
                if json {
                    println!("{}", serde_json::to_string_pretty(&overview)?);
                } else {
                    println!("=== Drives ===");
                    for d in &overview.drives {
                        println!(
                            "  {}  free {:>8} / total {:>8} ({:>5.1}% used){}",
                            d.letter,
                            human(d.free_bytes),
                            human(d.total_bytes),
                            d.used_percent,
                            if d.is_system { " [SYS]" } else { "" }
                        );
                    }
                    println!("=== Developer & AI Heavy Assets ===");
                    for a in &overview.assets {
                        println!(
                            "  [{:<10}] {:<18} {:>9}  {}  {}",
                            format!("{:?}", a.status),
                            a.id,
                            human(a.size_bytes),
                            a.name,
                            a.target_path
                                .as_deref()
                                .map(|t| format!("-> {t}"))
                                .unwrap_or_default()
                        );
                    }
                    println!(
                        "migratable={}  already_migrated={}",
                        human(overview.total_migratable_bytes),
                        human(overview.total_migrated_bytes)
                    );
                }
            }
            MigrateAction::Run { asset_id, to } => {
                let manifest = service.migrate_asset(&asset_id, &to, None)?;
                println!(
                    "migrated {} ({}) -> {} [id={}]",
                    manifest.asset_name,
                    human(manifest.bytes_migrated),
                    manifest.target_path,
                    manifest.id
                );
            }
            MigrateAction::Rollback { migration_id } => {
                let manifest = service.rollback_migration(&migration_id, None)?;
                println!(
                    "rolled back {} -> {} [state={}]",
                    manifest.asset_name, manifest.source_path, manifest.state
                );
            }
            MigrateAction::Health { json } => {
                let report = service.check_migration_health();
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "active migrations: {} | healthy: {} | issues: {}",
                        report.total_active, report.healthy_count, report.issue_count
                    );
                    for entry in &report.entries {
                        println!(
                            "  [{:?}] {} ({}) — {} [id={}]",
                            entry.status,
                            entry.asset_name,
                            human(entry.bytes_migrated),
                            entry.detail,
                            entry.migration_id
                        );
                    }
                }
            }
            MigrateAction::Repair { migration_id } => {
                let entry = service.repair_migration_link(&migration_id)?;
                println!(
                    "repaired {} ({}) -> status={:?}",
                    entry.asset_name, entry.source_path, entry.status
                );
            }
        },
        Commands::Report => {
            let overview = service.migration_overview();
            let scan = service.scan()?;
            let sys = overview.drives.iter().find(|d| d.is_system);
            let total_liberate = overview.total_migratable_bytes + scan.totals.expected_release;
            println!("==========================================");
            println!("  DevClean · AI 开发者磁盘体检战报 (已脱敏)");
            println!("==========================================");
            if let Some(c) = sys {
                println!(
                    "  系统盘状态 : {} 已用 {:.1}% (仅剩 {} / 总计 {})",
                    c.letter,
                    c.used_percent,
                    human(c.free_bytes),
                    human(c.total_bytes)
                );
            }
            println!(
                "  可立即解放 : {} (无损搬家 {} + 安全清理 {})",
                human(total_liberate),
                human(overview.total_migratable_bytes),
                human(scan.totals.expected_release)
            );
            println!("  ----------------------------------------");
            println!("  Top 重资产大户 (零路径脱敏):");
            for a in overview.assets.iter().take(5) {
                println!("    - {:<24} {:>9}", a.name, human(a.size_bytes));
            }
            println!("==========================================");
            println!("  Powered by DevClean · SHA-256 校验 · 可回滚");
        }
        Commands::Dedup {
            json,
            apply,
            manifests,
            rollback,
        } => {
            if let Some(manifest_id) = rollback {
                let m = service.rollback_dedup(&manifest_id)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&m)?);
                } else {
                    println!(
                        "rolled back dedup {} ({}) -> state={}",
                        m.id, m.model_label, m.state
                    );
                }
            } else if manifests {
                let list = service.dedup_manifests();
                if json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                } else {
                    println!("{} dedup manifests", list.len());
                    for m in &list {
                        println!(
                            "  [{}] {} | reclaimed {} ({} linked) | id={}",
                            m.state,
                            m.model_label,
                            human(m.bytes_reclaimed),
                            m.linked_paths.len(),
                            m.id
                        );
                    }
                }
            } else if let Some(fp) = apply {
                let report = service.scan_duplicate_models();
                let group = report
                    .groups
                    .iter()
                    .find(|g| g.fingerprint.starts_with(fp.trim()))
                    .ok_or_else(|| {
                        anyhow::anyhow!("no duplicate model group matching fingerprint '{fp}'")
                    })?;
                if report.paths_redacted || group.recommended_primary_path.is_empty() {
                    anyhow::bail!("DevClean Pro license is required to execute lossless hardlink deduplication");
                }
                let targets: Vec<PathBuf> = group
                    .copies
                    .iter()
                    .filter(|c| {
                        c.path != group.recommended_primary_path
                            && c.same_volume_as_primary
                            && !c.already_linked
                    })
                    .map(|c| PathBuf::from(&c.path))
                    .collect();
                let m = service.deduplicate_model_group(
                    &PathBuf::from(&group.recommended_primary_path),
                    &targets,
                    &group.model_label,
                )?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&m)?);
                } else {
                    println!(
                        "losslessly linked {} copies of {} | reclaimed {} | manifest={}",
                        m.linked_paths.len(),
                        m.model_label,
                        human(m.bytes_reclaimed),
                        m.id
                    );
                }
            } else {
                let report = service.scan_duplicate_models();
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "scanned {} files | {} duplicate groups | wasted {} (same-volume hardlink reclaimable: {})",
                        report.files_scanned,
                        report.groups.len(),
                        human(report.total_wasted_bytes),
                        human(report.total_reclaimable_same_volume_bytes)
                    );
                    for g in &report.groups {
                        let quant = g
                            .quantization
                            .as_deref()
                            .map(|q| format!(" [{q}]"))
                            .unwrap_or_default();
                        println!(
                            "  [{}] {}{} | each {} | wasted {} | same-vol {} ({} copies)",
                            g.fingerprint,
                            g.model_label,
                            quant,
                            human(g.size_bytes),
                            human(g.wasted_bytes),
                            human(g.same_volume_reclaimable_bytes),
                            g.copies.len()
                        );
                        for c in &g.copies {
                            println!("    - [{} | {}] {}", c.provider, c.volume, c.path);
                        }
                    }
                }
            }
        }
        Commands::License { action } => match action {
            LicenseAction::Status => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&service.license_status())?
                );
            }
            LicenseAction::Activate { key } => {
                let status = service.activate_license(&key)?;
                println!("{}", serde_json::to_string_pretty(&status)?);
            }
            LicenseAction::Keygen => {
                let (secret_hex, pub_hex) = devclean_core::license::generate_keypair();
                println!("PUBLIC_KEY (embed in crates/core/src/license.rs): {pub_hex}");
                println!("SECRET_KEY (keep offline, NEVER commit):         {secret_hex}");
            }
            LicenseAction::Issue {
                secret,
                tier,
                holder,
                devices,
                valid_days,
                count,
            } => {
                let parsed_tier = match tier.to_ascii_lowercase().as_str() {
                    "team" => devclean_core::license::LicenseTier::Team,
                    _ => devclean_core::license::LicenseTier::Pro,
                };
                let keys = devclean_core::license::issue_batch(
                    parsed_tier,
                    &holder,
                    devices,
                    valid_days,
                    count,
                    &secret,
                )?;
                for k in keys {
                    println!("{k}");
                }
            }
        },
    }
    Ok(())
}

fn print_report(report: &ScanReport) {
    println!(
        "scan {} | ruleset {} | {} candidates",
        report.id, report.ruleset_version, report.totals.candidate_count
    );
    println!(
        "logical={}  expected_release={} (deduplicated)",
        human(report.totals.size_logical),
        human(report.totals.expected_release)
    );
    for candidate in &report.candidates {
        let flag = match &candidate.blocked_reason {
            Some(reason) => format!("BLOCKED ({reason})"),
            None => "ok".into(),
        };
        println!(
            "  [{}{}] {:<12} {:<24} {} files={} {}",
            candidate.level.as_str(),
            if candidate.selectable() { " " } else { "!" },
            human(candidate.size_physical),
            candidate.tool,
            candidate.path.display(),
            candidate.file_count,
            flag
        );
        if !candidate.rebuild_hint.is_empty() {
            println!("      后果：{}", candidate.rebuild_hint);
        }
    }
    for warning in &report.warnings {
        println!(
            "  warning [{}] {}: {}",
            warning.code, warning.tool, warning.message
        );
    }
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[allow(dead_code)]
fn registry_snapshot(service: &AppService) -> RuleRegistry {
    RuleRegistry {
        package: service.rules(),
    }
}
