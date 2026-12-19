import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  AppStatus,
  CleanBatch,
  DedupManifest,
  DuplicateModelGroup,
  DuplicateModelsReport,
  EnvironmentReport,
  HistoryTrend,
  MigrationAsset,
  MigrationHealthEntry,
  MigrationHealthReport,
  MigrationManifest,
  MigrationOverview,
  MigrationProgress,
  ProjectScanResult,
  ScanReport,
  SentinelAlert,
  TabId,
} from './types';
import { human, humanSplit } from './lib/format';
import { ipcCall, ipcListen, type IpcError } from './lib/tauri';
import { useI18n, type MessageKey } from './lib/i18n';
import { Sidebar } from './components/Sidebar';
import { OrbitalHud } from './components/OrbitalHud';
import { MigrationRow } from './components/MigrationRow';
import { TrendChart } from './components/TrendChart';
import {
  CommandPalette,
  ConfirmModal,
  ProUpgradeModal,
  SettingsDrawer,
  ShareCardModal,
  type CmdKItem,
  type ConfirmState,
} from './components/Overlays';

const VIEW_KEYS: Record<TabId, { title: MessageKey; sub: MessageKey }> = {
  hub:      { title: 'view.hub.title',      sub: 'view.hub.sub' },
  migrate:  { title: 'view.migrate.title',  sub: 'view.migrate.sub' },
  clean:    { title: 'view.clean.title',    sub: 'view.clean.sub' },
  projects: { title: 'view.projects.title', sub: 'view.projects.sub' },
  audit:    { title: 'view.audit.title',    sub: 'view.audit.sub' },
};

interface StatusPillState {
  key: MessageKey;
  params?: Record<string, string | number>;
  tone: 'emerald' | 'amber' | 'crimson';
}

export const App: React.FC = () => {
  const { locale, toggleLocale, t, localizeAsset, formatSentinelAlert, localizeBackendNote } = useI18n();
  const tRef = useRef(t);
  tRef.current = t;
  const localizeAssetRef = useRef(localizeAsset);
  localizeAssetRef.current = localizeAsset;
  const formatSentinelRef = useRef(formatSentinelAlert);
  formatSentinelRef.current = formatSentinelAlert;

  const [tab, setTab] = useState<TabId>('hub');
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [migration, setMigration] = useState<MigrationOverview | null>(null);
  const [manifests, setManifests] = useState<MigrationManifest[]>([]);
  const [targetDrive, setTargetDrive] = useState('');
  const [migrateCat, setMigrateCat] = useState<'all' | 'ai_models' | 'package_store' | 'sdk_and_ide'>('all');

  const [report, setReport] = useState<ScanReport | null>(null);
  const [selectedClean, setSelectedClean] = useState<Set<string>>(() => new Set());
  const [cleanLevel, setCleanLevel] = useState<'all' | 'L1' | 'L2' | 'L3'>('all');
  const [cleanSearch, setCleanSearch] = useState('');

  const [batches, setBatches] = useState<CleanBatch[]>([]);
  const [trend, setTrend] = useState<HistoryTrend | null>(null);
  const [envReport, setEnvReport] = useState<EnvironmentReport | null>(null);
  const [projectResult, setProjectResult] = useState<ProjectScanResult | null>(null);
  const [projectFilter, setProjectFilter] = useState<'all' | 'worktree' | 'dormant'>('all');
  const [customDir, setCustomDir] = useState('');
  const [interrupted, setInterrupted] = useState<MigrationManifest[]>([]);
  const [dedupReport, setDedupReport] = useState<DuplicateModelsReport | null>(null);
  const [dedupLoading, setDedupLoading] = useState(false);
  const [dedupManifests, setDedupManifests] = useState<DedupManifest[]>([]);
  const [dedupApplyingFp, setDedupApplyingFp] = useState<string | null>(null);
  const [dedupRollingBackId, setDedupRollingBackId] = useState<string | null>(null);
  const [healthReport, setHealthReport] = useState<MigrationHealthReport | null>(null);
  const [healthLoading, setHealthLoading] = useState(false);
  const [repairingId, setRepairingId] = useState<string | null>(null);

  const [scanning, setScanning] = useState(false);
  const [migrating, setMigrating] = useState(false);
  const [migrateProgress, setMigrateProgress] = useState<MigrationProgress | null>(null);
  const [migrateTitle, setMigrateTitle] = useState('');

  const [statusPill, setStatusPill] = useState<StatusPillState>({
    key: 'status.ready',
    tone: 'emerald',
  });
  const [railPct, setRailPct] = useState<number | null | false>(false);
  const [globalError, setGlobalError] = useState<string | null>(null);
  const [sentinelAlert, setSentinelAlert] = useState<SentinelAlert | null>(null);
  const [toastMsg, setToastMsg] = useState<{ text: string; isError: boolean } | null>(null);
  const toastTimer = useRef<number | null>(null);

  const [confirmModal, setConfirmModal] = useState<ConfirmState | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);
  const [cmdKOpen, setCmdKOpen] = useState(false);
  const [proModalFeature, setProModalFeature] = useState<string | null>(null);
  const isPro = Boolean(status?.license?.active);

  const showToast = useCallback((text: string, isError = false) => {
    setToastMsg({ text, isError });
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToastMsg(null), 3200);
  }, []);

  const showErr = useCallback((err: unknown) => {
    const e = err as Partial<IpcError>;
    setGlobalError(e?.message ? `[${e.code ?? 'ERR'}] ${e.message}` : String(err));
  }, []);

  const applyMigrationOverview = useCallback((ov: MigrationOverview) => {
    setMigration(ov);
    setTargetDrive((prev) => {
      if (prev && ov.drives.some((d) => !d.is_system && d.letter === prev)) return prev;
      return ov.recommended_target_drive ?? ov.drives.find((d) => !d.is_system)?.letter ?? '';
    });
  }, []);

  const refreshMigration = useCallback(async () => {
    try {
      const ov = await ipcCall<MigrationOverview>('migration_overview');
      applyMigrationOverview(ov);
    } catch (err) {
      console.error('refreshMigration failed:', err);
    }
  }, [applyMigrationOverview]);

  const refreshAudit = useCallback(async () => {
    try {
      const [m, b, intr, dm] = await Promise.all([
        ipcCall<MigrationManifest[]>('migration_manifests'),
        ipcCall<CleanBatch[]>('batches'),
        ipcCall<MigrationManifest[]>('interrupted_migrations'),
        ipcCall<DedupManifest[]>('dedup_manifests'),
      ]);
      setManifests(m ?? []);
      setBatches(b ?? []);
      setInterrupted(intr ?? []);
      setDedupManifests(dm ?? []);
    } catch {
      // Quiet on startup
    }
  }, []);

  const runHealthCheck = useCallback(async () => {
    setHealthLoading(true);
    try {
      const rep = await ipcCall<MigrationHealthReport>('check_migration_health');
      setHealthReport(rep);
    } catch (err) {
      showErr(err);
    } finally {
      setHealthLoading(false);
    }
  }, [showErr]);

  const handleRepairLink = useCallback(
    async (entry: MigrationHealthEntry) => {
      setRepairingId(entry.migration_id);
      try {
        await ipcCall<MigrationHealthEntry>('repair_migration_link', {
          migrationId: entry.migration_id,
        });
        showToast(tRef.current('pro.healthRepaired', { name: entry.asset_name }));
        await Promise.all([runHealthCheck(), refreshMigration()]);
      } catch (err) {
        showErr(err);
      } finally {
        setRepairingId(null);
      }
    },
    [refreshMigration, runHealthCheck, showErr, showToast],
  );

  const handleDedupHardlink = useCallback(
    (g: DuplicateModelGroup) => {
      if (!isPro) {
        setProModalFeature(tRef.current('pro.dedupFeature'));
        return;
      }
      const primary = g.recommended_primary_path || g.copies[0]?.path;
      const targets = g.copies
        .filter((c) => c.path !== primary && c.same_volume_as_primary && !c.already_linked)
        .map((c) => c.path);
      if (!primary || targets.length === 0) return;

      const label = g.model_label || g.fingerprint.slice(0, 10);
      const reclaimBytes = g.same_volume_reclaimable_bytes ?? g.size_bytes * targets.length;
      setConfirmModal({
        title: tRef.current('pro.dedupConfirmTitle'),
        body: (
          <div>
            {tRef.current('pro.dedupConfirmBody', {
              name: label,
              count: targets.length,
              size: human(reclaimBytes),
            })}
          </div>
        ),
        confirmText: tRef.current('pro.dedupConfirmBtn'),
        onConfirm: async () => {
          setConfirmModal(null);
          setDedupApplyingFp(g.fingerprint);
          try {
            const manifest = await ipcCall<DedupManifest>('deduplicate_model_group', {
              primaryPath: primary,
              targetPaths: targets,
              modelLabel: label,
            });
            showToast(
              tRef.current('pro.dedupSuccess', {
                name: manifest.model_label,
                count: manifest.linked_paths.length,
                size: human(manifest.bytes_reclaimed),
              }),
            );
            const [rep, dm] = await Promise.all([
              ipcCall<DuplicateModelsReport>('scan_duplicate_models'),
              ipcCall<DedupManifest[]>('dedup_manifests'),
            ]);
            setDedupReport(rep);
            setDedupManifests(dm ?? []);
            await refreshMigration();
          } catch (err) {
            showErr(err);
          } finally {
            setDedupApplyingFp(null);
          }
        },
      });
    },
    [isPro, refreshMigration, showErr, showToast],
  );

  const handleRollbackDedup = useCallback(
    async (m: DedupManifest) => {
      setDedupRollingBackId(m.id);
      try {
        await ipcCall<DedupManifest>('rollback_dedup', { manifestId: m.id });
        showToast(tRef.current('pro.dedupRolledBack', { name: m.model_label }));
        const [dm, rep] = await Promise.all([
          ipcCall<DedupManifest[]>('dedup_manifests'),
          dedupReport ? ipcCall<DuplicateModelsReport>('scan_duplicate_models') : Promise.resolve(null),
        ]);
        setDedupManifests(dm ?? []);
        if (rep) setDedupReport(rep);
      } catch (err) {
        showErr(err);
      } finally {
        setDedupRollingBackId(null);
      }
    },
    [dedupReport, showErr, showToast],
  );

  const refreshTrend = useCallback(async () => {
    try {
      const tr = await ipcCall<HistoryTrend>('scan_history');
      setTrend(tr);
    } catch {
      // Quiet
    }
  }, []);

  const loadEnvironments = useCallback(async () => {
    try {
      const rep = await ipcCall<EnvironmentReport>('probe_environments');
      setEnvReport(rep);
    } catch {
      // Quiet
    }
  }, []);

  const startFullScan = useCallback(async () => {
    if (scanning) return;
    setGlobalError(null);
    setScanning(true);
    setStatusPill({ key: 'status.scanning', tone: 'amber' });
    setRailPct(null);
    refreshMigration();
    try {
      const res = await ipcCall<{ started: boolean; reason?: string }>('scan');
      if (!res.started) {
        setScanning(false);
        setRailPct(false);
        showToast(res.reason ?? tRef.current('clean.scanRunningToast'));
      }
    } catch (err) {
      setScanning(false);
      setRailPct(false);
      showErr(err);
    }
  }, [scanning, refreshMigration, showToast, showErr]);

  const handleMigrateAsset = useCallback(
    (asset: MigrationAsset) => {
      const tr = tRef.current;
      const assetName = localizeAssetRef.current(asset.id, asset.name).name;
      if (!targetDrive) {
        showToast(tr('mig.noTargetToast'), true);
        return;
      }
      const sep = targetDrive.startsWith('/') ? '/' : '\\';
      const dstPreview = `${targetDrive}${sep}DevClean-Migrated${sep}${asset.id}`;
      setConfirmModal({
        title: tr('mig.confirmTitle'),
        body: (
          <>
            <div>
              {tr('mig.confirmBody1')}
              <strong style={{ color: 'var(--ink)' }}>{assetName}</strong> (
              <span className="mono">{human(asset.size_bytes)}</span>)
              {tr('mig.confirmBody2')}
              <span className="mono" style={{ color: 'var(--emerald-bright)' }}>
                {dstPreview}
              </span>
              .
            </div>
            <div>{tr('mig.confirmBody3')}</div>
          </>
        ),
        confirmText: tr('mig.confirmBtn'),
        onConfirm: async () => {
          setConfirmModal(null);
          setMigrating(true);
          setMigrateTitle(tRef.current('mig.progressTitle', { name: assetName }));
          setMigrateProgress({
            asset_id: asset.id,
            phase: 'preflight',
            files_done: 0,
            files_total: asset.file_count,
            bytes_done: 0,
            bytes_total: asset.size_bytes,
            current_item: tRef.current('mig.preflightItem'),
          });
          setStatusPill({ key: 'status.migrating', params: { name: assetName }, tone: 'amber' });
          setRailPct(5);
          try {
            await ipcCall('migrate_asset', { assetId: asset.id, targetDrive });
          } catch (err) {
            setMigrating(false);
            setMigrateProgress(null);
            setRailPct(false);
            showErr(err);
          }
        },
      });
    },
    [targetDrive, showToast, showErr],
  );

  const handleRollbackMigration = useCallback(
    (migrationId: string, name: string) => {
      const tr = tRef.current;
      setConfirmModal({
        title: tr('mig.rollbackConfirmTitle'),
        body: <div>{tr('mig.rollbackConfirmBody', { name })}</div>,
        confirmText: tr('mig.rollbackConfirmBtn'),
        onConfirm: async () => {
          setConfirmModal(null);
          setMigrating(true);
          setMigrateTitle(tRef.current('mig.rollbackProgressTitle', { name }));
          setMigrateProgress({
            asset_id: migrationId,
            phase: 'rolling_back',
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            current_item: tRef.current('mig.rollbackPreflight'),
          });
          setStatusPill({ key: 'status.rollingBack', params: { name }, tone: 'amber' });
          setRailPct(10);
          try {
            await ipcCall('rollback_migration', { migrationId });
          } catch (err) {
            setMigrating(false);
            setMigrateProgress(null);
            setRailPct(false);
            showErr(err);
          }
        },
      });
    },
    [showErr],
  );

  // Boot: instant cache paint + background refresh + Tauri event listeners
  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    (async () => {
      try {
        const st = await ipcCall<AppStatus>('status');
        if (active) setStatus(st);
      } catch {
        // Offline preview
      }

      try {
        const cached = await ipcCall<MigrationOverview | null>('migration_overview_cached');
        if (active && cached) applyMigrationOverview(cached);
      } catch {
        // First run
      }

      if (active) setStatusPill({ key: 'status.syncingAssets', tone: 'amber' });
      await Promise.all([refreshAudit(), refreshTrend(), refreshMigration()]);
      if (active) setStatusPill({ key: 'status.ready', tone: 'emerald' });
    })();

    (async () => {
      unlisteners.push(
        await ipcListen<{ phase?: string }>('scan://progress', (p) => {
          setStatusPill({
            key: 'status.scanningPhase',
            params: { phase: p?.phase ?? tRef.current('status.probe') },
            tone: 'amber',
          });
        }),
      );
      unlisteners.push(
        await ipcListen('scan://done', async () => {
          setScanning(false);
          setRailPct(false);
          try {
            const rep = await ipcCall<ScanReport>('scan_result');
            setReport(rep);
            setSelectedClean(new Set());
            setStatusPill({
              key: 'status.scanDone',
              params: { count: rep.totals.candidate_count },
              tone: 'emerald',
            });
            refreshTrend();
            showToast(tRef.current('clean.scanDoneToast', { size: human(rep.totals.expected_release) }));
          } catch {
            setStatusPill({ key: 'status.ready', tone: 'emerald' });
          }
        }),
      );
      unlisteners.push(
        await ipcListen('scan://cancelled', () => {
          setScanning(false);
          setRailPct(false);
          setStatusPill({ key: 'status.scanCancelled', tone: 'emerald' });
        }),
      );
      unlisteners.push(
        await ipcListen<IpcError>('scan://error', (err) => {
          setScanning(false);
          setRailPct(false);
          setStatusPill({ key: 'status.scanError', tone: 'crimson' });
          showErr(err);
        }),
      );
      unlisteners.push(
        await ipcListen<MigrationProgress>('migrate://progress', (p) => {
          setMigrateProgress(p);
          const pct = p.bytes_total > 0 ? Math.round((p.bytes_done / p.bytes_total) * 100) : 50;
          setRailPct(pct);
        }),
      );
      unlisteners.push(
        await ipcListen<MigrationManifest>('migrate://done', async (m) => {
          setMigrating(false);
          setMigrateProgress(null);
          setRailPct(false);
          setStatusPill({ key: 'status.migrateDone', tone: 'emerald' });
          showToast(
            m.state === 'RolledBack'
              ? tRef.current('mig.doneRollbackToast', {
                  name: localizeAssetRef.current(m.asset_id, m.asset_name).name,
                })
              : tRef.current('mig.doneMigrateToast', {
                  name: localizeAssetRef.current(m.asset_id, m.asset_name).name,
                  size: human(m.bytes_migrated),
                }),
          );
          await Promise.all([refreshMigration(), refreshAudit()]);
        }),
      );
      unlisteners.push(
        await ipcListen<IpcError>('migrate://error', (err) => {
          setMigrating(false);
          setMigrateProgress(null);
          setRailPct(false);
          setStatusPill({ key: 'status.migrateAborted', tone: 'crimson' });
          showErr(err);
        }),
      );
      unlisteners.push(
        await ipcListen('projects://done', async () => {
          setRailPct(false);
          setStatusPill({ key: 'status.projectsDone', tone: 'emerald' });
          try {
            const res = await ipcCall<ProjectScanResult>('project_result');
            setProjectResult(res);
          } catch {
            // Quiet
          }
        }),
      );
      unlisteners.push(
        await ipcListen<IpcError>('projects://error', (err) => {
          setRailPct(false);
          setStatusPill({ key: 'status.projectsError', tone: 'crimson' });
          showErr(err);
        }),
      );
      unlisteners.push(
        await ipcListen<SentinelAlert>('sentinel://alert', (alert) => {
          if (alert?.triggered) {
            setSentinelAlert(alert);
          } else {
            setSentinelAlert(null);
            if (alert) showToast(formatSentinelRef.current(alert));
          }
        }),
      );
    })();

    return () => {
      active = false;
      unlisteners.forEach((u) => u());
    };
  }, [applyMigrationOverview, refreshAudit, refreshMigration, refreshTrend, showErr, showToast]);

  // Global hotkeys (Ctrl+K, Esc) & pointer spotlight
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCmdKOpen((o) => !o);
      } else if (e.key === 'Escape') {
        setCmdKOpen(false);
        setSettingsOpen(false);
        setShareOpen(false);
        setConfirmModal(null);
      }
    };
    const onPointer = (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      const panel = target?.closest?.('.panel') as HTMLElement | null;
      if (!panel) return;
      const rect = panel.getBoundingClientRect();
      panel.style.setProperty('--mx', `${Math.round(e.clientX - rect.left)}px`);
      panel.style.setProperty('--my', `${Math.round(e.clientY - rect.top)}px`);
    };
    document.addEventListener('keydown', onKey);
    document.addEventListener('pointermove', onPointer);
    return () => {
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('pointermove', onPointer);
    };
  }, []);

  const handleSelectTab = (next: TabId) => {
    setTab(next);
    if (next === 'projects' && !envReport) loadEnvironments();
    if (next === 'audit') refreshAudit();
  };

  // Derived metrics
  const drives = migration?.drives ?? [];
  const nonSysDrives = drives.filter((d) => !d.is_system);
  const sysDrive = drives.find((d) => d.is_system) ?? drives[0] ?? null;
  const dstDrive = drives.find((d) => d.letter === targetDrive) ?? null;
  const assets = migration?.assets ?? [];
  const migratableBytes = migration?.total_migratable_bytes ?? 0;
  const cleanableBytes = report?.totals?.expected_release ?? 0;
  const totalLiberate = migratableBytes + cleanableBytes;
  const totalSplit = humanSplit(totalLiberate);

  const activeBatches = batches.filter(
    (b) => b.status === 'Completed' || b.status === 'PartiallyCompleted',
  );
  const cashoutBytes = activeBatches.reduce(
    (sum, b) => sum + (b.totals?.expected_release ?? 0),
    0,
  );
  const activeMigsCount = manifests.filter((m) => m.state === 'Migrated').length;

  const allocBuckets = useMemo(() => {
    const b = [
      { key: 'ai', label: t('hub.bucket.ai'), color: '#10B981', bytes: 0, tab: 'migrate' as TabId, cat: 'ai_models' as const },
      { key: 'pkg', label: t('hub.bucket.pkg'), color: '#34D399', bytes: 0, tab: 'migrate' as TabId, cat: 'package_store' as const },
      { key: 'sdk', label: t('hub.bucket.sdk'), color: '#8B95A5', bytes: 0, tab: 'migrate' as TabId, cat: 'sdk_and_ide' as const },
      { key: 'clean', label: t('hub.bucket.clean'), color: '#D97706', bytes: cleanableBytes, tab: 'clean' as TabId, cat: 'all' as const },
    ];
    assets.forEach((a) => {
      if (a.category === 'ai_models') b[0].bytes += a.size_bytes;
      else if (a.category === 'package_store') b[1].bytes += a.size_bytes;
      else b[2].bytes += a.size_bytes;
    });
    return b;
  }, [assets, cleanableBytes, t]);
  const allocTotal = allocBuckets.reduce((s, b) => s + b.bytes, 0);

  const filteredAssets = useMemo(
    () => (migrateCat === 'all' ? assets : assets.filter((a) => a.category === migrateCat)),
    [assets, migrateCat],
  );

  const filteredClean = useMemo(() => {
    const list = report?.candidates ?? [];
    const q = cleanSearch.trim().toLowerCase();
    return list.filter((c) => {
      if (cleanLevel !== 'all' && c.level !== cleanLevel) return false;
      if (q && !`${c.tool} ${c.rule_id} ${c.path}`.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [report, cleanLevel, cleanSearch]);

  const selectedCleanBytes = useMemo(() => {
    let bytes = 0;
    (report?.candidates ?? []).forEach((c) => {
      if (selectedClean.has(c.id)) bytes += c.size_physical || 0;
    });
    return bytes;
  }, [report, selectedClean]);

  const filteredProjects = useMemo(() => {
    const all = projectResult?.projects ?? [];
    return all.filter((p) => {
      if (projectFilter === 'worktree') return p.is_worktree;
      if (projectFilter === 'dormant') {
        return p.suggestion === 'ReviewRecommended' || p.suggestion === 'OrphanWorktree';
      }
      return true;
    });
  }, [projectResult, projectFilter]);

  const cmdKItems = useMemo<CmdKItem[]>(() => {
    const base: CmdKItem[] = [
      { label: t('cmdk.fullScan'), sub: 'ACTION · SCAN', run: () => startFullScan() },
      { label: t('cmdk.goHub'), sub: 'VIEW · HUB', run: () => handleSelectTab('hub') },
      { label: t('cmdk.goMigrate'), sub: 'VIEW · MIGRATE', run: () => handleSelectTab('migrate') },
      { label: t('cmdk.goClean'), sub: 'VIEW · CLEAN', run: () => handleSelectTab('clean') },
      { label: t('cmdk.goProjects'), sub: 'VIEW · PROJECTS', run: () => handleSelectTab('projects') },
      { label: t('cmdk.goAudit'), sub: 'VIEW · AUDIT', run: () => handleSelectTab('audit') },
      { label: t('cmdk.shareCard'), sub: 'SHARE · PNG', run: () => setShareOpen(true) },
      { label: t('cmdk.settings'), sub: 'SETTINGS', run: () => setSettingsOpen(true) },
      { label: t('cmdk.switchLang'), sub: 'I18N · EN / 中文', run: () => toggleLocale() },
    ];
    assets.forEach((a) => {
      const locName = localizeAsset(a.id, a.name).name;
      if (a.status === 'ready') {
        base.push({
          label: t('cmdk.migrateAsset', { name: locName, size: human(a.size_bytes) }),
          sub: `MIGRATE · ${a.id}`,
          run: () => {
            handleSelectTab('migrate');
            handleMigrateAsset(a);
          },
        });
      } else if (a.status === 'migrated' && a.migration_id) {
        base.push({
          label: t('cmdk.rollbackAsset', { name: locName }),
          sub: `ROLLBACK · ${a.id}`,
          run: () => {
            handleSelectTab('audit');
            handleRollbackMigration(a.migration_id!, locName);
          },
        });
      }
    });
    return base;
  }, [assets, handleMigrateAsset, handleRollbackMigration, startFullScan, toggleLocale, t, localizeAsset]);

  const handleCopyText = (text: string, label?: string) => {
    navigator.clipboard?.writeText(text).then(() => showToast(label ?? t('common.copied')));
  };

  const handleRunClean = async () => {
    const ids = Array.from(selectedClean);
    if (!ids.length) return;
    try {
      const prep = await ipcCall<{ count?: number; expected_release?: number }>('prepare', { ids });
      setConfirmModal({
        title: t('clean.confirmTitle'),
        body: (
          <>
            <div>
              {t('clean.confirmBody1')}
              <strong style={{ color: 'var(--ink)' }}>{prep.count ?? ids.length}</strong>
              {t('clean.confirmBody2')}
              <span className="mono" style={{ color: 'var(--emerald-bright)' }}>
                {human(prep.expected_release ?? 0)}
              </span>
              {t('clean.confirmBody3')}
            </div>
            <div>{t('clean.confirmBody4')}</div>
          </>
        ),
        confirmText: t('clean.confirmBtn'),
        onConfirm: async () => {
          setConfirmModal(null);
          await ipcCall('clean', { ids });
          setSelectedClean(new Set());
          showToast(t('clean.movedToast'));
          await refreshAudit();
          startFullScan();
        },
      });
    } catch (err) {
      showErr(err);
    }
  };

  return (
    <>
      {railPct !== false && (
        <div className="top-rail-progress">
          <div
            className={`top-rail-bar${railPct === null ? ' indeterminate' : ''}`}
            style={{ width: railPct === null ? '28%' : `${Math.max(4, Math.min(100, railPct))}%` }}
          />
        </div>
      )}

      <div className="shell">
        <Sidebar
          tab={tab}
          onSelectTab={handleSelectTab}
          migrateBadge={assets.some((a) => a.status === 'ready') ? human(migratableBytes) : '0'}
          cleanBadge={report ? human(cleanableBytes) : '—'}
          auditCount={activeMigsCount + activeBatches.length}
          status={status}
          onOpenSettings={() => setSettingsOpen(true)}
        />

        <div className="workspace">
          <header className="topbar">
            <div className="topbar-left">
              <h1>{t(VIEW_KEYS[tab].title)}</h1>
              <span className="topbar-sub">{t(VIEW_KEYS[tab].sub)}</span>
            </div>
            <div className="topbar-right">
              <button
                className="btn sm ghost mono"
                type="button"
                title={t('topbar.langSwitchTitle')}
                onClick={toggleLocale}
                style={{ minWidth: 46, justifyContent: 'center' }}
              >
                {locale === 'en' ? '中文' : 'EN'}
              </button>
              <button
                className="kbd-trigger"
                type="button"
                title={t('topbar.cmdkTitle')}
                onClick={() => setCmdKOpen(true)}
              >
                <span>{t('topbar.cmdk')}</span>
                <span className="kbd">Ctrl K</span>
              </button>
              <div className="status-pill">
                <span
                  className={`pulse-dot${statusPill.tone === 'amber' ? ' amber' : statusPill.tone === 'crimson' ? ' crimson' : ''}`}
                />
                <span>{t(statusPill.key, statusPill.params)}</span>
              </div>
              {scanning && (
                <button
                  className="btn ghost"
                  type="button"
                  onClick={() => ipcCall('cancel_scan').catch(() => {})}
                >
                  {t('topbar.cancel')}
                </button>
              )}
              <button
                className="btn primary"
                type="button"
                disabled={scanning}
                onClick={startFullScan}
              >
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
                  <path d="M2.5 5V3.5a1 1 0 0 1 1-1H5M11 2.5h1.5a1 1 0 0 1 1 1V5M13.5 11v1.5a1 1 0 0 1-1 1H11M5 13.5H3.5a1 1 0 0 1-1-1V11" />
                  <path d="M4 8h8" />
                </svg>
                <span>{t('topbar.fullScan')}</span>
              </button>
            </div>
          </header>

          <main className="viewport">
            <div className="viewport-inner">
              {globalError && (
                <div className="banner error" role="alert">
                  <span>{globalError}</span>
                  <button className="btn sm ghost" type="button" onClick={() => setGlobalError(null)}>
                    {t('common.close')}
                  </button>
                </div>
              )}

              {sentinelAlert && (
                <div className="banner error" role="status">
                  <span>
                    {t('banner.sentinelPrefix')}
                    {formatSentinelAlert(sentinelAlert)}
                  </span>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button
                      className="btn sm primary"
                      type="button"
                      onClick={() => handleSelectTab('migrate')}
                    >
                      {t('banner.goMigrate')}
                    </button>
                    <button
                      className="btn sm ghost"
                      type="button"
                      onClick={() => setSentinelAlert(null)}
                    >
                      {t('common.dismiss')}
                    </button>
                  </div>
                </div>
              )}

              {migrating && migrateProgress && (
                <div className="banner emerald" aria-live="polite">
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 4, minWidth: 0, flex: 1 }}>
                    <div className="mono" style={{ fontSize: 12 }}>{migrateTitle}</div>
                    <div
                      className="mono"
                      style={{ fontSize: 11, opacity: 0.82, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}
                    >
                      [{migrateProgress.phase}] {migrateProgress.current_item} ({human(migrateProgress.bytes_done)} / {human(migrateProgress.bytes_total)})
                    </div>
                  </div>
                  <span className="tag emerald">
                    {migrateProgress.bytes_total > 0
                      ? `${Math.round((migrateProgress.bytes_done / migrateProgress.bytes_total) * 100)}%`
                      : t('common.inProgress')}
                  </span>
                </div>
              )}

              {interrupted.length > 0 && (
                <div className="banner amber">
                  <span>
                    {t('banner.interrupted', {
                      count: interrupted.length,
                      name: localizeAsset(interrupted[0].asset_id, interrupted[0].asset_name).name,
                    })}
                  </span>
                  <button
                    className="btn sm primary"
                    type="button"
                    onClick={async () => {
                      try {
                        await ipcCall('recover_migration', { migrationId: interrupted[0].id });
                        showToast(t('banner.recoverToast'));
                        await Promise.all([refreshAudit(), refreshMigration()]);
                      } catch (err) {
                        showErr(err);
                      }
                    }}
                  >
                    {t('banner.recoverBtn')}
                  </button>
                </div>
              )}

              {cashoutBytes > 0 && (
                <div className="banner amber">
                  <span>
                    {t('banner.cashout', {
                      size: human(cashoutBytes),
                      count: activeBatches.length,
                    })}
                  </span>
                  <button className="btn sm primary" type="button" onClick={() => handleSelectTab('audit')}>
                    {t('banner.cashoutBtn')}
                  </button>
                </div>
              )}

              {/* ══════════ VIEW 1: COMMAND HUB ══════════ */}
              {tab === 'hub' && (
                <section className="view active">
                  <div className="hero-grid">
                    <OrbitalHud
                      drives={drives}
                      migratableBytes={migratableBytes}
                      targetDrive={targetDrive}
                      scanning={scanning}
                      loaded={migration !== null}
                    />

                    <div className="panel reclaim-pod">
                      <div className="panel-head" style={{ marginBottom: 0 }}>
                        <span className="panel-title">{t('hub.reclaimTitle')}</span>
                        <span className="tag emerald">{t('hub.zeroLoss')}</span>
                      </div>
                      <div className="reclaim-big">
                        <span className="reclaim-num">{totalLiberate > 0 ? totalSplit.num : '0.0'}</span>
                        <span className="reclaim-unit">{totalLiberate > 0 ? totalSplit.unit : 'GB'}</span>
                      </div>
                      <div className="split-pills">
                        <button className="split-pill" type="button" onClick={() => handleSelectTab('migrate')}>
                          <span className="split-pill-label">{t('hub.migratableLabel')}</span>
                          <span className="split-pill-val emerald">{human(migratableBytes)}</span>
                        </button>
                        <button className="split-pill" type="button" onClick={() => handleSelectTab('clean')}>
                          <span className="split-pill-label">{t('hub.cleanableLabel')}</span>
                          <span className="split-pill-val">
                            {report ? human(cleanableBytes) : t('hub.pendingScan')}
                          </span>
                        </button>
                      </div>
                      <div style={{ display: 'flex', gap: 8 }}>
                        <button
                          className="btn"
                          type="button"
                          style={{ flex: 1 }}
                          onClick={() => handleSelectTab('migrate')}
                        >
                          <span>{t('hub.enterMigrate')}</span>
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                            <path d="M3.5 8h9m0 0-3.5-3.5M12.5 8 9 11.5" />
                          </svg>
                        </button>
                        <button
                          className="btn ghost"
                          type="button"
                          title={t('hub.shareCardTitle')}
                          onClick={() => setShareOpen(true)}
                        >
                          {t('hub.shareCard')}
                        </button>
                      </div>
                    </div>
                  </div>

                  {/* Interactive Space Allocation Bar */}
                  <div className="panel">
                    <div className="panel-head">
                      <span className="panel-title">{t('hub.allocTitle')}</span>
                      <span className="panel-meta">
                        {allocTotal > 0
                          ? t('hub.allocMeta', { size: human(allocTotal) })
                          : t('hub.allocMetaEmpty')}
                      </span>
                    </div>
                    <div className="alloc-bar">
                      {allocBuckets
                        .filter((b) => b.bytes > 0)
                        .map((b) => (
                          <button
                            key={b.key}
                            className="alloc-seg"
                            type="button"
                            style={{ width: `${Math.max(2, (b.bytes / allocTotal) * 100).toFixed(1)}%`, background: b.color }}
                            title={`${b.label}: ${human(b.bytes)}`}
                            onClick={() => {
                              if (b.tab === 'migrate') setMigrateCat(b.cat);
                              handleSelectTab(b.tab);
                            }}
                          />
                        ))}
                    </div>
                    <div className="alloc-legend">
                      {allocTotal === 0 ? (
                        <span className="panel-meta">{t('hub.allocEmpty')}</span>
                      ) : (
                        allocBuckets
                          .filter((b) => b.bytes > 0)
                          .map((b) => (
                            <button
                              key={b.key}
                              className="legend-chip"
                              type="button"
                              onClick={() => {
                                if (b.tab === 'migrate') setMigrateCat(b.cat);
                                handleSelectTab(b.tab);
                              }}
                            >
                              <span className="legend-dot" style={{ background: b.color }} />
                              <span>{b.label}</span>
                              <span className="mono" style={{ color: 'var(--ash)' }}>{human(b.bytes)}</span>
                            </button>
                          ))
                      )}
                    </div>
                  </div>

                  <TrendChart trend={trend} />

                  {/* Top Heavy Assets Preview */}
                  <div className="panel">
                    <div className="panel-head">
                      <span className="panel-title">{t('hub.topMigrateTitle')}</span>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <select
                          className="select"
                          aria-label={t('hub.targetDriveAria')}
                          value={targetDrive}
                          onChange={(e) => setTargetDrive(e.target.value)}
                        >
                          {nonSysDrives.length === 0 ? (
                            <option value="">{t('hub.noNonSysDrive')}</option>
                          ) : (
                            nonSysDrives.map((d) => {
                              const path = `${d.letter}${d.letter.startsWith('/') ? '/DevClean-Migrated' : '\\DevClean-Migrated'}`;
                              return (
                                <option key={d.letter} value={d.letter}>
                                  {t('hub.driveFreeOption', { path, free: human(d.free_bytes) })}
                                </option>
                              );
                            })
                          )}
                        </select>
                        <button className="btn sm ghost" type="button" onClick={() => handleSelectTab('migrate')}>
                          {t('common.viewAll')}
                        </button>
                      </div>
                    </div>
                    <div className="row-list">
                      {migration === null ? (
                        <>
                          <div className="skeleton-row" />
                          <div className="skeleton-row" />
                        </>
                      ) : assets.length === 0 ? (
                        <div className="empty-box">{t('hub.noHeavyAssets')}</div>
                      ) : (
                        assets.slice(0, 5).map((a) => (
                          <MigrationRow
                            key={a.id}
                            asset={a}
                            targetDrive={targetDrive}
                            migrating={migrating}
                            onMigrate={handleMigrateAsset}
                            onRollback={handleRollbackMigration}
                            onCopyEnv={(cmd) => handleCopyText(cmd, t('hub.envCopied'))}
                          />
                        ))
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 2: LOSSLESS MIGRATE ══════════ */}
              {tab === 'migrate' && (
                <section className="view active">
                  <div className="panel">
                    <div className={`conduit-bar${migrating ? ' active' : ''}`}>
                      <div className="conduit-node">
                        <strong>{sysDrive ? `${sysDrive.letter} SYS` : 'SYS'}</strong>
                        <span>
                          {sysDrive
                            ? t('mig.conduitSys', {
                                pct: sysDrive.used_percent.toFixed(1),
                                free: human(sysDrive.free_bytes),
                              })
                            : t('mig.conduitSysFallback')}
                        </span>
                      </div>
                      <svg className="conduit-svg" viewBox="0 0 420 26" preserveAspectRatio="none" aria-label={t('mig.conduitAria')}>
                        <line x1="0" y1="13" x2="420" y2="13" stroke="rgba(255,255,255,0.08)" strokeWidth="2" />
                        <line className="conduit-stream" x1="0" y1="13" x2="420" y2="13" />
                        <rect x="135" y="3" width="150" height="20" rx="5" fill="#12161C" stroke="rgba(16,185,129,0.45)" strokeWidth="1" />
                        <text x="210" y="16.5" textAnchor="middle" fill="#34D399" fontFamily="JetBrains Mono, Consolas, monospace" fontSize="10">
                          JUNCTION · SHA-256
                        </text>
                      </svg>
                      <div className="conduit-node" style={{ textAlign: 'right' }}>
                        <strong>
                          {dstDrive
                            ? `${dstDrive.letter}${dstDrive.letter.startsWith('/') ? '/DevClean-Migrated' : '\\DevClean-Migrated'}`
                            : t('mig.conduitSelectTarget')}
                        </strong>
                        <span>
                          {dstDrive
                            ? t('mig.conduitTargetFree', { free: human(dstDrive.free_bytes) })
                            : t('mig.conduitTargetFallback')}
                        </span>
                      </div>
                    </div>

                    <div className="toolbar">
                      <div className="seg-tabs">
                        {(
                          [
                            ['all', t('mig.tabAll')],
                            ['ai_models', t('mig.tabAi')],
                            ['package_store', t('mig.tabPkg')],
                            ['sdk_and_ide', t('mig.tabSdk')],
                          ] as const
                        ).map(([k, lbl]) => (
                          <button
                            key={k}
                            className={`seg-tab${migrateCat === k ? ' active' : ''}`}
                            type="button"
                            onClick={() => setMigrateCat(k)}
                          >
                            {lbl}
                          </button>
                        ))}
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                        <span className="panel-meta">{t('mig.targetLabel')}</span>
                        <select
                          className="select"
                          aria-label={t('mig.targetSelectAria')}
                          value={targetDrive}
                          onChange={(e) => setTargetDrive(e.target.value)}
                        >
                          {nonSysDrives.length === 0 ? (
                            <option value="">{t('hub.noNonSysDrive')}</option>
                          ) : (
                            nonSysDrives.map((d) => {
                              const path = `${d.letter}${d.letter.startsWith('/') ? '/DevClean-Migrated' : '\\DevClean-Migrated'}`;
                              return (
                                <option key={d.letter} value={d.letter}>
                                  {t('hub.driveFreeOption', { path, free: human(d.free_bytes) })}
                                </option>
                              );
                            })
                          )}
                        </select>
                        <button
                          className="btn sm ghost"
                          type="button"
                          onClick={async () => {
                            setStatusPill({ key: 'status.probingAssets', tone: 'amber' });
                            await refreshMigration();
                            setStatusPill({ key: 'status.ready', tone: 'emerald' });
                            showToast(t('mig.refreshedToast'));
                          }}
                        >
                          {t('common.refreshProbe')}
                        </button>
                      </div>
                    </div>

                    <div className="row-list" style={{ marginTop: 12 }}>
                      {migration === null ? (
                        <div className="skeleton-row" />
                      ) : filteredAssets.length === 0 ? (
                        <div className="empty-box">{t('mig.emptyCategory')}</div>
                      ) : (
                        filteredAssets.map((a) => (
                          <MigrationRow
                            key={a.id}
                            asset={a}
                            targetDrive={targetDrive}
                            migrating={migrating}
                            onMigrate={handleMigrateAsset}
                            onRollback={handleRollbackMigration}
                            onCopyEnv={(cmd) => handleCopyText(cmd, t('hub.envCopied'))}
                          />
                        ))
                      )}
                    </div>
                  </div>

                  {/* Pro Deep Governance: Custom Directory Lossless Migration */}
                  <div className="panel">
                    <div className="panel-head">
                      <div>
                        <span className="panel-title">{t('pro.customTitle')}</span>
                        <span className="tag emerald" style={{ marginLeft: 8 }}>PRO</span>
                      </div>
                      <span className="panel-meta">{t('pro.customMeta')}</span>
                    </div>
                    <div style={{ display: 'flex', gap: 10 }}>
                      <input
                        className="input"
                        type="text"
                        style={{ flex: 1 }}
                        value={customDir}
                        onChange={(e) => setCustomDir(e.target.value)}
                        placeholder={t('pro.customPlaceholder')}
                      />
                      <button
                        className="btn ghost"
                        type="button"
                        disabled={migrating}
                        onClick={async () => {
                          try {
                            const picked = await ipcCall<string | null>('pick_directory');
                            if (picked) setCustomDir(picked);
                          } catch (err) {
                            showErr(err);
                          }
                        }}
                      >
                        {t('pro.browseBtn')}
                      </button>
                      <button
                        className="btn primary"
                        type="button"
                        disabled={!customDir.trim() || !targetDrive || migrating}
                        onClick={() => {
                          if (!isPro) {
                            setProModalFeature(t('pro.customFeature'));
                            return;
                          }
                          const src = customDir.trim();
                          setConfirmModal({
                            title: t('pro.customConfirmTitle'),
                            body: (
                              <div>
                                {t('pro.customConfirmBody1')}
                                <span className="mono" style={{ color: 'var(--ink)' }}>{src}</span>
                                {t('pro.customConfirmBody2')}
                                <span className="mono" style={{ color: 'var(--emerald-bright)' }}>{targetDrive}</span>
                                {t('pro.customConfirmBody3')}
                              </div>
                            ),
                            confirmText: t('pro.customConfirmBtn'),
                            onConfirm: async () => {
                              setConfirmModal(null);
                              setMigrating(true);
                              setMigrateTitle(t('pro.customProgressTitle', { path: src }));
                              setRailPct(5);
                              try {
                                await ipcCall('migrate_custom_dir', { sourcePath: src, targetDrive });
                                setCustomDir('');
                              } catch (err) {
                                setMigrating(false);
                                setRailPct(false);
                                showErr(err);
                              }
                            },
                          });
                        }}
                      >
                        {t('pro.customBtn')}
                      </button>
                    </div>
                  </div>

                  {/* Junction / Symlink Health Check */}
                  <div className="panel">
                    <div className="panel-head">
                      <div>
                        <span className="panel-title">{t('pro.healthTitle')}</span>
                        <span className="panel-meta" style={{ marginLeft: 10 }}>
                          {healthReport
                            ? t('pro.healthSummary', {
                                healthy: healthReport.healthy_count,
                                total: healthReport.total_active,
                                issues: healthReport.issue_count,
                              })
                            : t('pro.healthMeta')}
                        </span>
                      </div>
                      <button
                        className="btn sm"
                        type="button"
                        disabled={healthLoading}
                        onClick={runHealthCheck}
                      >
                        {healthLoading ? t('pro.healthChecking') : t('pro.healthCheckBtn')}
                      </button>
                    </div>
                    {healthReport && (
                      <div className="row-list">
                        {healthReport.entries.length === 0 ? (
                          <div className="empty-box">{t('pro.healthEmpty')}</div>
                        ) : (
                          healthReport.entries.map((entry) => {
                            const tone =
                              entry.status === 'healthy'
                                ? 'emerald'
                                : entry.status === 'target_offline'
                                  ? 'amber'
                                  : 'crimson';
                            const statusKey = `pro.healthStatus.${entry.status}` as MessageKey;
                            return (
                              <div
                                className="pipe-row"
                                key={entry.migration_id}
                                style={{ gridTemplateColumns: '1fr 1.6fr 130px' }}
                              >
                                <div>
                                  <div className="pipe-title">
                                    <span>{entry.asset_name}</span>
                                    <span className={`tag ${tone}`}>{t(statusKey)}</span>
                                  </div>
                                  <div className="pipe-desc">{entry.detail}</div>
                                </div>
                                <div className="pipe-flow">
                                  <div className="pipe-path">{entry.source_path}</div>
                                  <div className="pipe-path" style={{ color: 'var(--ash)' }}>
                                    → {entry.target_path}
                                  </div>
                                </div>
                                <div style={{ display: 'flex', justifyContent: 'flex-end', alignItems: 'center' }}>
                                  {entry.can_auto_repair ? (
                                    <button
                                      className="btn sm primary"
                                      type="button"
                                      disabled={repairingId === entry.migration_id}
                                      onClick={() => handleRepairLink(entry)}
                                    >
                                      {t('pro.healthRepairBtn')}
                                    </button>
                                  ) : (
                                    <span className="mono" style={{ fontSize: 12, color: 'var(--ash)' }}>
                                      {human(entry.bytes_migrated)}
                                    </span>
                                  )}
                                </div>
                              </div>
                            );
                          })
                        )}
                      </div>
                    )}
                  </div>

                  {/* Pro Deep Governance: Duplicate AI Model Weights Detector & Lossless Hardlink Dedup */}
                  <div className="panel">
                    <div className="panel-head">
                      <div>
                        <span className="panel-title">{t('pro.dedupTitle')}</span>
                        <span className="tag emerald" style={{ marginLeft: 8 }}>PRO</span>
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                        {dedupReport && (
                          <span className="panel-meta">
                            {t('pro.dedupStats', {
                              roots: dedupReport.roots_scanned?.length ?? 0,
                              files: dedupReport.files_scanned,
                              wasted: human(dedupReport.total_wasted_bytes),
                            })}
                          </span>
                        )}
                        <button
                          className="btn sm"
                          type="button"
                          disabled={dedupLoading}
                          onClick={async () => {
                            setDedupLoading(true);
                            try {
                              const rep = await ipcCall<DuplicateModelsReport>('scan_duplicate_models');
                              setDedupReport(rep);
                              showToast(
                                rep.groups.length
                                  ? t('pro.dedupFoundToast', {
                                      count: rep.groups.length,
                                      size: human(rep.total_wasted_bytes),
                                    })
                                  : t('pro.dedupCleanToast'),
                              );
                            } catch (err) {
                              showErr(err);
                            } finally {
                              setDedupLoading(false);
                            }
                          }}
                        >
                          {dedupLoading ? t('pro.dedupScanning') : t('pro.dedupScanBtn')}
                        </button>
                      </div>
                    </div>
                    <div className="row-list">
                      {!dedupReport ? (
                        <div className="empty-box">{t('pro.dedupEmpty')}</div>
                      ) : dedupReport.groups.length === 0 ? (
                        <div className="empty-box">{t('pro.dedupNone')}</div>
                      ) : (
                        dedupReport.groups.map((g) => {
                          const sameVolBytes = g.same_volume_reclaimable_bytes ?? 0;
                          const canLink = sameVolBytes > 0;
                          const linkingThis = dedupApplyingFp === g.fingerprint;
                          const primary = g.recommended_primary_path || g.copies[0]?.path;
                          return (
                            <div
                              className="pipe-row"
                              key={g.fingerprint}
                              style={{ gridTemplateColumns: '1.1fr 1.6fr 145px' }}
                            >
                              <div>
                                <div className="pipe-title">
                                  <span>{g.model_label || `FP:${g.fingerprint.slice(0, 10)}`}</span>
                                  {g.quantization && <span className="tag emerald">{g.quantization}</span>}
                                  <span className="tag amber">{t('pro.dedupCopies', { count: g.copies.length })}</span>
                                </div>
                                <div className="pipe-desc mono">
                                  {t('pro.dedupSingleSize', { size: human(g.size_bytes) })} · FP:{g.fingerprint.slice(0, 10)}
                                </div>
                              </div>
                              <div className="pipe-flow">
                                {isPro && !dedupReport.paths_redacted ? (
                                  g.copies.map((c) => (
                                    <div
                                      key={c.path}
                                      style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}
                                    >
                                      <div
                                        className="pipe-path"
                                        title={t('pro.dedupCopyPathTitle', { path: c.path })}
                                        style={{ cursor: 'pointer', flex: 1, minWidth: 0 }}
                                        onClick={() => handleCopyText(c.path, t('pro.dedupPathCopied'))}
                                      >
                                        [{c.provider}{c.volume ? ` · ${c.volume}` : ''}]
                                        {c.path === primary ? ` ★${t('pro.dedupPrimaryBadge')} ` : ' '}
                                        {c.path}
                                      </div>
                                      <button
                                        className="env-btn"
                                        type="button"
                                        style={{ flexShrink: 0 }}
                                        onClick={() => handleCopyText(c.path, t('pro.dedupPathCopied'))}
                                      >
                                        {t('pro.dedupCopyBtn')}
                                      </button>
                                      <button
                                        className="env-btn"
                                        type="button"
                                        style={{ flexShrink: 0 }}
                                        onClick={() =>
                                          ipcCall('reveal_model_location', { path: c.path }).catch(showErr)
                                        }
                                      >
                                        {t('pro.dedupOpenFolder')}
                                      </button>
                                    </div>
                                  ))
                                ) : (
                                  <>
                                    <div className="pipe-path">
                                      {t('pro.dedupSpread', {
                                        providers: g.copies
                                          .map((c) => `${c.provider}${c.volume ? `(${c.volume})` : ''}`)
                                          .join(' / '),
                                      })}
                                    </div>
                                    <button
                                      className="env-btn"
                                      type="button"
                                      style={{ width: 'fit-content', marginTop: 2 }}
                                      onClick={() => setProModalFeature(t('pro.dedupFeature'))}
                                    >
                                      {t('pro.dedupUnlockBtn')}
                                    </button>
                                  </>
                                )}
                              </div>
                              <div
                                className="pipe-size"
                                style={{
                                  color: 'var(--amber-bright)',
                                  display: 'flex',
                                  flexDirection: 'column',
                                  alignItems: 'flex-end',
                                  gap: 6,
                                }}
                              >
                                <div>
                                  -{human(g.wasted_bytes)}
                                  <small style={{ display: 'block' }}>
                                    {canLink
                                      ? t('pro.dedupSameVolHint', { size: human(sameVolBytes) })
                                      : t('pro.dedupCrossVol')}
                                  </small>
                                </div>
                                {canLink && (
                                  <button
                                    className="btn sm primary"
                                    type="button"
                                    disabled={Boolean(dedupApplyingFp)}
                                    onClick={() => handleDedupHardlink(g)}
                                  >
                                    {linkingThis ? t('pro.dedupLinking') : t('pro.dedupLinkBtn')}
                                  </button>
                                )}
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>

                    {dedupManifests.length > 0 && (
                      <div style={{ marginTop: 14, paddingTop: 12, borderTop: '1px solid var(--hairline)' }}>
                        <div className="panel-meta" style={{ marginBottom: 8 }}>
                          {t('pro.dedupHistoryTitle')}
                        </div>
                        <div className="row-list">
                          {dedupManifests.slice(0, 6).map((m) => (
                            <div
                              className="pipe-row"
                              key={m.id}
                              style={{ gridTemplateColumns: '1fr 1.4fr 140px' }}
                            >
                              <div>
                                <div className="pipe-title">
                                  <span>{m.model_label}</span>
                                  <span className={`tag ${m.state === 'Linked' ? 'emerald' : ''}`}>
                                    {m.state}
                                  </span>
                                </div>
                                <div className="pipe-desc mono">
                                  -{human(m.bytes_reclaimed)} · {m.linked_paths.length} linked
                                </div>
                              </div>
                              <div className="pipe-flow">
                                <div className="pipe-path">{m.primary_path}</div>
                              </div>
                              <div style={{ display: 'flex', justifyContent: 'flex-end', alignItems: 'center' }}>
                                {m.state === 'Linked' && (
                                  <button
                                    className="btn sm ghost"
                                    type="button"
                                    disabled={dedupRollingBackId === m.id}
                                    onClick={() => handleRollbackDedup(m)}
                                  >
                                    {dedupRollingBackId === m.id
                                      ? t('pro.dedupRollingBack')
                                      : t('pro.dedupRollbackBtn')}
                                  </button>
                                )}
                              </div>
                            </div>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 3: SMART CLEAN ══════════ */}
              {tab === 'clean' && (
                <section className="view active">
                  <div className="panel">
                    <div className="toolbar">
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <div className="seg-tabs">
                          {(
                            [
                              ['all', t('clean.tabAll')],
                              ['L1', t('clean.tabL1')],
                              ['L2', t('clean.tabL2')],
                              ['L3', t('clean.tabL3')],
                            ] as const
                          ).map(([k, lbl]) => (
                            <button
                              key={k}
                              className={`seg-tab${cleanLevel === k ? ' active' : ''}`}
                              type="button"
                              onClick={() => setCleanLevel(k)}
                            >
                              {lbl}
                            </button>
                          ))}
                        </div>
                        <input
                          className="input"
                          type="search"
                          placeholder={t('clean.searchPlaceholder')}
                          style={{ width: 180 }}
                          value={cleanSearch}
                          onChange={(e) => setCleanSearch(e.target.value)}
                        />
                      </div>

                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <span className="mono" style={{ fontSize: 12, color: 'var(--ash)' }}>
                          {t('clean.selectedSummary', {
                            count: selectedClean.size,
                            size: human(selectedCleanBytes),
                          })}
                        </span>
                        <button
                          className="btn sm ghost"
                          type="button"
                          onClick={() => {
                            if (!report?.candidates) return;
                            const next = new Set(selectedClean);
                            report.candidates.forEach((c) => {
                              if (c.level === 'L1' && !c.blocked_reason) next.add(c.id);
                            });
                            setSelectedClean(next);
                            showToast(t('clean.selectAllL1Toast'));
                          }}
                        >
                          {t('clean.selectAllL1')}
                        </button>
                        <button
                          className="btn sm primary"
                          type="button"
                          disabled={selectedClean.size === 0}
                          onClick={handleRunClean}
                        >
                          {t('clean.quarantineBtn')}
                        </button>
                      </div>
                    </div>

                    <div className="row-list" style={{ marginTop: 12 }}>
                      {!report?.candidates?.length ? (
                        <div className="empty-box">{t('clean.emptyNoScan')}</div>
                      ) : filteredClean.length === 0 ? (
                        <div className="empty-box">{t('clean.emptyNoMatch')}</div>
                      ) : (
                        filteredClean.map((c) => {
                          const selectable = c.level !== 'L3' && !c.blocked_reason;
                          return (
                            <div className="clean-row" key={c.id}>
                              <input
                                className="clean-check"
                                type="checkbox"
                                checked={selectedClean.has(c.id)}
                                disabled={!selectable}
                                onChange={(e) => {
                                  const next = new Set(selectedClean);
                                  if (e.target.checked) next.add(c.id);
                                  else next.delete(c.id);
                                  setSelectedClean(next);
                                }}
                              />
                              <div style={{ minWidth: 0 }}>
                                <div className="pipe-title">
                                  <span>{c.tool}</span>
                                  {c.level === 'L1' ? (
                                    <span className="tag emerald">{t('clean.tagL1')}</span>
                                  ) : c.level === 'L2' ? (
                                    <span className="tag amber">{t('clean.tagL2')}</span>
                                  ) : (
                                    <span className="tag crimson">{t('clean.tagL3')}</span>
                                  )}
                                  {c.blocked_reason && <span className="tag amber">{c.blocked_reason}</span>}
                                </div>
                                <div className="pipe-path" title={c.path}>{c.path}</div>
                                {c.rebuild_hint && (
                                  <div className="pipe-desc">
                                    {t('clean.rebuildCost', { hint: c.rebuild_hint })}
                                  </div>
                                )}
                              </div>
                              <div className="pipe-size">
                                {human(c.size_physical)}
                                <small>{t('clean.physicalRelease')}</small>
                              </div>
                              <div className="pipe-action">
                                <span className="mono" style={{ fontSize: 11, color: 'var(--steel)' }}>{c.rule_id}</span>
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 4: PROJECTS & ENV ══════════ */}
              {tab === 'projects' && (
                <section className="view active">
                  <div className="two-col">
                    <div className="panel">
                      <div className="panel-head">
                        <span className="panel-title">{t('env.wslTitle')}</span>
                        <span className="panel-meta">{envReport ? human(envReport.wsl.total_bytes) : '—'}</span>
                      </div>
                      <div className="row-list">
                        {!envReport ? (
                          <div className="empty-box">{t('env.wslProbing')}</div>
                        ) : !envReport.wsl.distros?.length ? (
                          <div className="empty-box">{localizeBackendNote(envReport.wsl.note) || t('env.wslEmpty')}</div>
                        ) : (
                          <>
                            {envReport.wsl.distros.map((d) => (
                              <div className="pipe-row" key={d.name} style={{ gridTemplateColumns: '1fr 110px' }}>
                                <div style={{ minWidth: 0 }}>
                                  <div className="pipe-title">
                                    {d.name} <span className="tag">WSL2</span>
                                  </div>
                                  <div className="pipe-path">{d.vhdx_path}</div>
                                </div>
                                <div className="pipe-size">{human(d.size_bytes)}</div>
                              </div>
                            ))}
                            {(() => {
                              const diskpartSteps = envReport.wsl.distros
                                .map((d) => {
                                  const safePath = d.vhdx_path.replace(/'/g, "''");
                                  return `('select vdisk file=' + [char]34 + '${safePath}' + [char]34), 'attach vdisk readonly', 'compact vdisk', 'detach vdisk'`;
                                })
                                .join(', ');
                              const wslCmd = `powershell -NoProfile -Command "wsl --shutdown; ${diskpartSteps} | diskpart"`;
                              return (
                                <div className="cmd-block" style={{ marginTop: 10 }}>
                                  <span>{wslCmd}</span>
                                  <button
                                    className="btn sm ghost"
                                    type="button"
                                    onClick={() => handleCopyText(wslCmd, t('env.cmdCopied'))}
                                  >
                                    {t('common.copy')}
                                  </button>
                                </div>
                              );
                            })()}
                          </>
                        )}
                      </div>
                    </div>

                    <div className="panel">
                      <div className="panel-head">
                        <span className="panel-title">{t('env.dockerTitle')}</span>
                        <span className="panel-meta">
                          {envReport
                            ? t('env.dockerMeta', {
                                total: human(envReport.docker.total_bytes),
                                reclaimable: human(envReport.docker.reclaimable_bytes),
                              })
                            : '—'}
                        </span>
                      </div>
                      <div className="row-list">
                        {!envReport ? (
                          <div className="empty-box">{t('env.dockerProbing')}</div>
                        ) : !envReport.docker.items?.length ? (
                          <div className="empty-box">{localizeBackendNote(envReport.docker.note) || t('env.dockerEmpty')}</div>
                        ) : (
                          <>
                            {envReport.docker.items.map((it) => (
                              <div className="pipe-row" key={it.kind} style={{ gridTemplateColumns: '1fr 120px' }}>
                                <div className="pipe-title">
                                  {it.kind} <span className="tag">{t('env.itemsCount', { count: it.total_count })}</span>
                                </div>
                                <div className="pipe-size">
                                  {it.size_text}
                                  <small>{t('env.reclaimableSmall', { val: it.reclaimable_text })}</small>
                                </div>
                              </div>
                            ))}
                            <div className="cmd-block" style={{ marginTop: 10 }}>
                              <span>docker builder prune -af</span>
                              <button
                                className="btn sm ghost"
                                type="button"
                                onClick={() => handleCopyText('docker builder prune -af', t('env.cmdCopied'))}
                              >
                                {t('common.copy')}
                              </button>
                            </div>
                          </>
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="panel">
                    <div className="panel-head">
                      <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                        <span className="panel-title">{t('proj.title')}</span>
                        <div className="seg-tabs">
                          {(
                            [
                              ['all', t('proj.tabAll')],
                              ['worktree', t('proj.tabWorktree')],
                              ['dormant', t('proj.tabDormant')],
                            ] as const
                          ).map(([k, lbl]) => (
                            <button
                              key={k}
                              className={`seg-tab${projectFilter === k ? ' active' : ''}`}
                              type="button"
                              onClick={() => setProjectFilter(k)}
                            >
                              {lbl}
                            </button>
                          ))}
                        </div>
                        <span className="panel-meta">
                          {projectResult
                            ? t('proj.metaFound', {
                                total: projectResult.projects.length,
                                shown: filteredProjects.length,
                              })
                            : t('proj.metaDefault')}
                        </span>
                      </div>
                      <button
                        className="btn sm"
                        type="button"
                        onClick={async () => {
                          setStatusPill({ key: 'status.projectsScanning', tone: 'amber' });
                          setRailPct(null);
                          await ipcCall('scan_projects', { roots: null }).catch(showErr);
                        }}
                      >
                        {t('proj.scanBtn')}
                      </button>
                    </div>

                    <div className="row-list">
                      {!projectResult ? (
                        <div className="empty-box">{t('proj.emptyNoScan')}</div>
                      ) : filteredProjects.length === 0 ? (
                        <div className="empty-box">{t('proj.emptyNoMatch')}</div>
                      ) : (
                        filteredProjects.slice(0, 80).map((p) => (
                          <div className="pipe-row" key={p.path} style={{ gridTemplateColumns: '1.25fr 0.85fr 100px 180px' }}>
                            <div style={{ minWidth: 0 }}>
                              <div className="pipe-title">
                                <span>{p.name}</span>
                                {p.is_worktree ? (
                                  <span className="tag amber">Worktree</span>
                                ) : (
                                  <span className="tag">Git Repo</span>
                                )}
                                {p.suggestion === 'OrphanWorktree' ? (
                                  <span className="tag crimson">{t('proj.orphanTag')}</span>
                                ) : p.suggestion === 'ReviewRecommended' ? (
                                  <span className="tag amber">{t('proj.dormantTag')}</span>
                                ) : (
                                  <span className="tag emerald">{t('proj.activeTag')}</span>
                                )}
                              </div>
                              <div className="pipe-path">{p.path}</div>
                            </div>
                            <div className="pipe-path">
                              {p.worktree_branch
                                ? t('proj.branchPrefix', { branch: p.worktree_branch })
                                : p.kind || '—'}
                            </div>
                            <div className="pipe-size">
                              {human(p.total_size)}
                              {p.rebuildable_size > 0 && (
                                <small>{t('proj.rebuildable', { size: human(p.rebuildable_size) })}</small>
                              )}
                            </div>
                            <div className="pipe-action" style={{ gap: 6 }}>
                              <button
                                className="btn sm ghost"
                                type="button"
                                onClick={() => {
                                  setCleanLevel('L2');
                                  setCleanSearch(p.name);
                                  handleSelectTab('clean');
                                  if (!report) {
                                    showToast(t('proj.harvestScanToast', { name: p.name }));
                                    startFullScan();
                                  } else {
                                    showToast(t('proj.harvestFilterToast', { name: p.name }));
                                  }
                                }}
                              >
                                {t('proj.harvestBtn')}
                              </button>
                              <button
                                className="btn sm ghost"
                                type="button"
                                onClick={() => ipcCall('open_project_location', { path: p.path }).catch(() => {})}
                              >
                                {t('common.open')}
                              </button>
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 5: AUDIT & ROLLBACK ══════════ */}
              {tab === 'audit' && (
                <section className="view active">
                  <div className="panel">
                    <div className="panel-head">
                      <div>
                        <span className="panel-title">{t('audit.migTitle')}</span>
                        <span className="panel-meta" style={{ marginLeft: 10 }}>{t('audit.migMeta')}</span>
                      </div>
                      <button
                        className="btn sm ghost"
                        type="button"
                        onClick={() => {
                          if (!isPro) {
                            setProModalFeature(t('audit.exportFeature'));
                            return;
                          }
                          const payload = {
                            exported_at: new Date().toISOString(),
                            app_version: status?.app_version ?? '0.1.0',
                            ruleset_version: status?.ruleset_version ?? '1.3.0',
                            license_tier: status?.license?.tier ?? 'pro',
                            migrations: manifests,
                            quarantine_batches: batches,
                          };
                          const blob = new Blob([JSON.stringify(payload, null, 2)], {
                            type: 'application/json',
                          });
                          const url = URL.createObjectURL(blob);
                          const link = document.createElement('a');
                          link.href = url;
                          link.download = `devclean-audit-${new Date().toISOString().slice(0, 10)}.json`;
                          link.click();
                          URL.revokeObjectURL(url);
                          showToast(t('audit.exportedToast'));
                        }}
                      >
                        <span>{t('audit.exportBtn')}</span>
                        {!isPro && <span className="tag emerald" style={{ fontSize: 9, padding: '0 4px' }}>PRO</span>}
                      </button>
                    </div>
                    <div className="row-list">
                      {manifests.length === 0 ? (
                        <div className="empty-box">{t('audit.migEmpty')}</div>
                      ) : (
                        manifests.map((m) => {
                          const locName = localizeAsset(m.asset_id, m.asset_name).name;
                          return (
                          <div className="pipe-row" key={m.id}>
                            <div style={{ minWidth: 0 }}>
                              <div className="pipe-title">
                                <span>{locName}</span>
                                {m.state === 'Migrated' ? (
                                  <span className="tag emerald">{t('audit.stateMigrated')}</span>
                                ) : m.state === 'RolledBack' ? (
                                  <span className="tag">{t('audit.stateRolledBack')}</span>
                                ) : (
                                  <span className="tag crimson">{t('audit.stateAborted')}</span>
                                )}
                              </div>
                              <div className="pipe-desc mono">SHA-256: {m.sha256.slice(0, 16)}…</div>
                            </div>
                            <div className="pipe-flow">
                              <div className="pipe-path">{m.source_path}</div>
                              <div className="pipe-path" style={{ color: 'var(--emerald-bright)' }}>
                                → {m.target_path}
                              </div>
                            </div>
                            <div className="pipe-size">{human(m.bytes_migrated)}</div>
                            <div className="pipe-action">
                              {m.state === 'Migrated' ? (
                                <button
                                  className="btn sm ghost"
                                  type="button"
                                  disabled={migrating}
                                  onClick={() => handleRollbackMigration(m.id, locName)}
                                >
                                  {t('mig.rollbackBtn')}
                                </button>
                              ) : (
                                <span className="panel-meta">—</span>
                              )}
                            </div>
                          </div>
                          );
                        })
                      )}
                    </div>
                  </div>

                  <div className="panel">
                    <div className="panel-head">
                      <span className="panel-title">{t('audit.batchTitle')}</span>
                      <span className="panel-meta">{t('audit.batchMeta')}</span>
                    </div>
                    <div className="row-list">
                      {batches.length === 0 ? (
                        <div className="empty-box">{t('audit.batchEmpty')}</div>
                      ) : (
                        batches.map((b) => {
                          const bid = b.batch_id || 'unknown';
                          const isAct =
                            b.status === 'Completed' || b.status === 'PartiallyCompleted';
                          const bytes = b.totals?.expected_release ?? 0;
                          const itemCount = b.totals?.items ?? b.items?.length ?? 0;
                          return (
                            <div className="pipe-row" key={bid} style={{ gridTemplateColumns: '1.2fr 1fr 110px 180px' }}>
                              <div>
                                <div className="pipe-title mono">
                                  <span>{bid.slice(0, 12)}</span>
                                  {isAct ? (
                                    <span className="tag amber">{t('audit.batchActive')}</span>
                                  ) : b.status === 'RolledBack' ? (
                                    <span className="tag emerald">{t('audit.batchRolledBack')}</span>
                                  ) : b.status === 'Purged' ? (
                                    <span className="tag">{t('audit.batchPurged')}</span>
                                  ) : (
                                    <span className="tag crimson">{b.status}</span>
                                  )}
                                </div>
                                <div className="pipe-desc">
                                  {t('audit.batchItems', { count: itemCount })} · {b.created_at ? b.created_at.slice(0, 19).replace('T', ' ') : ''}
                                </div>
                              </div>
                              <div className="pipe-path">{t('audit.shaProtected')}</div>
                              <div className="pipe-size">{human(bytes)}</div>
                              <div className="pipe-action" style={{ gap: 6 }}>
                                {isAct ? (
                                  <>
                                    <button
                                      className="btn sm ghost"
                                      type="button"
                                      onClick={async () => {
                                        await ipcCall('restore', { batchId: bid }).catch(showErr);
                                        showToast(t('audit.undoToast'));
                                        refreshAudit();
                                      }}
                                    >
                                      {t('audit.undoBtn')}
                                    </button>
                                    <button
                                      className="btn sm danger"
                                      type="button"
                                      onClick={() =>
                                        setConfirmModal({
                                          title: t('audit.purgeTitle'),
                                          body: (
                                            <div>
                                              {t('audit.purgeBody1')}
                                              <span className="mono" style={{ color: 'var(--emerald-bright)' }}>
                                                {human(bytes)}
                                              </span>
                                              {t('audit.purgeBody2')}
                                            </div>
                                          ),
                                          confirmText: t('audit.purgeConfirmBtn'),
                                          danger: true,
                                          requirePurge: true,
                                          onConfirm: async () => {
                                            setConfirmModal(null);
                                            await ipcCall('purge_batch', { batchId: bid, confirm: 'PURGE' }).catch(showErr);
                                            showToast(t('audit.purgedToast', { size: human(bytes) }));
                                            await Promise.all([refreshAudit(), refreshMigration()]);
                                          },
                                        })
                                      }
                                    >
                                      {t('audit.purgeBtn')}
                                    </button>
                                  </>
                                ) : (
                                  <span className="panel-meta">{t('common.completed')}</span>
                                )}
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </div>
                </section>
              )}
            </div>
          </main>
        </div>
      </div>

      <ConfirmModal modal={confirmModal} onClose={() => setConfirmModal(null)} />
      <SettingsDrawer
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        onToast={showToast}
        onLicenseUpdated={(lic) =>
          setStatus((prev) => (prev ? { ...prev, license: lic } : prev))
        }
      />
      <ProUpgradeModal
        open={proModalFeature !== null}
        featureName={proModalFeature ?? t('pro.deepGovFallback')}
        onClose={() => setProModalFeature(null)}
        onActivated={(lic) =>
          setStatus((prev) => (prev ? { ...prev, license: lic } : prev))
        }
        onToast={showToast}
      />
      <ShareCardModal
        open={shareOpen}
        onClose={() => setShareOpen(false)}
        migration={migration}
        report={report}
        appVersion={status?.app_version ?? '0.1.0'}
        onToast={(msg) => showToast(msg)}
      />
      <CommandPalette open={cmdKOpen} items={cmdKItems} onClose={() => setCmdKOpen(false)} />

      {toastMsg && (
        <div className={`toast${toastMsg.isError ? ' error' : ''}`} role="status">
          {toastMsg.text}
        </div>
      )}
    </>
  );
};
