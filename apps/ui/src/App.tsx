import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  AppStatus,
  CleanBatch,
  DuplicateModelsReport,
  EnvironmentReport,
  HistoryTrend,
  MigrationAsset,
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

const VIEW_META: Record<TabId, { title: string; sub: string }> = {
  hub:      { title: '空间中枢',   sub: '多盘实时遥测 · 无损搬家与安全释放' },
  migrate:  { title: '无损搬家',   sub: '目录联接 · 不删数据、不坏环境、一键回迁' },
  clean:    { title: '极速清理',   sub: 'L1/L2/L3 硬分级 · 同卷隔离与即时兑现' },
  projects: { title: '项目与环境', sub: 'WSL2 / Docker 只读探测 · 孤儿 Worktree 画像' },
  audit:    { title: '审计与回滚', sub: 'SHA-256 防篡改清单 · 搬家回迁与隔离区释放' },
};

export const App: React.FC = () => {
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

  const [scanning, setScanning] = useState(false);
  const [migrating, setMigrating] = useState(false);
  const [migrateProgress, setMigrateProgress] = useState<MigrationProgress | null>(null);
  const [migrateTitle, setMigrateTitle] = useState('');

  const [statusPill, setStatusPill] = useState<{ text: string; tone: 'emerald' | 'amber' | 'crimson' }>({
    text: '就绪 · 只读探测',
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
      const [m, b, intr] = await Promise.all([
        ipcCall<MigrationManifest[]>('migration_manifests'),
        ipcCall<CleanBatch[]>('batches'),
        ipcCall<MigrationManifest[]>('interrupted_migrations'),
      ]);
      setManifests(m ?? []);
      setBatches(b ?? []);
      setInterrupted(intr ?? []);
    } catch {
      // Quiet on startup
    }
  }, []);

  const refreshTrend = useCallback(async () => {
    try {
      const t = await ipcCall<HistoryTrend>('scan_history');
      setTrend(t);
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
    setStatusPill({ text: '正在全盘扫描…', tone: 'amber' });
    setRailPct(null);
    refreshMigration();
    try {
      const res = await ipcCall<{ started: boolean; reason?: string }>('scan');
      if (!res.started) {
        setScanning(false);
        setRailPct(false);
        showToast(res.reason ?? '扫描正在进行中');
      }
    } catch (err) {
      setScanning(false);
      setRailPct(false);
      showErr(err);
    }
  }, [scanning, refreshMigration, showToast, showErr]);

  const handleMigrateAsset = useCallback(
    (asset: MigrationAsset) => {
      if (!targetDrive) {
        showToast('未找到可用的非系统目标磁盘', true);
        return;
      }
      const sep = targetDrive.startsWith('/') ? '/' : '\\';
      const dstPreview = `${targetDrive}${sep}DevClean-Migrated${sep}${asset.id}`;
      setConfirmModal({
        title: '确认无损搬家',
        body: (
          <>
            <div>
              即将把 <strong style={{ color: 'var(--ink)' }}>{asset.name}</strong>（
              <span className="mono">{human(asset.size_bytes)}</span>）无损迁至{' '}
              <span className="mono" style={{ color: 'var(--emerald-bright)' }}>
                {dstPreview}
              </span>
              。
            </div>
            <div>
              原位置将自动创建透明 <strong>目录联接</strong>，所有开发工具与模型调用不受影响，且随时可在「审计与回滚」一键回迁。
            </div>
          </>
        ),
        confirmText: '开始无损搬家',
        onConfirm: async () => {
          setConfirmModal(null);
          setMigrating(true);
          setMigrateTitle(`无损搬家进行中 · ${asset.name}`);
          setMigrateProgress({
            asset_id: asset.id,
            phase: 'preflight',
            files_done: 0,
            files_total: asset.file_count,
            bytes_done: 0,
            bytes_total: asset.size_bytes,
            current_item: '正在校验磁盘空间与进程占用…',
          });
          setStatusPill({ text: `正在搬家: ${asset.name}`, tone: 'amber' });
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
      setConfirmModal({
        title: '确认一键回迁',
        body: (
          <div>
            将把 <strong style={{ color: 'var(--ink)' }}>{name}</strong> 的全部数据无损拷回原路径，并移除目录联接。
          </div>
        ),
        confirmText: '执行一键回迁',
        onConfirm: async () => {
          setConfirmModal(null);
          setMigrating(true);
          setMigrateTitle(`无损回迁进行中 · ${name}`);
          setMigrateProgress({
            asset_id: migrationId,
            phase: 'rolling_back',
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            current_item: '正在校验 SHA-256 清单…',
          });
          setStatusPill({ text: `正在回迁: ${name}`, tone: 'amber' });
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

      if (active) setStatusPill({ text: '后台同步重资产…', tone: 'amber' });
      await Promise.all([refreshAudit(), refreshTrend(), refreshMigration()]);
      if (active) setStatusPill({ text: '就绪 · 只读探测', tone: 'emerald' });
    })();

    (async () => {
      unlisteners.push(
        await ipcListen<{ phase?: string }>('scan://progress', (p) => {
          setStatusPill({ text: `扫描中 · ${p?.phase ?? '探测'}`, tone: 'amber' });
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
            setStatusPill({ text: `扫描完成 · 发现 ${rep.totals.candidate_count} 项`, tone: 'emerald' });
            refreshTrend();
            showToast(`扫描完成：可安全清理 ${human(rep.totals.expected_release)}`);
          } catch {
            setStatusPill({ text: '就绪 · 只读探测', tone: 'emerald' });
          }
        }),
      );
      unlisteners.push(
        await ipcListen('scan://cancelled', () => {
          setScanning(false);
          setRailPct(false);
          setStatusPill({ text: '已取消扫描', tone: 'emerald' });
        }),
      );
      unlisteners.push(
        await ipcListen<IpcError>('scan://error', (err) => {
          setScanning(false);
          setRailPct(false);
          setStatusPill({ text: '扫描出错', tone: 'crimson' });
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
          setStatusPill({ text: '无损搬家操作已完成', tone: 'emerald' });
          showToast(
            m.state === 'RolledBack'
              ? `已无损回迁 ${m.asset_name}`
              : `无损搬家完成：${m.asset_name} (${human(m.bytes_migrated)})`,
          );
          await Promise.all([refreshMigration(), refreshAudit()]);
        }),
      );
      unlisteners.push(
        await ipcListen<IpcError>('migrate://error', (err) => {
          setMigrating(false);
          setMigrateProgress(null);
          setRailPct(false);
          setStatusPill({ text: '搬家已安全中止', tone: 'crimson' });
          showErr(err);
        }),
      );
      unlisteners.push(
        await ipcListen('projects://done', async () => {
          setRailPct(false);
          setStatusPill({ text: '工程扫描完成', tone: 'emerald' });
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
          setStatusPill({ text: '工程扫描出错', tone: 'crimson' });
          showErr(err);
        }),
      );
      unlisteners.push(
        await ipcListen<SentinelAlert>('sentinel://alert', (alert) => {
          if (alert?.triggered) {
            setSentinelAlert(alert);
          } else {
            setSentinelAlert(null);
            if (alert?.message) showToast(alert.message);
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
      { key: 'ai', label: 'AI 模型与缓存', color: '#10B981', bytes: 0, tab: 'migrate' as TabId, cat: 'ai_models' as const },
      { key: 'pkg', label: '包管理器仓库', color: '#34D399', bytes: 0, tab: 'migrate' as TabId, cat: 'package_store' as const },
      { key: 'sdk', label: 'SDK 与 IDE 工作区', color: '#8B95A5', bytes: 0, tab: 'migrate' as TabId, cat: 'sdk_and_ide' as const },
      { key: 'clean', label: '可清理缓存与构建产物', color: '#D97706', bytes: cleanableBytes, tab: 'clean' as TabId, cat: 'all' as const },
    ];
    assets.forEach((a) => {
      if (a.category === 'ai_models') b[0].bytes += a.size_bytes;
      else if (a.category === 'package_store') b[1].bytes += a.size_bytes;
      else b[2].bytes += a.size_bytes;
    });
    return b;
  }, [assets, cleanableBytes]);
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
      { label: '全盘扫描（缓存 + 重资产）', sub: 'ACTION · SCAN', run: () => startFullScan() },
      { label: '切换到：空间中枢', sub: 'VIEW · HUB', run: () => handleSelectTab('hub') },
      { label: '切换到：无损搬家工作台', sub: 'VIEW · MIGRATE', run: () => handleSelectTab('migrate') },
      { label: '切换到：极速清理 (L1/L2/L3)', sub: 'VIEW · CLEAN', run: () => handleSelectTab('clean') },
      { label: '切换到：项目与环境 (WSL2/Docker)', sub: 'VIEW · PROJECTS', run: () => handleSelectTab('projects') },
      { label: '切换到：审计与回滚', sub: 'VIEW · AUDIT', run: () => handleSelectTab('audit') },
      { label: '生成脱敏 AI 磁盘体检战报卡', sub: 'SHARE · PNG', run: () => setShareOpen(true) },
      { label: '打开规则与设置抽屉', sub: 'SETTINGS', run: () => setSettingsOpen(true) },
    ];
    assets.forEach((a) => {
      if (a.status === 'ready') {
        base.push({
          label: `无损搬家：${a.name} (${human(a.size_bytes)})`,
          sub: `MIGRATE · ${a.id}`,
          run: () => {
            handleSelectTab('migrate');
            handleMigrateAsset(a);
          },
        });
      } else if (a.status === 'migrated' && a.migration_id) {
        base.push({
          label: `一键回迁：${a.name}`,
          sub: `ROLLBACK · ${a.id}`,
          run: () => {
            handleSelectTab('audit');
            handleRollbackMigration(a.migration_id!, a.name);
          },
        });
      }
    });
    return base;
  }, [assets, handleMigrateAsset, handleRollbackMigration, startFullScan]);

  const handleCopyText = (text: string, label = '已复制到剪贴板') => {
    navigator.clipboard?.writeText(text).then(() => showToast(label));
  };

  const handleRunClean = async () => {
    const ids = Array.from(selectedClean);
    if (!ids.length) return;
    try {
      const prep = await ipcCall<{ count?: number; expected_release?: number }>('prepare', { ids });
      setConfirmModal({
        title: '移入安全隔离区',
        body: (
          <>
            <div>
              将把 <strong style={{ color: 'var(--ink)' }}>{prep.count ?? ids.length}</strong> 项缓存移入同卷隔离区（预计可释放{' '}
              <span className="mono" style={{ color: 'var(--emerald-bright)' }}>
                {human(prep.expected_release ?? 0)}
              </span>
              ）。
            </div>
            <div>移动为毫秒级原子操作，随时可整批撤销；确认无误后在「审计与回滚」点击彻底释放即可返还磁盘空间。</div>
          </>
        ),
        confirmText: '移入隔离区',
        onConfirm: async () => {
          setConfirmModal(null);
          await ipcCall('clean', { ids });
          setSelectedClean(new Set());
          showToast('已安全移入隔离区，可点击顶部横幅立即兑现空间');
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
              <h1>{VIEW_META[tab].title}</h1>
              <span className="topbar-sub">{VIEW_META[tab].sub}</span>
            </div>
            <div className="topbar-right">
              <button
                className="kbd-trigger"
                type="button"
                title="打开极客指令面板 (Ctrl+K)"
                onClick={() => setCmdKOpen(true)}
              >
                <span>指令面板</span>
                <span className="kbd">Ctrl K</span>
              </button>
              <div className="status-pill">
                <span
                  className={`pulse-dot${statusPill.tone === 'amber' ? ' amber' : statusPill.tone === 'crimson' ? ' crimson' : ''}`}
                />
                <span>{statusPill.text}</span>
              </div>
              {scanning && (
                <button
                  className="btn ghost"
                  type="button"
                  onClick={() => ipcCall('cancel_scan').catch(() => {})}
                >
                  取消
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
                <span>全盘扫描</span>
              </button>
            </div>
          </header>

          <main className="viewport">
            <div className="viewport-inner">
              {globalError && (
                <div className="banner error" role="alert">
                  <span>{globalError}</span>
                  <button className="btn sm ghost" type="button" onClick={() => setGlobalError(null)}>
                    关闭
                  </button>
                </div>
              )}

              {sentinelAlert && (
                <div className="banner error" role="status">
                  <span>哨兵预警：{sentinelAlert.message}</span>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button
                      className="btn sm primary"
                      type="button"
                      onClick={() => handleSelectTab('migrate')}
                    >
                      去无损搬家
                    </button>
                    <button
                      className="btn sm ghost"
                      type="button"
                      onClick={() => setSentinelAlert(null)}
                    >
                      忽略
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
                      : '进行中'}
                  </span>
                </div>
              )}

              {interrupted.length > 0 && (
                <div className="banner amber">
                  <span>
                    检测到 {interrupted.length} 条上次异常中断的无损搬家任务（{interrupted[0].asset_name}），可一键安全自愈恢复原目录。
                  </span>
                  <button
                    className="btn sm primary"
                    type="button"
                    onClick={async () => {
                      try {
                        await ipcCall('recover_migration', { migrationId: interrupted[0].id });
                        showToast('中断任务已安全自愈，原目录已恢复');
                        await Promise.all([refreshAudit(), refreshMigration()]);
                      } catch (err) {
                        showErr(err);
                      }
                    }}
                  >
                    一键自愈恢复
                  </button>
                </div>
              )}

              {cashoutBytes > 0 && (
                <div className="banner amber">
                  <span>
                    隔离区当前暂存 {human(cashoutBytes)}（{activeBatches.length} 个批次），确认环境正常后可立即彻底释放到磁盘。
                  </span>
                  <button className="btn sm primary" type="button" onClick={() => handleSelectTab('audit')}>
                    立即兑现空间
                  </button>
                </div>
              )}

              {/* ══════════ VIEW 1: 空间中枢 ══════════ */}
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
                        <span className="panel-title">可立即解放空间</span>
                        <span className="tag emerald">零数据丢失保障</span>
                      </div>
                      <div className="reclaim-big">
                        <span className="reclaim-num">{totalLiberate > 0 ? totalSplit.num : '0.0'}</span>
                        <span className="reclaim-unit">{totalLiberate > 0 ? totalSplit.unit : 'GB'}</span>
                      </div>
                      <div className="split-pills">
                        <button className="split-pill" type="button" onClick={() => handleSelectTab('migrate')}>
                          <span className="split-pill-label">可无损搬家 (重资产)</span>
                          <span className="split-pill-val emerald">{human(migratableBytes)}</span>
                        </button>
                        <button className="split-pill" type="button" onClick={() => handleSelectTab('clean')}>
                          <span className="split-pill-label">可一键安全清理 (L1)</span>
                          <span className="split-pill-val">{report ? human(cleanableBytes) : '待扫描'}</span>
                        </button>
                      </div>
                      <div style={{ display: 'flex', gap: 8 }}>
                        <button
                          className="btn"
                          type="button"
                          style={{ flex: 1 }}
                          onClick={() => handleSelectTab('migrate')}
                        >
                          <span>进入无损搬家</span>
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                            <path d="M3.5 8h9m0 0-3.5-3.5M12.5 8 9 11.5" />
                          </svg>
                        </button>
                        <button
                          className="btn ghost"
                          type="button"
                          title="生成零路径脱敏体检战报图"
                          onClick={() => setShareOpen(true)}
                        >
                          战报卡
                        </button>
                      </div>
                    </div>
                  </div>

                  {/* Interactive Space Allocation Bar */}
                  <div className="panel">
                    <div className="panel-head">
                      <span className="panel-title">开发与 AI 空间分布透视</span>
                      <span className="panel-meta">
                        {allocTotal > 0 ? `已识别开发与 AI 占用 ${human(allocTotal)} · 点击图例直达治理` : '等待扫描以汇总分布'}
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
                        <span className="panel-meta">暂无可统计的开发与 AI 重资产，点击右上角「全盘扫描」。</span>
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
                      <span className="panel-title">系统盘重资产无损迁出 · Top 推荐</span>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <select
                          className="select"
                          aria-label="目标磁盘"
                          value={targetDrive}
                          onChange={(e) => setTargetDrive(e.target.value)}
                        >
                          {nonSysDrives.length === 0 ? (
                            <option value="">未检测到非系统数据盘</option>
                          ) : (
                            nonSysDrives.map((d) => (
                              <option key={d.letter} value={d.letter}>
                                {d.letter}
                                {d.letter.startsWith('/') ? '/DevClean-Migrated' : '\\DevClean-Migrated'} (可用 {human(d.free_bytes)})
                              </option>
                            ))
                          )}
                        </select>
                        <button className="btn sm ghost" type="button" onClick={() => handleSelectTab('migrate')}>
                          查看全部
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
                        <div className="empty-box">未检测到需要搬家的重型开发或 AI 模型目录。</div>
                      ) : (
                        assets.slice(0, 5).map((a) => (
                          <MigrationRow
                            key={a.id}
                            asset={a}
                            targetDrive={targetDrive}
                            migrating={migrating}
                            onMigrate={handleMigrateAsset}
                            onRollback={handleRollbackMigration}
                            onCopyEnv={(cmd) => handleCopyText(cmd, '环境变量命令已复制')}
                          />
                        ))
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 2: 无损搬家 ══════════ */}
              {tab === 'migrate' && (
                <section className="view active">
                  <div className="panel">
                    <div className={`conduit-bar${migrating ? ' active' : ''}`}>
                      <div className="conduit-node">
                        <strong>{sysDrive ? `${sysDrive.letter} SYS` : 'SYS'}</strong>
                        <span>
                          {sysDrive
                            ? `已用 ${sysDrive.used_percent.toFixed(1)}% · 余 ${human(sysDrive.free_bytes)}`
                            : '系统盘重资产'}
                        </span>
                      </div>
                      <svg className="conduit-svg" viewBox="0 0 420 26" preserveAspectRatio="none" aria-label="无损联接数据流管线">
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
                            : '请选择目标盘'}
                        </strong>
                        <span>{dstDrive ? `目标盘可用 ${human(dstDrive.free_bytes)}` : '目标数据卷'}</span>
                      </div>
                    </div>

                    <div className="toolbar">
                      <div className="seg-tabs">
                        {(
                          [
                            ['all', '全部资产'],
                            ['ai_models', 'AI 模型与框架'],
                            ['package_store', '包管理器仓库'],
                            ['sdk_and_ide', 'SDK 与 IDE'],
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
                        <span className="panel-meta">目标盘:</span>
                        <select
                          className="select"
                          aria-label="选择搬家目标盘"
                          value={targetDrive}
                          onChange={(e) => setTargetDrive(e.target.value)}
                        >
                          {nonSysDrives.length === 0 ? (
                            <option value="">未检测到非系统数据盘</option>
                          ) : (
                            nonSysDrives.map((d) => (
                              <option key={d.letter} value={d.letter}>
                                {d.letter}
                                {d.letter.startsWith('/') ? '/DevClean-Migrated' : '\\DevClean-Migrated'} (可用 {human(d.free_bytes)})
                              </option>
                            ))
                          )}
                        </select>
                        <button
                          className="btn sm ghost"
                          type="button"
                          onClick={async () => {
                            setStatusPill({ text: '正在探测重资产…', tone: 'amber' });
                            await refreshMigration();
                            setStatusPill({ text: '就绪 · 只读探测', tone: 'emerald' });
                            showToast('磁盘与重资产探测已刷新');
                          }}
                        >
                          刷新探测
                        </button>
                      </div>
                    </div>

                    <div className="row-list" style={{ marginTop: 12 }}>
                      {migration === null ? (
                        <div className="skeleton-row" />
                      ) : filteredAssets.length === 0 ? (
                        <div className="empty-box">当前分类下未发现可迁出资产。</div>
                      ) : (
                        filteredAssets.map((a) => (
                          <MigrationRow
                            key={a.id}
                            asset={a}
                            targetDrive={targetDrive}
                            migrating={migrating}
                            onMigrate={handleMigrateAsset}
                            onRollback={handleRollbackMigration}
                            onCopyEnv={(cmd) => handleCopyText(cmd, '环境变量命令已复制')}
                          />
                        ))
                      )}
                    </div>
                  </div>

                  {/* Pro Deep Governance: Custom Directory Lossless Migration */}
                  <div className="panel">
                    <div className="panel-head">
                      <div>
                        <span className="panel-title">自定义目录无损搬家</span>
                        <span className="tag emerald" style={{ marginLeft: 8 }}>PRO</span>
                      </div>
                      <span className="panel-meta">支持 ComfyUI / 微信 / 自定义模型目录 · 自动拦截系统盘根与 L3 目录</span>
                    </div>
                    <div style={{ display: 'flex', gap: 10 }}>
                      <input
                        className="input"
                        type="text"
                        style={{ flex: 1 }}
                        value={customDir}
                        onChange={(e) => setCustomDir(e.target.value)}
                        placeholder="输入要无损迁出的绝对目录路径（如 C:\Users\you\ComfyUI\models）"
                      />
                      <button
                        className="btn primary"
                        type="button"
                        disabled={!customDir.trim() || !targetDrive || migrating}
                        onClick={() => {
                          if (!isPro) {
                            setProModalFeature('自定义目录无损搬家');
                            return;
                          }
                          const src = customDir.trim();
                          setConfirmModal({
                            title: '确认自定义目录无损搬家',
                            body: (
                              <div>
                                将把 <span className="mono" style={{ color: 'var(--ink)' }}>{src}</span> 无损迁至{' '}
                                <span className="mono" style={{ color: 'var(--emerald-bright)' }}>{targetDrive}</span>{' '}
                                并在原路径建立目录联接（带 SHA-256 清单与一键回迁）。
                              </div>
                            ),
                            confirmText: '开始搬家',
                            onConfirm: async () => {
                              setConfirmModal(null);
                              setMigrating(true);
                              setMigrateTitle(`自定义目录无损搬家 · ${src}`);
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
                        无损迁出
                      </button>
                    </div>
                  </div>

                  {/* Pro Deep Governance: Duplicate AI Model Weights Detector */}
                  <div className="panel">
                    <div className="panel-head">
                      <div>
                        <span className="panel-title">同模型多份重复权重侦测（GGUF / Safetensors）</span>
                        <span className="tag emerald" style={{ marginLeft: 8 }}>PRO</span>
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                        {dedupReport && (
                          <span className="panel-meta">
                            已扫 {dedupReport.files_scanned} 文件 · 重复浪费 {human(dedupReport.total_wasted_bytes)}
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
                                  ? `发现 ${rep.groups.length} 组重复大模型权重，可省 ${human(rep.total_wasted_bytes)}`
                                  : '未发现重复下载的大模型权重',
                              );
                            } catch (err) {
                              showErr(err);
                            } finally {
                              setDedupLoading(false);
                            }
                          }}
                        >
                          {dedupLoading ? '指纹比对中…' : '扫描重复大模型'}
                        </button>
                      </div>
                    </div>
                    <div className="row-list">
                      {!dedupReport ? (
                        <div className="empty-box">
                          一键跨 Ollama / LM Studio / HuggingFace / ModelScope 比对 64MB+ 权重文件头尾 SHA-256 指纹（只读扫描，绝不误删）。
                        </div>
                      ) : dedupReport.groups.length === 0 ? (
                        <div className="empty-box">干干净净：未在本地 AI 模型仓库中发现重复存储的权重文件。</div>
                      ) : (
                        dedupReport.groups.map((g) => (
                          <div className="pipe-row" key={g.fingerprint} style={{ gridTemplateColumns: '1fr 1.6fr 120px' }}>
                            <div>
                              <div className="pipe-title mono">
                                <span>FP:{g.fingerprint.slice(0, 10)}</span>
                                <span className="tag amber">{g.copies.length} 份重复</span>
                              </div>
                              <div className="pipe-desc">单份 {human(g.size_bytes)}</div>
                            </div>
                            <div className="pipe-flow">
                              {isPro ? (
                                g.copies.map((c) => (
                                  <div
                                    className="pipe-path"
                                    key={c.path}
                                    title={`点击复制路径: ${c.path}`}
                                    style={{ cursor: 'pointer' }}
                                    onClick={() => handleCopyText(c.path, '重复权重路径已复制')}
                                  >
                                    [{c.provider}] {c.path}
                                  </div>
                                ))
                              ) : (
                                <>
                                  <div className="pipe-path">
                                    分布于：{g.copies.map((c) => c.provider).join(' / ')}（完整路径需 Pro 解锁）
                                  </div>
                                  <button
                                    className="env-btn"
                                    type="button"
                                    style={{ width: 'fit-content', marginTop: 2 }}
                                    onClick={() => setProModalFeature('重复大模型完整路径定位')}
                                  >
                                    解锁 Pro 查看完整路径与去重
                                  </button>
                                </>
                              )}
                            </div>
                            <div className="pipe-size" style={{ color: 'var(--amber-bright)' }}>
                              -{human(g.wasted_bytes)}
                              <small>可省空间</small>
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 3: 极速清理 ══════════ */}
              {tab === 'clean' && (
                <section className="view active">
                  <div className="panel">
                    <div className="toolbar">
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <div className="seg-tabs">
                          {(
                            [
                              ['all', '全部'],
                              ['L1', 'L1 安全直清'],
                              ['L2', 'L2 复核产物'],
                              ['L3', 'L3 硬保护'],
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
                          placeholder="筛选工具或路径…"
                          style={{ width: 180 }}
                          value={cleanSearch}
                          onChange={(e) => setCleanSearch(e.target.value)}
                        />
                      </div>

                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <span className="mono" style={{ fontSize: 12, color: 'var(--ash)' }}>
                          已选 {selectedClean.size} 项 · {human(selectedCleanBytes)}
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
                            showToast('已勾选全部 L1 安全可重建缓存');
                          }}
                        >
                          一键全选 L1
                        </button>
                        <button
                          className="btn sm primary"
                          type="button"
                          disabled={selectedClean.size === 0}
                          onClick={handleRunClean}
                        >
                          移入隔离区
                        </button>
                      </div>
                    </div>

                    <div className="row-list" style={{ marginTop: 12 }}>
                      {!report?.candidates?.length ? (
                        <div className="empty-box">点击右上角「全盘扫描」以发现可清理的缓存与构建产物。</div>
                      ) : filteredClean.length === 0 ? (
                        <div className="empty-box">没有匹配当前筛选条件的候选项。</div>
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
                                    <span className="tag emerald">L1 安全</span>
                                  ) : c.level === 'L2' ? (
                                    <span className="tag amber">L2 复核</span>
                                  ) : (
                                    <span className="tag crimson">L3 硬保护</span>
                                  )}
                                  {c.blocked_reason && <span className="tag amber">{c.blocked_reason}</span>}
                                </div>
                                <div className="pipe-path" title={c.path}>{c.path}</div>
                                {c.rebuild_hint && <div className="pipe-desc">重建代价：{c.rebuild_hint}</div>}
                              </div>
                              <div className="pipe-size">
                                {human(c.size_physical)}
                                <small>物理释放</small>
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

              {/* ══════════ VIEW 4: 项目与环境 ══════════ */}
              {tab === 'projects' && (
                <section className="view active">
                  <div className="two-col">
                    <div className="panel">
                      <div className="panel-head">
                        <span className="panel-title">WSL2 虚拟盘 (只读探测)</span>
                        <span className="panel-meta">{envReport ? human(envReport.wsl.total_bytes) : '—'}</span>
                      </div>
                      <div className="row-list">
                        {!envReport ? (
                          <div className="empty-box">正在探测 WSL2 发行版…</div>
                        ) : !envReport.wsl.distros?.length ? (
                          <div className="empty-box">{envReport.wsl.note || '未检测到 WSL2 发行版'}</div>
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
                            <div className="cmd-block" style={{ marginTop: 10 }}>
                              <span>wsl --shutdown &amp;&amp; Optimize-VHD -Path &quot;&lt;vhdx&gt;&quot; -Mode Full</span>
                              <button
                                className="btn sm ghost"
                                type="button"
                                onClick={() => handleCopyText('wsl --shutdown', '安全命令已复制')}
                              >
                                复制
                              </button>
                            </div>
                          </>
                        )}
                      </div>
                    </div>

                    <div className="panel">
                      <div className="panel-head">
                        <span className="panel-title">Docker 磁盘占用 (只读探测)</span>
                        <span className="panel-meta">
                          {envReport
                            ? `总计 ${human(envReport.docker.total_bytes)} · 可回收 ${human(envReport.docker.reclaimable_bytes)}`
                            : '—'}
                        </span>
                      </div>
                      <div className="row-list">
                        {!envReport ? (
                          <div className="empty-box">正在探测 Docker 镜像与构建缓存…</div>
                        ) : !envReport.docker.items?.length ? (
                          <div className="empty-box">{envReport.docker.note || '未检测到运行中的 Docker'}</div>
                        ) : (
                          <>
                            {envReport.docker.items.map((it) => (
                              <div className="pipe-row" key={it.kind} style={{ gridTemplateColumns: '1fr 120px' }}>
                                <div className="pipe-title">
                                  {it.kind} <span className="tag">{it.total_count} 项</span>
                                </div>
                                <div className="pipe-size">
                                  {it.size_text}
                                  <small>可回收 {it.reclaimable_text}</small>
                                </div>
                              </div>
                            ))}
                            <div className="cmd-block" style={{ marginTop: 10 }}>
                              <span>docker builder prune -af</span>
                              <button
                                className="btn sm ghost"
                                type="button"
                                onClick={() => handleCopyText('docker builder prune -af', '安全命令已复制')}
                              >
                                复制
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
                        <span className="panel-title">本地工程与孤儿 Git Worktree</span>
                        <div className="seg-tabs">
                          {(
                            [
                              ['all', '全部'],
                              ['worktree', 'Worktree'],
                              ['dormant', '长期未活跃'],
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
                            ? `已发现 ${projectResult.projects.length} 个工程 · 当前显示 ${filteredProjects.length}`
                            : '只读画像 · 绝不删除源码'}
                        </span>
                      </div>
                      <button
                        className="btn sm"
                        type="button"
                        onClick={async () => {
                          setStatusPill({ text: '正在扫描本地工程…', tone: 'amber' });
                          setRailPct(null);
                          await ipcCall('scan_projects', { roots: null }).catch(showErr);
                        }}
                      >
                        扫描工程目录
                      </button>
                    </div>

                    <div className="row-list">
                      {!projectResult ? (
                        <div className="empty-box">点击「扫描工程目录」自动识别本地项目与 Agent 遗留的孤儿 Worktree。</div>
                      ) : filteredProjects.length === 0 ? (
                        <div className="empty-box">当前筛选条件下无匹配工程。</div>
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
                                  <span className="tag crimson">孤儿 Worktree</span>
                                ) : p.suggestion === 'ReviewRecommended' ? (
                                  <span className="tag amber">长期未活跃</span>
                                ) : (
                                  <span className="tag emerald">活跃</span>
                                )}
                              </div>
                              <div className="pipe-path">{p.path}</div>
                            </div>
                            <div className="pipe-path">
                              {p.worktree_branch ? `分支: ${p.worktree_branch}` : (p.kind || '—')}
                            </div>
                            <div className="pipe-size">
                              {human(p.total_size)}
                              {p.rebuildable_size > 0 && (
                                <small>可重建 {human(p.rebuildable_size)}</small>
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
                                    showToast(`已定位项目「${p.name}」，正在扫描可重建产物…`);
                                    startFullScan();
                                  } else {
                                    showToast(`已筛选项目「${p.name}」的 L2 可重建产物（源码安全不受影响）`);
                                  }
                                }}
                              >
                                收割产物
                              </button>
                              <button
                                className="btn sm ghost"
                                type="button"
                                onClick={() => ipcCall('open_project_location', { path: p.path }).catch(() => {})}
                              >
                                打开
                              </button>
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* ══════════ VIEW 5: 审计与回滚 ══════════ */}
              {tab === 'audit' && (
                <section className="view active">
                  <div className="panel">
                    <div className="panel-head">
                      <span className="panel-title">无损搬家清单 (目录联接 · 一键回迁)</span>
                      <span className="panel-meta">SHA-256 完整性防篡改校验</span>
                    </div>
                    <div className="row-list">
                      {manifests.length === 0 ? (
                        <div className="empty-box">暂无无损搬家记录。所有通过 DevClean 迁出的目录均会在此留下 SHA-256 校验清单。</div>
                      ) : (
                        manifests.map((m) => (
                          <div className="pipe-row" key={m.id}>
                            <div style={{ minWidth: 0 }}>
                              <div className="pipe-title">
                                <span>{m.asset_name}</span>
                                {m.state === 'Migrated' ? (
                                  <span className="tag emerald">已联接 · 可回迁</span>
                                ) : m.state === 'RolledBack' ? (
                                  <span className="tag">已回迁</span>
                                ) : (
                                  <span className="tag crimson">已中止</span>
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
                                  onClick={() => handleRollbackMigration(m.id, m.asset_name)}
                                >
                                  一键回迁
                                </button>
                              ) : (
                                <span className="panel-meta">—</span>
                              )}
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>

                  <div className="panel">
                    <div className="panel-head">
                      <span className="panel-title">隔离区清理批次 (整批撤销 / 彻底释放空间)</span>
                      <span className="panel-meta">移入隔离区后需点击「彻底释放」才真正返还磁盘容量</span>
                    </div>
                    <div className="row-list">
                      {batches.length === 0 ? (
                        <div className="empty-box">暂无隔离区批次记录。</div>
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
                                    <span className="tag amber">隔离中 · 待释放</span>
                                  ) : b.status === 'RolledBack' ? (
                                    <span className="tag emerald">已整批撤销</span>
                                  ) : b.status === 'Purged' ? (
                                    <span className="tag">已彻底释放</span>
                                  ) : (
                                    <span className="tag crimson">{b.status}</span>
                                  )}
                                </div>
                                <div className="pipe-desc">
                                  {itemCount} 个项目 · {b.created_at ? b.created_at.slice(0, 19).replace('T', ' ') : ''}
                                </div>
                              </div>
                              <div className="pipe-path">SHA-256 清单保护</div>
                              <div className="pipe-size">{human(bytes)}</div>
                              <div className="pipe-action" style={{ gap: 6 }}>
                                {isAct ? (
                                  <>
                                    <button
                                      className="btn sm ghost"
                                      type="button"
                                      onClick={async () => {
                                        await ipcCall('restore', { batchId: bid }).catch(showErr);
                                        showToast('批次已整批撤销恢复');
                                        refreshAudit();
                                      }}
                                    >
                                      撤销
                                    </button>
                                    <button
                                      className="btn sm danger"
                                      type="button"
                                      onClick={() =>
                                        setConfirmModal({
                                          title: '彻底释放隔离区空间',
                                          body: (
                                            <div>
                                              此操作不可逆，将永久删除隔离区备份并立即向磁盘返还{' '}
                                              <span className="mono" style={{ color: 'var(--emerald-bright)' }}>
                                                {human(bytes)}
                                              </span>{' '}
                                              空间。
                                            </div>
                                          ),
                                          confirmText: '彻底释放空间',
                                          danger: true,
                                          requirePurge: true,
                                          onConfirm: async () => {
                                            setConfirmModal(null);
                                            await ipcCall('purge_batch', { batchId: bid, confirm: 'PURGE' }).catch(showErr);
                                            showToast(`已永久释放 ${human(bytes)} 磁盘空间`);
                                            await Promise.all([refreshAudit(), refreshMigration()]);
                                          },
                                        })
                                      }
                                    >
                                      彻底释放
                                    </button>
                                  </>
                                ) : (
                                  <span className="panel-meta">已完成</span>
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
        featureName={proModalFeature ?? '深度治理'}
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
