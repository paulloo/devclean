import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import type { LicenseStatus, SentinelAlert } from '../types';

export type Locale = 'en' | 'zh';

const STORAGE_KEY = 'devclean.locale';

function loadInitialLocale(): Locale {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === 'en' || saved === 'zh') return saved;
  } catch {
    // Ignore storage access errors
  }
  return 'en';
}

const en = {
  // Document / Brand
  'doc.title': 'DevClean · Safe Disk Governance Cockpit',
  'brand.sub': 'SHA-256 Verified · Rollback',
  'nav.aria': 'Main Navigation',
  'nav.hub': 'Command Hub',
  'nav.migrate': 'Lossless Migrate',
  'nav.clean': 'Smart Clean',
  'nav.projects': 'Projects & Env',
  'nav.audit': 'Audit & Rollback',
  'rail.rulesLoading': 'Rules Loading…',
  'rail.rulesVersion': 'Rules v{version}',
  'rail.settings': 'Settings',
  'rail.settingsTitle': 'Open Rules & Settings Drawer',
  'rail.metaVersion': 'v{version} · Local-Only · No UAC',
  'rail.metaFallback': 'Local-Only · No UAC · Never Kills',

  // View Meta
  'view.hub.title': 'Command Hub',
  'view.hub.sub': 'Live Multi-Drive Telemetry · Lossless Migration & Safe Release',
  'view.migrate.title': 'Lossless Migrate',
  'view.migrate.sub': 'Directory Junctions · Zero Data Loss · One-Click Rollback',
  'view.clean.title': 'Smart Clean',
  'view.clean.sub': 'L1/L2/L3 Hard Tiers · Same-Volume Quarantine & Instant Cashout',
  'view.projects.title': 'Projects & Env',
  'view.projects.sub': 'WSL2 / Docker Read-Only Probe · Orphan Worktree Profiling',
  'view.audit.title': 'Audit & Rollback',
  'view.audit.sub': 'Tamper-Evident SHA-256 Manifests · Rollback & Quarantine Purge',

  // Topbar & Status
  'topbar.cmdk': 'Commands',
  'topbar.cmdkTitle': 'Open Command Palette (Ctrl+K)',
  'topbar.cancel': 'Cancel',
  'topbar.fullScan': 'Full Scan',
  'topbar.langSwitchTitle': 'Switch Language (EN / 中文)',
  'status.ready': 'Ready · Read-Only Probe',
  'status.syncingAssets': 'Syncing heavy assets…',
  'status.scanning': 'Scanning full disk…',
  'status.scanningPhase': 'Scanning · {phase}',
  'status.probe': 'Probing',
  'status.scanDone': 'Scan Complete · {count} items',
  'status.scanCancelled': 'Scan Cancelled',
  'status.scanError': 'Scan Error',
  'status.migrating': 'Migrating: {name}',
  'status.rollingBack': 'Rolling back: {name}',
  'status.migrateDone': 'Migration Complete',
  'status.migrateAborted': 'Migration Safely Aborted',
  'status.projectsScanning': 'Scanning local projects…',
  'status.projectsDone': 'Project Scan Complete',
  'status.projectsError': 'Project Scan Error',
  'status.probingAssets': 'Probing heavy assets…',

  // Common Buttons & Labels
  'common.close': 'Close',
  'common.cancel': 'Cancel',
  'common.confirm': 'Confirm',
  'common.copy': 'Copy',
  'common.copied': 'Copied to clipboard',
  'common.open': 'Open',
  'common.dismiss': 'Dismiss',
  'common.inProgress': 'In Progress',
  'common.completed': 'Completed',
  'common.viewAll': 'View All',
  'common.refreshProbe': 'Refresh',
  'common.asset': 'Asset',

  // Categories
  'cat.ai_models': 'AI Models',
  'cat.package_store': 'Packages',
  'cat.sdk_and_ide': 'SDK / IDE',
  'trendCat.ai': 'AI Agents & Models',
  'trendCat.packages': 'Package Caches',
  'trendCat.artifacts': 'Build Artifacts',
  'trendCat.editor': 'Editor Caches',
  'trendCat.other': 'Other Dev Caches',

  // Banners
  'banner.sentinelPrefix': 'Sentinel Alert: ',
  'banner.goMigrate': 'Go to Migrate',
  'banner.interrupted':
    'Detected {count} interrupted lossless migration ({name}). You can safely auto-recover the original directory in one click.',
  'banner.recoverBtn': 'Auto-Recover',
  'banner.recoverToast': 'Interrupted migration safely recovered; original directory restored.',
  'banner.cashout':
    'Quarantine currently holds {size} ({count} batches). Once your environment is verified, purge to permanently reclaim disk space.',
  'banner.cashoutBtn': 'Reclaim Space',

  // Hub View
  'hub.reclaimTitle': 'Reclaimable Space',
  'hub.zeroLoss': 'Zero Data Loss',
  'hub.migratableLabel': 'Lossless Migrate (Heavy)',
  'hub.cleanableLabel': 'Safe Clean (L1)',
  'hub.pendingScan': 'Not Scanned',
  'hub.enterMigrate': 'Open Lossless Migrate',
  'hub.shareCard': 'Report Card',
  'hub.shareCardTitle': 'Generate Zero-Path Desensitized Disk Report Card',
  'hub.allocTitle': 'Dev & AI Space Breakdown',
  'hub.allocMeta': 'Detected {size} in Dev & AI storage · Click legend to manage',
  'hub.allocMetaEmpty': 'Waiting for scan to summarize breakdown',
  'hub.allocEmpty': 'No Dev or AI heavy assets counted yet. Click "Full Scan" above.',
  'hub.bucket.ai': 'AI Models & Caches',
  'hub.bucket.pkg': 'Package Stores',
  'hub.bucket.sdk': 'SDKs & IDE Workspaces',
  'hub.bucket.clean': 'Cleanable Caches & Artifacts',
  'hub.topMigrateTitle': 'System Drive Heavy Assets · Top Recommendations',
  'hub.targetDriveAria': 'Target Drive',
  'hub.noNonSysDrive': 'No non-system data drive found',
  'hub.driveFreeOption': '{path} ({free} free)',
  'hub.noHeavyAssets': 'No heavy developer or AI model directories found to migrate.',
  'hub.envCopied': 'Environment variable command copied',

  // Orbital HUD
  'hud.title': 'LIVE MULTI-DRIVE TELEMETRY · ORBITAL HUD',
  'hud.loadedMeta': '{count} local fixed volumes · Live capacity',
  'hud.loadingMeta': 'Reading local physical volumes…',
  'hud.ringAria': 'System drive live capacity ring',
  'hud.free': 'Free',
  'hud.statusCrit': 'CRITICAL',
  'hud.statusWarn': 'HIGH USAGE',
  'hud.statusOk': 'HEALTHY',
  'hud.used': 'Used',
  'hud.migratable': 'Migratable',
  'hud.noDrives': 'No local fixed drives detected.',
  'hud.recommendedTarget': 'Recommended',
  'hud.dataVolume': 'Data Vol',
  'hud.available': 'Free {free} ({pct}%)',
  'hud.reclaimTooltip': 'Lossless migratable heavy assets: {size}',

  // Trend Chart
  'trend.title': '30-Day Usage Trend (Local-Only · Zero Paths Stored)',
  'trend.reading': 'Reading local trend snapshots…',
  'trend.loading': 'Loading trend data…',
  'trend.recordedMeta': '{count} snapshots recorded',
  'trend.needMore':
    '{count} local scan snapshot(s) recorded (2+ snapshots needed to plot the 30-day usage curve & growth attribution).',
  'trend.summaryMeta': '{count} snapshots · Latest {latest}',
  'trend.aria': '30-day usage trend',
  'trend.netChange': 'Period Net Change',
  'trend.fastestCategory': 'Fastest Growing',
  'trend.noGrowth': 'No notable growth',

  // Migration Row & View
  'mig.envTitle': 'Click to copy environment command: {cmd}',
  'mig.pnpmAdvisory':
    'Cross-drive hardlink note: NTFS hardlinks cannot span volumes; repos on the target drive retain hardlink savings, while repos on C: fall back to copy.',
  'mig.statusMigrated': 'Linked · Junction → {target}',
  'mig.statusLocked': '{procs} running · Safety Lock',
  'mig.statusReady': 'Junction → {target}',
  'mig.filesCount': '{count} files',
  'mig.rollbackBtn': 'Rollback',
  'mig.migratedTag': 'Migrated',
  'mig.closeProcBtn': 'Close Process',
  'mig.migrateBtn': 'Migrate',
  'mig.conduitSys': 'Used {pct}% · Free {free}',
  'mig.conduitSysFallback': 'System drive heavy assets',
  'mig.conduitAria': 'Lossless junction data pipeline',
  'mig.conduitSelectTarget': 'Select target drive',
  'mig.conduitTargetFree': 'Target free {free}',
  'mig.conduitTargetFallback': 'Target data volume',
  'mig.tabAll': 'All Assets',
  'mig.tabAi': 'AI Models & Frameworks',
  'mig.tabPkg': 'Package Stores',
  'mig.tabSdk': 'SDKs & IDEs',
  'mig.targetLabel': 'Target:',
  'mig.targetSelectAria': 'Select migration target drive',
  'mig.refreshedToast': 'Drive and heavy asset probe refreshed',
  'mig.emptyCategory': 'No migratable assets found in this category.',
  'mig.noTargetToast': 'No available non-system target drive found',
  'mig.confirmTitle': 'Confirm Lossless Migration',
  'mig.confirmBody1': 'About to losslessly move ',
  'mig.confirmBody2': ' to ',
  'mig.confirmBody3':
    'A transparent directory junction will be created at the original path so your dev tools and models keep working seamlessly. You can roll back in one click under "Audit & Rollback".',
  'mig.confirmBtn': 'Start Migration',
  'mig.progressTitle': 'Lossless Migration in Progress · {name}',
  'mig.preflightItem': 'Checking disk space and process locks…',
  'mig.rollbackConfirmTitle': 'Confirm One-Click Rollback',
  'mig.rollbackConfirmBody':
    'All data for {name} will be losslessly copied back to its original location and the directory junction will be removed.',
  'mig.rollbackConfirmBtn': 'Run Rollback',
  'mig.rollbackProgressTitle': 'Lossless Rollback in Progress · {name}',
  'mig.rollbackPreflight': 'Verifying SHA-256 manifest…',
  'mig.doneRollbackToast': 'Losslessly rolled back {name}',
  'mig.doneMigrateToast': 'Migration complete: {name} ({size})',

  // Pro Custom Migration & Dedup
  'pro.customTitle': 'Custom Directory Lossless Migration',
  'pro.customMeta': 'Supports ComfyUI / WeChat / custom model folders · Blocks system root & L3 paths',
  'pro.customPlaceholder': 'Enter absolute directory path to migrate (e.g. C:\\Users\\you\\ComfyUI\\models)',
  'pro.customFeature': 'Custom Directory Lossless Migration',
  'pro.customConfirmTitle': 'Confirm Custom Directory Migration',
  'pro.customConfirmBody1': 'Will losslessly move ',
  'pro.customConfirmBody2': ' to ',
  'pro.customConfirmBody3': ' and create a directory junction at the original path (with SHA-256 manifest & one-click rollback).',
  'pro.customConfirmBtn': 'Start Migration',
  'pro.customProgressTitle': 'Custom Directory Migration · {path}',
  'pro.customBtn': 'Migrate Folder',
  'pro.browseBtn': 'Browse…',
  'pro.healthTitle': 'Junction / Symlink Health Check',
  'pro.healthMeta': 'Verify active migrated links & detect offline external SSDs or app-overwritten folders',
  'pro.healthCheckBtn': 'Check Link Health',
  'pro.healthChecking': 'Checking…',
  'pro.healthSummary': '{healthy}/{total} healthy · {issues} issue(s)',
  'pro.healthEmpty': 'No active migrated junctions yet. Run a migration or click "Check Link Health".',
  'pro.healthRepairBtn': '1-Click Repair',
  'pro.healthRepaired': 'Repaired junction for {name}',
  'pro.healthStatus.healthy': 'Healthy',
  'pro.healthStatus.target_offline': 'Target Offline',
  'pro.healthStatus.link_missing': 'Link Missing',
  'pro.healthStatus.link_replaced': 'Replaced',
  'pro.healthStatus.target_mismatch': 'Mismatch',
  'pro.dedupTitle': 'Duplicate AI Model Weights Detector & Lossless Hardlink Dedup',
  'pro.dedupStats': '{roots} dirs · {files} files scanned · {wasted} wasted',
  'pro.dedupScanning': 'Fingerprinting…',
  'pro.dedupScanBtn': 'Scan Duplicates',
  'pro.dedupFoundToast': 'Found {count} duplicate model weight group(s), saving up to {size}',
  'pro.dedupCleanToast': 'No duplicate AI model weights found',
  'pro.dedupEmpty':
    'Cross-check 64MB+ weight files across all local drives (C/D/E), env vars, Ollama / LM Studio / HuggingFace / ModelScope / ComfyUI & custom folders, with 1-click lossless same-volume hardlink deduplication.',
  'pro.dedupNone': 'All clean: no duplicate AI model weight files detected across local stores.',
  'pro.dedupCopies': '{count} copies',
  'pro.dedupSingleSize': '{size} each',
  'pro.dedupCopyPathTitle': 'Click to copy path: {path}',
  'pro.dedupPathCopied': 'Duplicate weight path copied',
  'pro.dedupSpread': 'Located across: {providers} (unlock Pro for full paths & lossless hardlink dedup)',
  'pro.dedupFeature': 'Lossless Hardlink Model Deduplication',
  'pro.dedupUnlockBtn': 'Unlock Pro for full paths & 1-click hardlink dedup',
  'pro.dedupSaveable': 'Reclaimable',
  'pro.dedupSameVolHint': 'Same-vol link: -{size}',
  'pro.dedupPrimaryBadge': 'Primary',
  'pro.dedupLinkBtn': 'Hardlink Dedup',
  'pro.dedupLinking': 'Verifying SHA-256…',
  'pro.dedupCrossVol': 'Cross-drive only',
  'pro.dedupConfirmTitle': 'Confirm Lossless Hardlink Deduplication',
  'pro.dedupConfirmBody':
    'DevClean will compute full SHA-256 on "{name}" and replace {count} same-volume duplicate copy(ies) with OS hardlinks to reclaim {size}. All AI tools keep running normally, and a rollback manifest is saved.',
  'pro.dedupConfirmBtn': 'Verify & Hardlink',
  'pro.dedupSuccess': 'Losslessly hardlinked {count} copy(ies) of {name}, reclaimed {size}',
  'pro.dedupHistoryTitle': 'Lossless Hardlink Dedup History (1-Click Split Rollback)',
  'pro.dedupRollbackBtn': 'Restore Independent Files',
  'pro.dedupRollingBack': 'Restoring…',
  'pro.dedupRolledBack': 'Restored independent physical files for {name}',
  'pro.dedupOpenFolder': 'Open Folder',
  'pro.dedupCopyBtn': 'Copy',
  'pro.deepGovFallback': 'Deep Governance',

  // Smart Clean View
  'clean.tabAll': 'All',
  'clean.tabL1': 'L1 Safe Clean',
  'clean.tabL2': 'L2 Review',
  'clean.tabL3': 'L3 Protected',
  'clean.searchPlaceholder': 'Filter tool or path…',
  'clean.selectedSummary': 'Selected {count} · {size}',
  'clean.selectAllL1': 'Select All L1',
  'clean.selectAllL1Toast': 'Selected all L1 safe rebuildable caches',
  'clean.quarantineBtn': 'Move to Quarantine',
  'clean.emptyNoScan': 'Click "Full Scan" in the top-right to discover cleanable caches and build artifacts.',
  'clean.emptyNoMatch': 'No candidates match the current filter.',
  'clean.tagL1': 'L1 Safe',
  'clean.tagL2': 'L2 Review',
  'clean.tagL3': 'L3 Protected',
  'clean.rebuildCost': 'Rebuild cost: {hint}',
  'clean.physicalRelease': 'Physical',
  'clean.confirmTitle': 'Move to Safe Quarantine',
  'clean.confirmBody1': 'Moving ',
  'clean.confirmBody2': ' cache item(s) to same-volume quarantine (estimated release: ',
  'clean.confirmBody3': ').',
  'clean.confirmBody4':
    'This is an atomic, millisecond-fast move that can be undone as a batch anytime. Purge in "Audit & Rollback" once verified to permanently reclaim space.',
  'clean.confirmBtn': 'Move to Quarantine',
  'clean.movedToast': 'Safely moved to quarantine. Click the top banner to reclaim space.',
  'clean.scanDoneToast': 'Scan complete: {size} safe to clean',
  'clean.scanRunningToast': 'A scan is already in progress',

  // Projects & Env View
  'env.wslTitle': 'WSL2 Virtual Disks (Read-Only)',
  'env.wslProbing': 'Probing WSL2 distributions…',
  'env.wslEmpty': 'No WSL2 distributions detected',
  'env.cmdCopied': 'Safe command copied',
  'env.dockerTitle': 'Docker Disk Usage (Read-Only)',
  'env.dockerMeta': 'Total {total} · Reclaimable {reclaimable}',
  'env.dockerProbing': 'Probing Docker images & build cache…',
  'env.dockerEmpty': 'No running Docker daemon detected',
  'env.itemsCount': '{count} items',
  'env.reclaimableSmall': 'Reclaimable {val}',
  'proj.title': 'Local Projects & Orphan Git Worktrees',
  'proj.tabAll': 'All',
  'proj.tabWorktree': 'Worktree',
  'proj.tabDormant': 'Dormant',
  'proj.metaFound': 'Found {total} projects · Showing {shown}',
  'proj.metaDefault': 'Read-only profiling · Never deletes source code',
  'proj.scanBtn': 'Scan Projects',
  'proj.emptyNoScan': 'Click "Scan Projects" to detect local repositories and orphan Git worktrees left by AI agents.',
  'proj.emptyNoMatch': 'No projects match the current filter.',
  'proj.orphanTag': 'Orphan Worktree',
  'proj.dormantTag': 'Dormant',
  'proj.activeTag': 'Active',
  'proj.branchPrefix': 'Branch: {branch}',
  'proj.rebuildable': 'Rebuildable {size}',
  'proj.harvestBtn': 'Clean Artifacts',
  'proj.harvestScanToast': 'Located "{name}", scanning rebuildable artifacts…',
  'proj.harvestFilterToast': 'Filtered L2 rebuildable artifacts for "{name}" (source code untouched)',

  // Audit & Rollback View
  'audit.migTitle': 'Lossless Migration Manifests (Junctions · Rollback)',
  'audit.migMeta': 'SHA-256 Tamper-Evident Verification',
  'audit.exportBtn': 'Export Audit JSON',
  'audit.exportFeature': 'SHA-256 Audit Log Export',
  'audit.exportedToast': 'Exported SHA-256 audit log JSON',
  'audit.migEmpty': 'No migration records yet. Directories migrated with DevClean leave a SHA-256 manifest here.',
  'audit.stateMigrated': 'Linked · Rollback Ready',
  'audit.stateRolledBack': 'Rolled Back',
  'audit.stateAborted': 'Aborted',
  'audit.batchTitle': 'Quarantine Batches (Undo / Permanent Purge)',
  'audit.batchMeta': 'Items remain reversible until you click "Purge" to free disk space',
  'audit.batchEmpty': 'No quarantine batches yet.',
  'audit.batchActive': 'Quarantined · Pending Purge',
  'audit.batchRolledBack': 'Restored',
  'audit.batchPurged': 'Purged',
  'audit.batchItems': '{count} items',
  'audit.shaProtected': 'SHA-256 Manifest Protected',
  'audit.undoBtn': 'Undo',
  'audit.undoToast': 'Batch restored to original locations',
  'audit.purgeBtn': 'Purge',
  'audit.purgeTitle': 'Permanently Purge Quarantine',
  'audit.purgeBody1': 'This action is irreversible. It will permanently delete quarantined backups and immediately free ',
  'audit.purgeBody2': ' of disk space.',
  'audit.purgeConfirmBtn': 'Permanently Free Space',
  'audit.purgedToast': 'Permanently freed {size} of disk space',

  // Command Palette
  'cmdk.aria': 'Command Palette',
  'cmdk.placeholder': 'Type a command, view, or asset name (e.g. huggingface / scan / report)…',
  'cmdk.empty': 'No matching commands',
  'cmdk.fullScan': 'Full Scan (Caches + Heavy Assets)',
  'cmdk.goHub': 'Go to: Command Hub',
  'cmdk.goMigrate': 'Go to: Lossless Migrate Studio',
  'cmdk.goClean': 'Go to: Smart Clean (L1/L2/L3)',
  'cmdk.goProjects': 'Go to: Projects & Env (WSL2/Docker)',
  'cmdk.goAudit': 'Go to: Audit & Rollback',
  'cmdk.shareCard': 'Generate Desensitized Disk Report Card',
  'cmdk.settings': 'Open Rules & Settings Drawer',
  'cmdk.switchLang': 'Switch Language (English / 中文)',
  'cmdk.migrateAsset': 'Migrate: {name} ({size})',
  'cmdk.rollbackAsset': 'Rollback: {name}',

  // Confirm Modal
  'confirm.purgePlaceholder': 'Type PURGE to confirm permanent space release',
  'confirm.defaultBtn': 'Confirm',

  // Settings Drawer
  'settings.title': 'Rules & Settings',
  'settings.meta': 'Rules v{version} · Ed25519 Signed · L3 Hard Protection',
  'settings.language': 'Interface Language',
  'settings.languageDesc': 'Switch between English and Simplified Chinese immediately',
  'settings.includeArtifacts': 'Scan Rebuildable Project Artifacts',
  'settings.includeArtifactsDesc': 'Includes node_modules / target / .venv (L2 requires manual selection)',
  'settings.includeArtifactsOn': 'Enabled project artifact scanning',
  'settings.includeArtifactsOff': 'Disabled project artifact scanning',
  'settings.tray': 'Minimize to System Tray on Close',
  'settings.trayDesc': 'Hide to tray when closing window; right-click tray icon to quit completely',
  'settings.sentinel': 'Low-Space Read-Only Sentinel Alert',
  'settings.sentinelDesc': 'Periodically checks system drive free space; never deletes silently',
  'settings.sentinelSaved': 'Tray & low-space sentinel settings saved',
  'settings.rootsLabel': 'Project Scan Roots (one path per line)',
  'settings.saveRoots': 'Save Roots',
  'settings.rootsSaved': 'Saved {count} project scan root(s)',
  'settings.modelRootsLabel': 'Extra AI Model Scan Folders (one path per line, auto-scans all drives & env vars)',
  'settings.saveModelRoots': 'Save Model Folders',
  'settings.modelRootsSaved': 'Saved {count} custom AI model folder(s)',
  'settings.modelRootsPlaceholder': 'D:\\MyModels\nE:\\AI\\weights',
  'settings.excludedLabel': 'Excluded Path Allowlist (one per line, never scanned)',
  'settings.saveExcluded': 'Save Allowlist',
  'settings.excludedSaved': 'Saved {count} excluded path(s)',
  'settings.excludedPlaceholder': 'Leave empty for no extra exclusions',
  'settings.licenseTitle': 'Pro / Team Offline License (Ed25519 · Zero Network)',
  'settings.licenseDefaultNote': 'Open-Source Community · Core safety engine is free forever',
  'settings.licensePlaceholder': 'Enter DEVCLEAN-... offline license key',
  'settings.activate': 'Activate',
  'settings.activatedToast': 'License activated',
  'settings.activateFailed': 'License key verification failed',
  'settings.licenseHolder': 'Licensed To',
  'settings.licenseDevices': 'Device Limit',
  'settings.licenseDevicesVal': 'Up to {count} devices',
  'settings.licenseUpdatesUntil': 'Updates Until',
  'settings.licenseLifetime': 'Lifetime',
  'settings.deactivate': 'Remove Key',
  'settings.deactivatedToast': 'Offline license removed',
  'settings.cliTitle': 'DevClean CLI & MCP (Command Line)',
  'settings.cliDesc': 'Register bundled `devclean` binary in PATH so terminals and AI Agents (MCP) can invoke it directly',
  'settings.cliInPath': 'IN PATH',
  'settings.cliNotInPath': 'NOT IN PATH',
  'settings.cliNotBundled': 'NOT BUNDLED',
  'settings.cliInstallBtn': 'Install CLI to PATH',
  'settings.cliUninstallBtn': 'Remove from PATH',
  'settings.cliInstalledToast': 'devclean CLI added to PATH. Open a new terminal and run `devclean --help`.',
  'settings.cliUninstalledToast': 'devclean CLI removed from User PATH',
  'settings.cliOpFailed': 'Failed to update CLI PATH',
  'settings.rulesTitle': 'Built-In Ruleset & L3 Hard Protection',
  'settings.checkUpdate': 'Check Signed Updates',
  'settings.upToDateToast': 'Ruleset is up to date (verified signature)',
  'settings.rulesSummary': '{total} rules · L1 Safe {l1} / L2 Review {l2} / L3 Protected {l3}',
  'settings.l3ProtectedTag': 'L3 Locked',

  // Share Card Modal
  'share.aria': 'Desensitized Disk Report Card',
  'share.title': 'AI Developer Disk Health Report (Desensitized)',
  'share.privacyTag': 'Zero Usernames · Zero Paths',
  'share.copyTextBtn': 'Copy Text Report',
  'share.savePngBtn': 'Save PNG Report',
  'share.copiedToast': 'Desensitized text report copied',
  'share.savedToast': 'Desensitized PNG report saved',
  'share.canvasTitle': 'DevClean · AI Developer Disk Report',
  'share.canvasReclaimable': 'IMMEDIATELY RECLAIMABLE FROM SYSTEM DRIVE',
  'share.canvasSplit': 'Lossless Migrate {mig}   |   Safe Clean {clean}',
  'share.canvasTopAssets': 'TOP HEAVY ASSETS (ZERO PATHS OR USERNAMES)',
  'share.textHeader': '[DevClean · AI Developer Disk Health Report (Desensitized)]',
  'share.textSys': 'System Drive: {letter} {pct}% used ({free} free / {total})',
  'share.textLiberate': 'Reclaimable Now: {total} (Lossless Migrate {mig} + Safe Clean {clean})',
  'share.textTop': 'Top Heavy Assets: {list}',
  'share.textFooter': 'Safety Guarantee: Directory Junction · SHA-256 Rollback · Zero Path Upload',

  // Pro Upgrade Modal
  'proModal.aria': 'Upgrade to DevClean Pro',
  'proModal.title': 'Unlock DevClean Pro · {feature}',
  'proModal.priceTag': '$29 / ¥99 One-Time',
  'proModal.intro1': 'Core cleaning, same-volume quarantine rollback, and 17 built-in heavy asset migrations are free and open-source forever. Upgrade to ',
  'proModal.intro2': ' to unlock deep governance:',
  'proModal.b1': '· Custom arbitrary directory lossless migration (ComfyUI / WeChat / games & model folders)',
  'proModal.b2': '· Duplicate AI model weights full path inspection & cross-store deduplication',
  'proModal.b3': '· Up to 3 devices on Windows + macOS · One-time purchase with 1 year of updates',
  'proModal.b4': '· 100% offline Ed25519 verification — no account, no telemetry, no phone-home',
  'proModal.placeholder': 'Have a license key? Paste DEVCLEAN-... to activate offline',
  'proModal.verifying': 'Verifying…',
  'proModal.activateBtn': 'Activate Offline',
  'proModal.activatedToast': 'DevClean Pro activated',
  'proModal.verifyFailed': 'License Ed25519 verification failed',
  'proModal.later': 'Maybe Later',
  'proModal.copyLink': 'Copy License Page Link',
  'proModal.linkCopied': 'Copied Pro license page link to clipboard',
} as const;

export type MessageKey = keyof typeof en;

const zh: Record<MessageKey, string> = {
  'doc.title': 'DevClean · 开发者磁盘治理驾驶舱',
  'brand.sub': 'SHA-256 校验 · 可回滚',
  'nav.aria': '主导航',
  'nav.hub': '空间中枢',
  'nav.migrate': '无损搬家',
  'nav.clean': '极速清理',
  'nav.projects': '项目与环境',
  'nav.audit': '审计与回滚',
  'rail.rulesLoading': '规则库 加载中…',
  'rail.rulesVersion': '规则库 v{version}',
  'rail.settings': '设置',
  'rail.settingsTitle': '打开规则与设置抽屉',
  'rail.metaVersion': 'v{version} · 纯本地 · 不提权',
  'rail.metaFallback': '纯本地 · 不提权 · 不杀进程',

  'view.hub.title': '空间中枢',
  'view.hub.sub': '多盘实时遥测 · 无损搬家与安全释放',
  'view.migrate.title': '无损搬家',
  'view.migrate.sub': '目录联接 · 不删数据、不坏环境、一键回迁',
  'view.clean.title': '极速清理',
  'view.clean.sub': 'L1/L2/L3 硬分级 · 同卷隔离与即时兑现',
  'view.projects.title': '项目与环境',
  'view.projects.sub': 'WSL2 / Docker 只读探测 · 孤儿 Worktree 画像',
  'view.audit.title': '审计与回滚',
  'view.audit.sub': 'SHA-256 防篡改清单 · 搬家回迁与隔离区释放',

  'topbar.cmdk': '指令面板',
  'topbar.cmdkTitle': '打开极客指令面板 (Ctrl+K)',
  'topbar.cancel': '取消',
  'topbar.fullScan': '全盘扫描',
  'topbar.langSwitchTitle': '切换界面语言 (EN / 中文)',
  'status.ready': '就绪 · 只读探测',
  'status.syncingAssets': '后台同步重资产…',
  'status.scanning': '正在全盘扫描…',
  'status.scanningPhase': '扫描中 · {phase}',
  'status.probe': '探测',
  'status.scanDone': '扫描完成 · 发现 {count} 项',
  'status.scanCancelled': '已取消扫描',
  'status.scanError': '扫描出错',
  'status.migrating': '正在搬家: {name}',
  'status.rollingBack': '正在回迁: {name}',
  'status.migrateDone': '无损搬家操作已完成',
  'status.migrateAborted': '搬家已安全中止',
  'status.projectsScanning': '正在扫描本地工程…',
  'status.projectsDone': '工程扫描完成',
  'status.projectsError': '工程扫描出错',
  'status.probingAssets': '正在探测重资产…',

  'common.close': '关闭',
  'common.cancel': '取消',
  'common.confirm': '确认执行',
  'common.copy': '复制',
  'common.copied': '已复制到剪贴板',
  'common.open': '打开',
  'common.dismiss': '忽略',
  'common.inProgress': '进行中',
  'common.completed': '已完成',
  'common.viewAll': '查看全部',
  'common.refreshProbe': '刷新探测',
  'common.asset': '资产',

  'cat.ai_models': 'AI 模型',
  'cat.package_store': '包管理',
  'cat.sdk_and_ide': 'SDK / IDE',
  'trendCat.ai': 'AI Agent 与模型',
  'trendCat.packages': '包管理器缓存',
  'trendCat.artifacts': '项目构建产物',
  'trendCat.editor': '编辑器缓存',
  'trendCat.other': '其他开发缓存',

  'banner.sentinelPrefix': '哨兵预警：',
  'banner.goMigrate': '去无损搬家',
  'banner.interrupted':
    '检测到 {count} 条上次异常中断的无损搬家任务（{name}），可一键安全自愈恢复原目录。',
  'banner.recoverBtn': '一键自愈恢复',
  'banner.recoverToast': '中断任务已安全自愈，原目录已恢复',
  'banner.cashout':
    '隔离区当前暂存 {size}（{count} 个批次），确认环境正常后可立即彻底释放到磁盘。',
  'banner.cashoutBtn': '立即兑现空间',

  'hub.reclaimTitle': '可立即解放空间',
  'hub.zeroLoss': '零数据丢失保障',
  'hub.migratableLabel': '可无损搬家 (重资产)',
  'hub.cleanableLabel': '可一键安全清理 (L1)',
  'hub.pendingScan': '待扫描',
  'hub.enterMigrate': '进入无损搬家',
  'hub.shareCard': '战报卡',
  'hub.shareCardTitle': '生成零路径脱敏体检战报图',
  'hub.allocTitle': '开发与 AI 空间分布透视',
  'hub.allocMeta': '已识别开发与 AI 占用 {size} · 点击图例直达治理',
  'hub.allocMetaEmpty': '等待扫描以汇总分布',
  'hub.allocEmpty': '暂无可统计的开发与 AI 重资产，点击右上角「全盘扫描」。',
  'hub.bucket.ai': 'AI 模型与缓存',
  'hub.bucket.pkg': '包管理器仓库',
  'hub.bucket.sdk': 'SDK 与 IDE 工作区',
  'hub.bucket.clean': '可清理缓存与构建产物',
  'hub.topMigrateTitle': '系统盘重资产无损迁出 · Top 推荐',
  'hub.targetDriveAria': '目标磁盘',
  'hub.noNonSysDrive': '未检测到非系统数据盘',
  'hub.driveFreeOption': '{path} (可用 {free})',
  'hub.noHeavyAssets': '未检测到需要搬家的重型开发或 AI 模型目录。',
  'hub.envCopied': '环境变量命令已复制',

  'hud.title': '多盘实时遥测 · ORBITAL HUD',
  'hud.loadedMeta': '{count} 个本地固定卷 · 实时容量',
  'hud.loadingMeta': '正在读取本地物理卷…',
  'hud.ringAria': '系统盘实时水位环',
  'hud.free': '剩余',
  'hud.statusCrit': '爆红警戒',
  'hud.statusWarn': '偏满预警',
  'hud.statusOk': '状态健康',
  'hud.used': '已用',
  'hud.migratable': '可搬家',
  'hud.noDrives': '未探测到本地固定磁盘。',
  'hud.recommendedTarget': '推荐目标盘',
  'hud.dataVolume': '数据卷',
  'hud.available': '可用 {free} ({pct}%)',
  'hud.reclaimTooltip': '可无损迁出重资产: {size}',

  'trend.title': '近 30 天占用趋势 (纯本地汇总 · 零路径留存)',
  'trend.reading': '正在读取本地趋势快照…',
  'trend.loading': '正在加载趋势数据…',
  'trend.recordedMeta': '已记录 {count} 次快照',
  'trend.needMore': '已记录 {count} 次本地扫描快照（满 2 次即可绘制 30 天占用变化曲线与增长归因）。',
  'trend.summaryMeta': '{count} 次历史快照 · 最近 {latest}',
  'trend.aria': '近30天占用趋势',
  'trend.netChange': '周期净变化',
  'trend.fastestCategory': '增长最快类别',
  'trend.noGrowth': '无明显增长',

  'mig.envTitle': '点击复制环境变量命令: {cmd}',
  'mig.pnpmAdvisory':
    '跨盘硬链接提示：NTFS 硬链接无法跨盘；若代码仓库在目标盘可恢复硬链接省空间，仍在 C 盘则跨盘会退化为拷贝。',
  'mig.statusMigrated': '已联接 · Junction → {target}',
  'mig.statusLocked': '{procs} 运行中 · 安全拦截',
  'mig.statusReady': 'Junction → {target}',
  'mig.filesCount': '{count} 文件',
  'mig.rollbackBtn': '一键回迁',
  'mig.migratedTag': '已迁移',
  'mig.closeProcBtn': '请先关闭进程',
  'mig.migrateBtn': '无损搬家',
  'mig.conduitSys': '已用 {pct}% · 余 {free}',
  'mig.conduitSysFallback': '系统盘重资产',
  'mig.conduitAria': '无损联接数据流管线',
  'mig.conduitSelectTarget': '请选择目标盘',
  'mig.conduitTargetFree': '目标盘可用 {free}',
  'mig.conduitTargetFallback': '目标数据卷',
  'mig.tabAll': '全部资产',
  'mig.tabAi': 'AI 模型与框架',
  'mig.tabPkg': '包管理器仓库',
  'mig.tabSdk': 'SDK 与 IDE',
  'mig.targetLabel': '目标盘:',
  'mig.targetSelectAria': '选择搬家目标盘',
  'mig.refreshedToast': '磁盘与重资产探测已刷新',
  'mig.emptyCategory': '当前分类下未发现可迁出资产。',
  'mig.noTargetToast': '未找到可用的非系统目标磁盘',
  'mig.confirmTitle': '确认无损搬家',
  'mig.confirmBody1': '即将把 ',
  'mig.confirmBody2': ' 无损迁至 ',
  'mig.confirmBody3':
    '原位置将自动创建透明目录联接，所有开发工具与模型调用不受影响，且随时可在「审计与回滚」一键回迁。',
  'mig.confirmBtn': '开始无损搬家',
  'mig.progressTitle': '无损搬家进行中 · {name}',
  'mig.preflightItem': '正在校验磁盘空间与进程占用…',
  'mig.rollbackConfirmTitle': '确认一键回迁',
  'mig.rollbackConfirmBody': '将把 {name} 的全部数据无损拷回原路径，并移除目录联接。',
  'mig.rollbackConfirmBtn': '执行一键回迁',
  'mig.rollbackProgressTitle': '无损回迁进行中 · {name}',
  'mig.rollbackPreflight': '正在校验 SHA-256 清单…',
  'mig.doneRollbackToast': '已无损回迁 {name}',
  'mig.doneMigrateToast': '无损搬家完成：{name} ({size})',

  'pro.customTitle': '自定义目录无损搬家',
  'pro.customMeta': '支持 ComfyUI / 微信 / 自定义模型目录 · 自动拦截系统盘根与 L3 目录',
  'pro.customPlaceholder': '输入要无损迁出的绝对目录路径（如 C:\\Users\\you\\ComfyUI\\models）',
  'pro.customFeature': '自定义目录无损搬家',
  'pro.customConfirmTitle': '确认自定义目录无损搬家',
  'pro.customConfirmBody1': '将把 ',
  'pro.customConfirmBody2': ' 无损迁至 ',
  'pro.customConfirmBody3': ' 并在原路径建立目录联接（带 SHA-256 清单与一键回迁）。',
  'pro.customConfirmBtn': '开始搬家',
  'pro.customProgressTitle': '自定义目录无损搬家 · {path}',
  'pro.customBtn': '无损迁出',
  'pro.browseBtn': '选择目录…',
  'pro.healthTitle': '搬家联接健康巡检（Junction / Symlink）',
  'pro.healthMeta': '检测外接盘离线、断链或应用更新覆盖，支持一键无损修复联接',
  'pro.healthCheckBtn': '立即巡检联接',
  'pro.healthChecking': '巡检中…',
  'pro.healthSummary': '健康 {healthy}/{total} · 异常 {issues}',
  'pro.healthEmpty': '暂无活跃的已搬家联接，完成搬家后可点击「立即巡检联接」。',
  'pro.healthRepairBtn': '一键修复联接',
  'pro.healthRepaired': '已修复 {name} 的目录联接',
  'pro.healthStatus.healthy': '联接正常',
  'pro.healthStatus.target_offline': '目标盘离线',
  'pro.healthStatus.link_missing': '联接缺失',
  'pro.healthStatus.link_replaced': '已被覆盖',
  'pro.healthStatus.target_mismatch': '指向偏差',
  'pro.dedupTitle': '同模型重复权重侦测 & 一键无损硬链接去重',
  'pro.dedupStats': '已扫 {roots} 目录 · {files} 文件 · 重复浪费 {wasted}',
  'pro.dedupScanning': '指纹比对中…',
  'pro.dedupScanBtn': '扫描重复大模型',
  'pro.dedupFoundToast': '发现 {count} 组重复大模型权重，可省 {size}',
  'pro.dedupCleanToast': '未发现重复下载的大模型权重',
  'pro.dedupEmpty':
    '一键跨全部本地磁盘（C/D/E 盘）、环境变量、Ollama / LM Studio / HuggingFace / ModelScope / ComfyUI 及自定义模型目录比对 64MB+ 权重指纹，并支持同卷一键无损硬链接去重。',
  'pro.dedupNone': '干干净净：未在本地 AI 模型仓库中发现重复存储的权重文件。',
  'pro.dedupCopies': '{count} 份重复',
  'pro.dedupSingleSize': '单份 {size}',
  'pro.dedupCopyPathTitle': '点击复制路径: {path}',
  'pro.dedupPathCopied': '重复权重路径已复制',
  'pro.dedupSpread': '分布于：{providers}（完整路径与一键硬链接去重需 Pro 解锁）',
  'pro.dedupFeature': '重复大模型一键无损硬链接去重',
  'pro.dedupUnlockBtn': '解锁 Pro 查看完整路径并一键硬链接去重',
  'pro.dedupSaveable': '可省空间',
  'pro.dedupSameVolHint': '同卷硬链可省 -{size}',
  'pro.dedupPrimaryBadge': '主副本',
  'pro.dedupLinkBtn': '一键无损去重',
  'pro.dedupLinking': '全量校验中…',
  'pro.dedupCrossVol': '仅跨盘副本',
  'pro.dedupConfirmTitle': '确认无损硬链接去重',
  'pro.dedupConfirmBody':
    '将对「{name}」执行全量 SHA-256 校验，并将同卷 {count} 份重复权重无损替换为指向主副本的系统硬链接，立省 {size}。所有 AI 工具照常运行，且保留清单支持随时一键拆回独立文件。',
  'pro.dedupConfirmBtn': '校验并无损去重',
  'pro.dedupSuccess': '已无损硬链接 {name} 的 {count} 份副本，释放 {size}',
  'pro.dedupHistoryTitle': '无损硬链接去重记录（支持一键恢复独立副本）',
  'pro.dedupRollbackBtn': '拆回独立文件',
  'pro.dedupRollingBack': '恢复中…',
  'pro.dedupRolledBack': '已恢复 {name} 的独立物理副本',
  'pro.dedupOpenFolder': '打开目录',
  'pro.dedupCopyBtn': '复制',
  'pro.deepGovFallback': '深度治理',

  'clean.tabAll': '全部',
  'clean.tabL1': 'L1 安全直清',
  'clean.tabL2': 'L2 复核产物',
  'clean.tabL3': 'L3 硬保护',
  'clean.searchPlaceholder': '筛选工具或路径…',
  'clean.selectedSummary': '已选 {count} 项 · {size}',
  'clean.selectAllL1': '一键全选 L1',
  'clean.selectAllL1Toast': '已勾选全部 L1 安全可重建缓存',
  'clean.quarantineBtn': '移入隔离区',
  'clean.emptyNoScan': '点击右上角「全盘扫描」以发现可清理的缓存与构建产物。',
  'clean.emptyNoMatch': '没有匹配当前筛选条件的候选项。',
  'clean.tagL1': 'L1 安全',
  'clean.tagL2': 'L2 复核',
  'clean.tagL3': 'L3 硬保护',
  'clean.rebuildCost': '重建代价：{hint}',
  'clean.physicalRelease': '物理释放',
  'clean.confirmTitle': '移入安全隔离区',
  'clean.confirmBody1': '将把 ',
  'clean.confirmBody2': ' 项缓存移入同卷隔离区（预计可释放 ',
  'clean.confirmBody3': '）。',
  'clean.confirmBody4':
    '移动为毫秒级原子操作，随时可整批撤销；确认无误后在「审计与回滚」点击彻底释放即可返还磁盘空间。',
  'clean.confirmBtn': '移入隔离区',
  'clean.movedToast': '已安全移入隔离区，可点击顶部横幅立即兑现空间',
  'clean.scanDoneToast': '扫描完成：可安全清理 {size}',
  'clean.scanRunningToast': '扫描正在进行中',

  'env.wslTitle': 'WSL2 虚拟盘 (只读探测)',
  'env.wslProbing': '正在探测 WSL2 发行版…',
  'env.wslEmpty': '未检测到 WSL2 发行版',
  'env.cmdCopied': '安全命令已复制',
  'env.dockerTitle': 'Docker 磁盘占用 (只读探测)',
  'env.dockerMeta': '总计 {total} · 可回收 {reclaimable}',
  'env.dockerProbing': '正在探测 Docker 镜像与构建缓存…',
  'env.dockerEmpty': '未检测到运行中的 Docker',
  'env.itemsCount': '{count} 项',
  'env.reclaimableSmall': '可回收 {val}',
  'proj.title': '本地工程与孤儿 Git Worktree',
  'proj.tabAll': '全部',
  'proj.tabWorktree': 'Worktree',
  'proj.tabDormant': '长期未活跃',
  'proj.metaFound': '已发现 {total} 个工程 · 当前显示 {shown}',
  'proj.metaDefault': '只读画像 · 绝不删除源码',
  'proj.scanBtn': '扫描工程目录',
  'proj.emptyNoScan': '点击「扫描工程目录」自动识别本地项目与 Agent 遗留的孤儿 Worktree。',
  'proj.emptyNoMatch': '当前筛选条件下无匹配工程。',
  'proj.orphanTag': '孤儿 Worktree',
  'proj.dormantTag': '长期未活跃',
  'proj.activeTag': '活跃',
  'proj.branchPrefix': '分支: {branch}',
  'proj.rebuildable': '可重建 {size}',
  'proj.harvestBtn': '收割产物',
  'proj.harvestScanToast': '已定位项目「{name}」，正在扫描可重建产物…',
  'proj.harvestFilterToast': '已筛选项目「{name}」的 L2 可重建产物（源码安全不受影响）',

  'audit.migTitle': '无损搬家清单 (目录联接 · 一键回迁)',
  'audit.migMeta': 'SHA-256 完整性防篡改校验',
  'audit.exportBtn': '导出审计 JSON',
  'audit.exportFeature': 'SHA-256 审计日志导出',
  'audit.exportedToast': '已导出 SHA-256 审计日志 JSON',
  'audit.migEmpty': '暂无无损搬家记录。所有通过 DevClean 迁出的目录均会在此留下 SHA-256 校验清单。',
  'audit.stateMigrated': '已联接 · 可回迁',
  'audit.stateRolledBack': '已回迁',
  'audit.stateAborted': '已中止',
  'audit.batchTitle': '隔离区清理批次 (整批撤销 / 彻底释放空间)',
  'audit.batchMeta': '移入隔离区后需点击「彻底释放」才真正返还磁盘容量',
  'audit.batchEmpty': '暂无隔离区批次记录。',
  'audit.batchActive': '隔离中 · 待释放',
  'audit.batchRolledBack': '已整批撤销',
  'audit.batchPurged': '已彻底释放',
  'audit.batchItems': '{count} 个项目',
  'audit.shaProtected': 'SHA-256 清单保护',
  'audit.undoBtn': '撤销',
  'audit.undoToast': '批次已整批撤销恢复',
  'audit.purgeBtn': '彻底释放',
  'audit.purgeTitle': '彻底释放隔离区空间',
  'audit.purgeBody1': '此操作不可逆，将永久删除隔离区备份并立即向磁盘返还 ',
  'audit.purgeBody2': ' 空间。',
  'audit.purgeConfirmBtn': '彻底释放空间',
  'audit.purgedToast': '已永久释放 {size} 磁盘空间',

  'cmdk.aria': '指令面板',
  'cmdk.placeholder': '输入命令、视图或资产名称（如 huggingface / 扫描 / 战报卡）…',
  'cmdk.empty': '无匹配指令',
  'cmdk.fullScan': '全盘扫描（缓存 + 重资产）',
  'cmdk.goHub': '切换到：空间中枢',
  'cmdk.goMigrate': '切换到：无损搬家工作台',
  'cmdk.goClean': '切换到：极速清理 (L1/L2/L3)',
  'cmdk.goProjects': '切换到：项目与环境 (WSL2/Docker)',
  'cmdk.goAudit': '切换到：审计与回滚',
  'cmdk.shareCard': '生成脱敏 AI 磁盘体检战报卡',
  'cmdk.settings': '打开规则与设置抽屉',
  'cmdk.switchLang': '切换界面语言 (English / 中文)',
  'cmdk.migrateAsset': '无损搬家：{name} ({size})',
  'cmdk.rollbackAsset': '一键回迁：{name}',

  'confirm.purgePlaceholder': '请输入 PURGE 确认永久释放空间',
  'confirm.defaultBtn': '确认执行',

  'settings.title': '规则与设置',
  'settings.meta': '规则库 v{version} · Ed25519 验签 · L3 硬保护',
  'settings.language': '界面语言',
  'settings.languageDesc': '在 English 与简体中文之间即时切换',
  'settings.includeArtifacts': '扫描项目内可重建产物',
  'settings.includeArtifactsDesc': '包含 node_modules / target / .venv（L2 需人工勾选）',
  'settings.includeArtifactsOn': '已开启项目内可重建产物扫描',
  'settings.includeArtifactsOff': '已关闭项目内产物扫描',
  'settings.tray': '关闭窗口时驻留系统托盘',
  'settings.trayDesc': '点击窗口关闭按钮时隐藏至托盘，可从托盘右键完全退出',
  'settings.sentinel': '低空间只读哨兵预警',
  'settings.sentinelDesc': '定时只读检测系统盘余量，绝不静默删文件',
  'settings.sentinelSaved': '托盘与低空间哨兵配置已保存',
  'settings.rootsLabel': '工程扫描根目录（每行一个路径）',
  'settings.saveRoots': '保存目录',
  'settings.rootsSaved': '已持久化保存 {count} 个工程扫描根目录',
  'settings.modelRootsLabel': '自定义 AI 模型扫描目录（每行一个路径；已自动探测全盘常见目录与环境变量）',
  'settings.saveModelRoots': '保存模型目录',
  'settings.modelRootsSaved': '已持久化保存 {count} 个自定义 AI 模型扫描目录',
  'settings.modelRootsPlaceholder': 'D:\\MyModels\nE:\\AI\\weights',
  'settings.excludedLabel': '排除路径白名单（每行一个，永不扫描）',
  'settings.saveExcluded': '保存白名单',
  'settings.excludedSaved': '已持久化保存 {count} 条排除白名单',
  'settings.excludedPlaceholder': '留空表示无额外排除路径',
  'settings.licenseTitle': 'Pro / Team 离线授权（Ed25519 · 零联网验证）',
  'settings.licenseDefaultNote': '开源社区版 · 核心安全引擎永久免费',
  'settings.licensePlaceholder': '输入 DEVCLEAN-... 离线授权码',
  'settings.activate': '激活',
  'settings.activatedToast': '授权已激活',
  'settings.activateFailed': '授权码校验失败',
  'settings.licenseHolder': '授权持有人',
  'settings.licenseDevices': '设备上限',
  'settings.licenseDevicesVal': '最多 {count} 台设备',
  'settings.licenseUpdatesUntil': '更新有效期至',
  'settings.licenseLifetime': '永久有效',
  'settings.deactivate': '移除授权',
  'settings.deactivatedToast': '已移除离线授权',
  'settings.cliTitle': 'DevClean CLI 与 MCP（命令行工具）',
  'settings.cliDesc': '将内置的 `devclean` 可执行文件注册到系统 PATH，便于终端与 AI Agent（MCP）直接调用',
  'settings.cliInPath': '已在 PATH',
  'settings.cliNotInPath': '未加入 PATH',
  'settings.cliNotBundled': '未内置',
  'settings.cliInstallBtn': '安装 CLI 到 PATH',
  'settings.cliUninstallBtn': '从 PATH 移除',
  'settings.cliInstalledToast': '已将 devclean CLI 加入 PATH，重开终端运行 `devclean --help` 即可',
  'settings.cliUninstalledToast': '已将 devclean CLI 从用户 PATH 移除',
  'settings.cliOpFailed': '更新 CLI PATH 失败',
  'settings.rulesTitle': '内置规则库与 L3 硬保护清单',
  'settings.checkUpdate': '检查签名更新',
  'settings.upToDateToast': '规则库已是最新签名版本',
  'settings.rulesSummary': '共 {total} 条规则 · L1 安全 {l1} / L2 复核 {l2} / L3 硬保护 {l3}',
  'settings.l3ProtectedTag': 'L3 禁删',

  'share.aria': '脱敏体检战报卡',
  'share.title': 'AI 开发者磁盘体检战报卡（已脱敏）',
  'share.privacyTag': '零用户名 · 零路径泄露',
  'share.copyTextBtn': '复制文本战报',
  'share.savePngBtn': '保存 PNG 战报图',
  'share.copiedToast': '脱敏文本战报已复制',
  'share.savedToast': '脱敏战报图已保存',
  'share.canvasTitle': 'DevClean · AI 开发者磁盘体检战报',
  'share.canvasReclaimable': '可立即从系统盘解放空间',
  'share.canvasSplit': '无损搬家 {mig}   |   安全清理 {clean}',
  'share.canvasTopAssets': 'TOP 重资产占用（不含任何路径与用户名）',
  'share.textHeader': '【DevClean · AI 开发者磁盘体检战报（已脱敏）】',
  'share.textSys': '系统盘状态：{letter} 已用 {pct}%（剩余 {free} / {total}）',
  'share.textLiberate': '可立即解放：{total}（无损搬家 {mig} + 安全清理 {clean}）',
  'share.textTop': 'Top 重资产大户：{list}',
  'share.textFooter': '安全保障：无损联接 · SHA-256 清单可回滚 · 零路径上传',

  'proModal.aria': '升级 DevClean Pro',
  'proModal.title': '解锁 DevClean Pro · {feature}',
  'proModal.priceTag': '¥99 / $29 买断',
  'proModal.intro1': '核心清理、同卷隔离区回滚与 17 类预置重资产无损搬家永久开源免费。升级 ',
  'proModal.intro2': ' 解锁深度治理能力：',
  'proModal.b1': '· 自定义任意目录无损搬家（ComfyUI / 微信 / 游戏与模型目录）',
  'proModal.b2': '· 重复大模型权重完整路径定位与跨平台去重',
  'proModal.b3': '· Windows + macOS 最多 3 台设备 · 买断含 1 年更新，旧版永久可用',
  'proModal.b4': '· 100% 离线 Ed25519 签名验证，零账号绑定、零联网上报',
  'proModal.placeholder': '已有授权码？粘贴 DEVCLEAN-... 立即离线激活',
  'proModal.verifying': '验签中…',
  'proModal.activateBtn': '离线激活',
  'proModal.activatedToast': 'Pro 专业版已激活',
  'proModal.verifyFailed': '授权码 Ed25519 校验失败',
  'proModal.later': '稍后再说',
  'proModal.copyLink': '复制获取授权链接',
  'proModal.linkCopied': '已复制 Pro 授权获取页链接，可在浏览器打开',
};

const DICTS: Record<Locale, Record<MessageKey, string>> = { en, zh };

const ASSET_EN: Record<string, { name: string; description: string }> = {
  hf_cache: {
    name: 'HuggingFace Models & Datasets Cache',
    description: 'Local weights and sharded caches downloaded by Transformers / Diffusers',
  },
  ollama_models: {
    name: 'Ollama Local LLM Store',
    description: 'GGUF / blob model files pulled by Ollama, typically 20–150 GB',
  },
  modelscope_cache: {
    name: 'ModelScope Model Cache',
    description: 'Local model weights and configs downloaded from ModelScope',
  },
  lmstudio_models: {
    name: 'LM Studio Local Models',
    description: 'Quantized local model weights downloaded by LM Studio',
  },
  torch_cache: {
    name: 'PyTorch / Hub Pretrained Cache',
    description: 'PyTorch Hub and pretrained checkpoint cache',
  },
  pnpm_store: {
    name: 'pnpm Global Content-Addressable Store',
    description: 'pnpm global hardlink store (see cross-drive hardlink note below)',
  },
  cargo_home: {
    name: 'Cargo Dependencies & Registry Cache',
    description: 'Rust crate sources and registry index cache (~/.cargo)',
  },
  rustup_home: {
    name: 'Rustup Toolchains Store',
    description: 'Multiple Rust toolchains and documentation components (~/.rustup)',
  },
  uv_cache: {
    name: 'uv Python Package Cache',
    description: 'Downloaded wheels and extracted archive cache for uv',
  },
  gradle_home: {
    name: 'Gradle Global Dependency Cache',
    description: 'Java / Android Gradle dependencies and wrapper distributions',
  },
  maven_repo: {
    name: 'Maven Local Repository (.m2)',
    description: 'Local Maven JAR dependency repository',
  },
  nuget_packages: {
    name: 'NuGet Global Packages Cache',
    description: 'Global .NET / C# NuGet package directory',
  },
  go_mod_cache: {
    name: 'Go Module Cache',
    description: 'Downloaded Go module cache (~/go/pkg/mod)',
  },
  conda_pkgs: {
    name: 'Conda / Mamba Package Cache',
    description: 'Extracted and archived Conda package cache directory',
  },
  android_sdk: {
    name: 'Android SDK & Emulator Images',
    description: 'Android SDK, NDK, and emulator system images, typically 15–60 GB',
  },
  vscode_workspace: {
    name: 'VS Code Workspace Storage',
    description: 'VS Code historical project indexes and extension workspace state',
  },
  cursor_workspace: {
    name: 'Cursor AI Workspace Storage',
    description: 'Cursor project indexes, AI completion cache, and workspace state',
  },
};

const BACKEND_NOTE_EN: Record<string, string> = {
  'WSL2 仅适用于 Windows 平台': 'WSL2 is only available on Windows',
  '无法查询 Lxss 注册表项': 'Unable to query Lxss registry keys',
  '未检测到 WSL 发行版': 'No WSL distributions detected',
  '未发现 WSL2 ext4.vhdx 虚拟盘文件': 'No WSL2 ext4.vhdx virtual disk files found',
  '未检测到 docker CLI': 'Docker CLI not detected',
  '已安装 Docker，但引擎当前未运行（启动后可读取精确占用）':
    'Docker is installed, but the daemon is not running (start Docker to read exact usage)',
};

interface I18nContextValue {
  locale: Locale;
  setLocale: (next: Locale) => void;
  toggleLocale: () => void;
  t: (key: MessageKey, params?: Record<string, string | number>) => string;
  localizeAsset: (id: string, fallbackName: string, fallbackDesc?: string) => { name: string; description: string };
  formatSentinelAlert: (alert: SentinelAlert) => string;
  localizeLicenseNote: (lic?: LicenseStatus | null) => string;
  localizeBackendNote: (note?: string | null) => string;
}

const I18nContext = createContext<I18nContextValue>({
  locale: 'en',
  setLocale: () => {},
  toggleLocale: () => {},
  t: (key) => en[key],
  localizeAsset: (_id, name, desc = '') => ({ name, description: desc }),
  formatSentinelAlert: (a) => a.message,
  localizeLicenseNote: () => en['settings.licenseDefaultNote'],
  localizeBackendNote: (note) => note ?? '',
});

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [locale, setLocaleState] = useState<Locale>(loadInitialLocale);

  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Ignore storage errors
    }
  }, []);

  const toggleLocale = useCallback(() => {
    setLocaleState((prev) => {
      const next: Locale = prev === 'en' ? 'zh' : 'en';
      try {
        window.localStorage.setItem(STORAGE_KEY, next);
      } catch {
        // Ignore storage errors
      }
      return next;
    });
  }, []);

  const t = useCallback(
    (key: MessageKey, params?: Record<string, string | number>) => {
      let msg = DICTS[locale][key] ?? en[key] ?? key;
      if (params) {
        for (const [k, v] of Object.entries(params)) {
          msg = msg.split(`{${k}}`).join(String(v));
        }
      }
      return msg;
    },
    [locale],
  );

  const localizeAsset = useCallback(
    (id: string, fallbackName: string, fallbackDesc = '') => {
      if (locale === 'en' && ASSET_EN[id]) {
        return ASSET_EN[id];
      }
      return { name: fallbackName, description: fallbackDesc };
    },
    [locale],
  );

  const formatSentinelAlert = useCallback(
    (alert: SentinelAlert) => {
      const freeGb = (alert.free_bytes / (1024 * 1024 * 1024)).toFixed(1);
      const pct = alert.used_percent.toFixed(1);
      if (locale === 'en') {
        return alert.triggered
          ? `System drive ${alert.drive} has only ${freeGb} GB free (${pct}% used), below the ${alert.threshold_gb} GB threshold — consider lossless migration or cache cleanup.`
          : `System drive ${alert.drive} is healthy (${freeGb} GB free, ${pct}% used).`;
      }
      return alert.triggered
        ? `系统盘 ${alert.drive} 仅剩 ${freeGb} GB（已用 ${pct}%），低于 ${alert.threshold_gb} GB 警戒线，建议无损搬家或清理缓存`
        : `系统盘 ${alert.drive} 状态正常（可用 ${freeGb} GB，已用 ${pct}%）`;
    },
    [locale],
  );

  const localizeLicenseNote = useCallback(
    (lic?: LicenseStatus | null) => {
      if (!lic || !lic.active || lic.tier === 'community') {
        return DICTS[locale]['settings.licenseDefaultNote'];
      }
      if (locale === 'en') {
        const tierLabel = lic.tier === 'team' ? 'Team' : 'Pro';
        const holder = lic.holder ? ` · ${lic.holder}` : '';
        const devices = lic.max_devices ? ` (up to ${lic.max_devices} devices)` : '';
        return `DevClean ${tierLabel} Active${holder}${devices}`;
      }
      return lic.note || DICTS.zh['settings.licenseDefaultNote'];
    },
    [locale],
  );

  const localizeBackendNote = useCallback(
    (note?: string | null) => {
      if (!note) return '';
      if (locale === 'en' && BACKEND_NOTE_EN[note]) {
        return BACKEND_NOTE_EN[note];
      }
      return note;
    },
    [locale],
  );

  useEffect(() => {
    document.documentElement.lang = locale === 'zh' ? 'zh-CN' : 'en';
    document.title = DICTS[locale]['doc.title'];
  }, [locale]);

  const value = useMemo(
    () => ({
      locale,
      setLocale,
      toggleLocale,
      t,
      localizeAsset,
      formatSentinelAlert,
      localizeLicenseNote,
      localizeBackendNote,
    }),
    [
      locale,
      setLocale,
      toggleLocale,
      t,
      localizeAsset,
      formatSentinelAlert,
      localizeLicenseNote,
      localizeBackendNote,
    ],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
