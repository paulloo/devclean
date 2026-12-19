export type TabId = 'hub' | 'migrate' | 'clean' | 'projects' | 'audit';

export interface SentinelSettings {
  tray_enabled: boolean;
  sentinel_enabled: boolean;
  threshold_gb: number;
  interval_mins: number;
}

export interface SentinelAlert {
  triggered: boolean;
  drive: string;
  free_bytes: number;
  used_percent: number;
  threshold_gb: number;
  message: string;
}

export interface LicenseStatus {
  tier: 'community' | 'pro' | 'team';
  active: boolean;
  holder: string | null;
  max_devices: number;
  expires_at: string | null;
  perpetual_fallback?: boolean;
  note: string;
}

export interface DuplicateModelCopy {
  provider: string;
  path: string;
  file_name: string;
  size_bytes: number;
  volume?: string;
  modified_at?: string | null;
  already_linked?: boolean;
  same_volume_as_primary?: boolean;
}

export interface DuplicateModelGroup {
  fingerprint: string;
  model_label?: string;
  quantization?: string | null;
  recommended_primary_path?: string;
  size_bytes: number;
  wasted_bytes: number;
  same_volume_reclaimable_bytes?: number;
  copies: DuplicateModelCopy[];
}

export interface DuplicateModelsReport {
  groups: DuplicateModelGroup[];
  total_wasted_bytes: number;
  total_reclaimable_same_volume_bytes?: number;
  files_scanned: number;
  roots_scanned?: string[];
  paths_redacted?: boolean;
}

export interface DedupManifest {
  id: string;
  model_label: string;
  primary_path: string;
  linked_paths: string[];
  file_size_bytes: number;
  bytes_reclaimed: number;
  full_sha256: string;
  created_at: string;
  state: 'InProgress' | 'Linked' | 'RolledBack' | string;
}

export type MigrationHealthStatus =
  | 'healthy'
  | 'target_offline'
  | 'link_missing'
  | 'link_replaced'
  | 'target_mismatch';

export interface MigrationHealthEntry {
  migration_id: string;
  asset_id: string;
  asset_name: string;
  source_path: string;
  target_path: string;
  bytes_migrated: number;
  status: MigrationHealthStatus;
  can_auto_repair: boolean;
  detail: string;
}

export interface MigrationHealthReport {
  total_active: number;
  healthy_count: number;
  issue_count: number;
  entries: MigrationHealthEntry[];
}

export interface CliInstallStatus {
  bundled: boolean;
  binary_path: string | null;
  in_path: boolean;
  install_target: string | null;
  note: string;
}

export interface AppStatus {
  app_version: string;
  ruleset_version: string;
  platform: string;
  include_artifacts: boolean;
  project_roots: string[];
  model_roots?: string[];
  excluded_paths: string[];
  sentinel?: SentinelSettings;
  license?: LicenseStatus;
}

export interface DriveInfo {
  letter: string;
  root: string;
  total_bytes: number;
  free_bytes: number;
  used_bytes: number;
  used_percent: number;
  is_system: boolean;
}

export type MigrationCategory = 'ai_models' | 'package_store' | 'sdk_and_ide';
export type MigrationStatus = 'ready' | 'migrated' | 'locked' | 'missing';

export interface MigrationAsset {
  id: string;
  name: string;
  category: MigrationCategory;
  description: string;
  source_path: string;
  display_path: string;
  env_hint: string | null;
  size_bytes: number;
  file_count: number;
  status: MigrationStatus;
  is_junction: boolean;
  target_path: string | null;
  locking_processes: string[];
  migration_id: string | null;
}

export interface MigrationOverview {
  drives: DriveInfo[];
  assets: MigrationAsset[];
  total_migratable_bytes: number;
  total_migrated_bytes: number;
  recommended_target_drive: string | null;
}

export interface MigrationManifest {
  id: string;
  asset_id: string;
  asset_name: string;
  source_path: string;
  target_path: string;
  bytes_migrated: number;
  files_migrated: number;
  created_at: string;
  state: string;
  sha256: string;
}

export interface MigrationProgress {
  asset_id: string;
  phase: string;
  files_done: number;
  files_total: number;
  bytes_done: number;
  bytes_total: number;
  current_item: string;
}

export interface ScanCandidate {
  id: string;
  rule_id: string;
  tool: string;
  level: 'L1' | 'L2' | 'L3';
  path: string;
  size_logical: number;
  size_physical: number;
  state: string;
  blocked_reason?: string | null;
  rebuild_hint?: string;
}

export interface ScanReport {
  ruleset_version: string;
  candidates: ScanCandidate[];
  totals: {
    candidate_count: number;
    size_logical: number;
    expected_release: number;
  };
  warnings: unknown[];
}

export interface CleanBatch {
  batch_id: string;
  status: 'Completed' | 'PartiallyCompleted' | 'Failed' | 'RolledBack' | 'Purged' | string;
  created_at?: string;
  totals?: {
    items: number;
    succeeded: number;
    failed: number;
    expected_release: number;
  };
  items?: unknown[];
}

export interface HistoryTrend {
  snapshots: Array<{
    ts: string;
    expected_release: number;
    size_logical: number;
    candidate_count: number;
  }>;
  delta_bytes: number;
  fastest_growing_category: string | null;
  fastest_growing_delta: number;
}

export interface EnvironmentReport {
  wsl: {
    total_bytes: number;
    note: string;
    distros: Array<{ name: string; vhdx_path: string; size_bytes: number }>;
  };
  docker: {
    total_bytes: number;
    reclaimable_bytes: number;
    note: string;
    items: Array<{
      kind: string;
      total_count: number;
      size_text: string;
      reclaimable_text: string;
    }>;
  };
}

export interface ProjectItem {
  name: string;
  path: string;
  kind?: string;
  total_size: number;
  rebuildable_size: number;
  worktree_branch?: string | null;
  is_worktree: boolean;
  suggestion: string;
}

export interface ProjectScanResult {
  projects: ProjectItem[];
}

export interface RuleEntry {
  id: string;
  tool: string;
  level: 'L1' | 'L2' | 'L3';
  protected: boolean;
}

export interface RulePackage {
  version: string;
  rules: RuleEntry[];
}
