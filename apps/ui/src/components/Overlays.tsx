import React, { useEffect, useRef, useState } from 'react';
import type { AppStatus, CliInstallStatus, MigrationOverview, RulePackage, ScanReport } from '../types';
import { human } from '../lib/format';
import { ipcCall } from '../lib/tauri';
import { useI18n, type Locale } from '../lib/i18n';

export interface ConfirmState {
  title: string;
  body: React.ReactNode;
  confirmText?: string;
  danger?: boolean;
  requirePurge?: boolean;
  onConfirm: () => Promise<void> | void;
}

export const ConfirmModal: React.FC<{
  modal: ConfirmState | null;
  onClose: () => void;
}> = ({ modal, onClose }) => {
  const { t } = useI18n();
  const [typed, setTyped] = useState('');
  useEffect(() => {
    setTyped('');
  }, [modal]);

  if (!modal) return null;
  const blocked = Boolean(modal.requirePurge && typed.trim() !== 'PURGE');

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal">
        <h2>{modal.title}</h2>
        <div className="modal-body">{modal.body}</div>
        {modal.requirePurge && (
          <input
            className="input"
            type="text"
            placeholder={t('confirm.purgePlaceholder')}
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            style={{ width: '100%' }}
            autoFocus
          />
        )}
        <div className="modal-actions">
          <button className="btn ghost" type="button" onClick={onClose}>
            {t('common.cancel')}
          </button>
          <button
            className={`btn ${modal.danger ? 'danger' : 'primary'}`}
            type="button"
            disabled={blocked}
            onClick={() => modal.onConfirm()}
          >
            {modal.confirmText ?? t('confirm.defaultBtn')}
          </button>
        </div>
      </div>
    </div>
  );
};

export const SettingsDrawer: React.FC<{
  open: boolean;
  onClose: () => void;
  onToast: (msg: string, isError?: boolean) => void;
  onLicenseUpdated?: (lic: AppStatus['license']) => void;
}> = ({ open, onClose, onToast, onLicenseUpdated }) => {
  const { locale, setLocale, t, localizeLicenseNote } = useI18n();
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [pkg, setPkg] = useState<RulePackage | null>(null);
  const [includeArtifacts, setIncludeArtifacts] = useState(true);
  const [trayEnabled, setTrayEnabled] = useState(true);
  const [sentinelEnabled, setSentinelEnabled] = useState(true);
  const [thresholdGb, setThresholdGb] = useState(20);
  const [licenseKey, setLicenseKey] = useState('');
  const [rootsText, setRootsText] = useState('');
  const [modelRootsText, setModelRootsText] = useState('');
  const [excludedText, setExcludedText] = useState('');
  const [cliStatus, setCliStatus] = useState<CliInstallStatus | null>(null);
  const [cliBusy, setCliBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    Promise.all([
      ipcCall<AppStatus>('status'),
      ipcCall<RulePackage>('rules'),
      ipcCall<CliInstallStatus>('cli_status').catch(() => null),
    ])
      .then(([st, r, cli]) => {
        setStatus(st);
        setPkg(r);
        setCliStatus(cli);
        setIncludeArtifacts(Boolean(st.include_artifacts));
        if (st.sentinel) {
          setTrayEnabled(st.sentinel.tray_enabled);
          setSentinelEnabled(st.sentinel.sentinel_enabled);
          setThresholdGb(st.sentinel.threshold_gb);
        }
        setRootsText((st.project_roots ?? []).join('\n'));
        setModelRootsText((st.model_roots ?? []).join('\n'));
        setExcludedText((st.excluded_paths ?? []).join('\n'));
      })
      .catch(() => {});
  }, [open]);

  const saveSentinel = async (nextTray: boolean, nextSentinel: boolean, nextGb: number) => {
    setTrayEnabled(nextTray);
    setSentinelEnabled(nextSentinel);
    setThresholdGb(nextGb);
    await ipcCall('set_sentinel_settings', {
      trayEnabled: nextTray,
      sentinelEnabled: nextSentinel,
      thresholdGb: nextGb,
    });
    onToast(t('settings.sentinelSaved'));
  };

  if (!open) return null;
  const rules = pkg?.rules ?? [];
  const l1 = rules.filter((r) => r.level === 'L1').length;
  const l2 = rules.filter((r) => r.level === 'L2').length;
  const l3 = rules.filter((r) => r.level === 'L3' || r.protected).length;

  return (
    <div
      className="drawer-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t('settings.title')}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="drawer">
        <div className="drawer-head">
          <div>
            <div className="panel-title">{t('settings.title')}</div>
            <div className="panel-meta">
              {t('settings.meta', { version: status?.ruleset_version ?? '1.3.0' })}
            </div>
          </div>
          <button className="btn sm ghost" type="button" onClick={onClose}>
            {t('common.close')}
          </button>
        </div>

        <div className="drawer-body">
          <div className="toggle-row">
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--ink)' }}>
                {t('settings.language')}
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                {t('settings.languageDesc')}
              </div>
            </div>
            <select
              className="select"
              aria-label={t('settings.language')}
              value={locale}
              onChange={(e) => setLocale(e.target.value as Locale)}
            >
              <option value="en">English</option>
              <option value="zh">简体中文</option>
            </select>
          </div>

          <div className="toggle-row">
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--ink)' }}>
                {t('settings.includeArtifacts')}
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                {t('settings.includeArtifactsDesc')}
              </div>
            </div>
            <input
              className="clean-check"
              type="checkbox"
              checked={includeArtifacts}
              onChange={async (e) => {
                const next = e.target.checked;
                setIncludeArtifacts(next);
                await ipcCall('set_include_artifacts', { enabled: next });
                onToast(next ? t('settings.includeArtifactsOn') : t('settings.includeArtifactsOff'));
              }}
            />
          </div>

          <div className="toggle-row">
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--ink)' }}>
                {t('settings.tray')}
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                {t('settings.trayDesc')}
              </div>
            </div>
            <input
              className="clean-check"
              type="checkbox"
              checked={trayEnabled}
              onChange={(e) => saveSentinel(e.target.checked, sentinelEnabled, thresholdGb)}
            />
          </div>

          <div className="toggle-row">
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--ink)' }}>
                {t('settings.sentinel')}
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                {t('settings.sentinelDesc')}
              </div>
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <select
                className="select"
                value={thresholdGb}
                disabled={!sentinelEnabled}
                onChange={(e) => saveSentinel(trayEnabled, sentinelEnabled, Number(e.target.value))}
              >
                {[10, 15, 20, 30, 50, 80].map((gb) => (
                  <option key={gb} value={gb}>&lt; {gb} GB</option>
                ))}
              </select>
              <input
                className="clean-check"
                type="checkbox"
                checked={sentinelEnabled}
                onChange={(e) => saveSentinel(trayEnabled, e.target.checked, thresholdGb)}
              />
            </div>
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>{t('settings.rootsLabel')}</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const roots = rootsText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                  await ipcCall('set_project_roots', { roots });
                  onToast(t('settings.rootsSaved', { count: roots.length }));
                }}
              >
                {t('settings.saveRoots')}
              </button>
            </div>
            <textarea
              className="textarea"
              value={rootsText}
              onChange={(e) => setRootsText(e.target.value)}
              placeholder={'D:\\repos\nC:\\Users\\you\\Projects'}
            />
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>{t('settings.modelRootsLabel')}</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const roots = modelRootsText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                  await ipcCall('set_model_roots', { roots });
                  onToast(t('settings.modelRootsSaved', { count: roots.length }));
                }}
              >
                {t('settings.saveModelRoots')}
              </button>
            </div>
            <textarea
              className="textarea"
              value={modelRootsText}
              onChange={(e) => setModelRootsText(e.target.value)}
              placeholder={t('settings.modelRootsPlaceholder')}
            />
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>{t('settings.excludedLabel')}</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const paths = excludedText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                  await ipcCall('set_excluded', { paths });
                  onToast(t('settings.excludedSaved', { count: paths.length }));
                }}
              >
                {t('settings.saveExcluded')}
              </button>
            </div>
            <textarea
              className="textarea"
              value={excludedText}
              onChange={(e) => setExcludedText(e.target.value)}
              placeholder={t('settings.excludedPlaceholder')}
            />
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>{t('settings.licenseTitle')}</span>
              <span className={`tag ${status?.license?.active ? 'emerald' : ''}`}>
                {(status?.license?.tier ?? 'community').toUpperCase()}
              </span>
            </div>
            <div className="panel-meta">
              {localizeLicenseNote(status?.license)}
            </div>
            {status?.license?.active && (
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: '1fr 1fr',
                  gap: '8px 12px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  background: 'var(--obsidian)',
                  border: '1px solid rgba(16, 185, 129, 0.28)',
                  fontSize: 11.5,
                }}
              >
                <div>
                  <div style={{ color: 'var(--ash)', fontSize: 10.5 }}>{t('settings.licenseHolder')}</div>
                  <div className="mono" style={{ color: 'var(--ink)', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                    {status.license.holder ?? '—'}
                  </div>
                </div>
                <div>
                  <div style={{ color: 'var(--ash)', fontSize: 10.5 }}>{t('settings.licenseDevices')}</div>
                  <div className="mono" style={{ color: 'var(--emerald-bright)' }}>
                    {t('settings.licenseDevicesVal', { count: status.license.max_devices })}
                  </div>
                </div>
                <div style={{ gridColumn: '1 / -1', display: 'flex', alignItems: 'center', justifyContent: 'space-between', paddingTop: 4, borderTop: '1px solid var(--hairline)' }}>
                  <span style={{ color: 'var(--ash)' }}>
                    {t('settings.licenseUpdatesUntil')}:{' '}
                    <span className="mono" style={{ color: 'var(--ink)' }}>
                      {status.license.expires_at ? status.license.expires_at.slice(0, 10) : t('settings.licenseLifetime')}
                    </span>
                  </span>
                  <button
                    className="btn sm ghost"
                    type="button"
                    onClick={async () => {
                      const next = await ipcCall<AppStatus['license']>('deactivate_license');
                      setStatus((prev) => (prev ? { ...prev, license: next } : prev));
                      onLicenseUpdated?.(next);
                      onToast(t('settings.deactivatedToast'));
                    }}
                  >
                    {t('settings.deactivate')}
                  </button>
                </div>
              </div>
            )}
            <div style={{ display: 'flex', gap: 8 }}>
              <input
                className="input"
                type="text"
                style={{ flex: 1 }}
                value={licenseKey}
                onChange={(e) => setLicenseKey(e.target.value)}
                placeholder={t('settings.licensePlaceholder')}
              />
              <button
                className="btn sm primary"
                type="button"
                disabled={!licenseKey.trim()}
                onClick={async () => {
                  try {
                    const next = await ipcCall<AppStatus['license']>('activate_license', {
                      key: licenseKey.trim(),
                    });
                    setStatus((prev) => (prev ? { ...prev, license: next } : prev));
                    onLicenseUpdated?.(next);
                    setLicenseKey('');
                    onToast(next?.note ?? t('settings.activatedToast'));
                  } catch (err) {
                    const msg = (err as { message?: string })?.message ?? t('settings.activateFailed');
                    onToast(msg, true);
                  }
                }}
              >
                {t('settings.activate')}
              </button>
            </div>
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>{t('settings.cliTitle')}</span>
              <span className={`tag ${cliStatus?.in_path ? 'emerald' : ''}`}>
                {cliStatus?.in_path
                  ? t('settings.cliInPath')
                  : cliStatus?.bundled
                    ? t('settings.cliNotInPath')
                    : t('settings.cliNotBundled')}
              </span>
            </div>
            <div className="panel-meta">{t('settings.cliDesc')}</div>
            {cliStatus?.binary_path && (
              <div
                className="mono"
                style={{
                  fontSize: 11,
                  color: 'var(--ash)',
                  padding: '6px 10px',
                  borderRadius: 6,
                  background: 'var(--obsidian)',
                  border: '1px solid var(--hairline)',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
                title={cliStatus.binary_path}
              >
                {cliStatus.binary_path}
              </div>
            )}
            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              {!cliStatus?.in_path ? (
                <button
                  className="btn sm primary"
                  type="button"
                  disabled={cliBusy || !cliStatus?.bundled}
                  onClick={async () => {
                    setCliBusy(true);
                    try {
                      const next = await ipcCall<CliInstallStatus>('install_cli_to_path');
                      setCliStatus(next);
                      onToast(t('settings.cliInstalledToast'));
                    } catch (err) {
                      const msg = (err as { message?: string })?.message ?? t('settings.cliOpFailed');
                      onToast(msg, true);
                    } finally {
                      setCliBusy(false);
                    }
                  }}
                >
                  {t('settings.cliInstallBtn')}
                </button>
              ) : (
                <button
                  className="btn sm ghost"
                  type="button"
                  disabled={cliBusy}
                  onClick={async () => {
                    setCliBusy(true);
                    try {
                      const next = await ipcCall<CliInstallStatus>('uninstall_cli_from_path');
                      setCliStatus(next);
                      onToast(t('settings.cliUninstalledToast'));
                    } catch (err) {
                      const msg = (err as { message?: string })?.message ?? t('settings.cliOpFailed');
                      onToast(msg, true);
                    } finally {
                      setCliBusy(false);
                    }
                  }}
                >
                  {t('settings.cliUninstallBtn')}
                </button>
              )}
              <span className="mono" style={{ fontSize: 11, color: 'var(--ash)' }}>
                devclean --help · devclean mcp
              </span>
            </div>
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>{t('settings.rulesTitle')}</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const res = await ipcCall<{ message?: string }>('update_check');
                  onToast(res.message ?? t('settings.upToDateToast'));
                }}
              >
                {t('settings.checkUpdate')}
              </button>
            </div>
            <div className="panel-meta">
              {t('settings.rulesSummary', { total: rules.length, l1, l2, l3 })}
            </div>
            <div className="rule-mini-list">
              {rules.map((r) => (
                <div className="rule-mini-row" key={r.id}>
                  <span
                    className="mono"
                    style={{
                      color: 'var(--ink)',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {r.id}
                  </span>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
                    <span style={{ color: 'var(--ash)' }}>{r.tool}</span>
                    {r.protected || r.level === 'L3' ? (
                      <span className="tag crimson">{t('settings.l3ProtectedTag')}</span>
                    ) : r.level === 'L2' ? (
                      <span className="tag amber">L2</span>
                    ) : (
                      <span className="tag emerald">L1</span>
                    )}
                  </span>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};

export const ShareCardModal: React.FC<{
  open: boolean;
  onClose: () => void;
  migration: MigrationOverview | null;
  report: ScanReport | null;
  appVersion: string;
  onToast: (msg: string) => void;
}> = ({ open, onClose, migration, report, appVersion, onToast }) => {
  const { locale, t, localizeAsset } = useI18n();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    if (!open || !canvasRef.current) return;
    const canvas = canvasRef.current;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const W = canvas.width;
    const H = canvas.height;

    ctx.fillStyle = '#0B0D10';
    ctx.fillRect(0, 0, W, H);
    ctx.strokeStyle = 'rgba(255,255,255,0.04)';
    ctx.lineWidth = 1;
    for (let x = 60; x < W; x += 60) {
      ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, H); ctx.stroke();
    }
    for (let y = 60; y < H; y += 60) {
      ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke();
    }

    ctx.fillStyle = '#12161C';
    ctx.strokeStyle = 'rgba(255,255,255,0.12)';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.roundRect(44, 40, W - 88, H - 80, 18);
    ctx.fill();
    ctx.stroke();

    ctx.fillStyle = '#10B981';
    ctx.fillRect(80, 82, 10, 34);
    ctx.fillStyle = '#F4F6F8';
    ctx.font = '600 30px "Space Grotesk", "Microsoft YaHei UI", sans-serif';
    ctx.fillText(t('share.canvasTitle'), 106, 110);
    ctx.fillStyle = '#8B95A5';
    ctx.font = '500 18px "JetBrains Mono", Consolas, monospace';
    ctx.fillText('DESENSITIZED TELEMETRY · ZERO PATHS · SHA-256 VERIFIED', 80, 146);

    const drives = migration?.drives ?? [];
    const sys = drives.find((d) => d.is_system);
    const migBytes = migration?.total_migratable_bytes ?? 0;
    const cleanBytes = report?.totals?.expected_release ?? 0;
    const total = migBytes + cleanBytes;

    ctx.fillStyle = '#8B95A5';
    ctx.font = '500 18px "Plus Jakarta Sans", "Microsoft YaHei UI", sans-serif';
    ctx.fillText(t('share.canvasReclaimable'), 80, 206);

    ctx.fillStyle = '#10B981';
    ctx.font = '700 84px "JetBrains Mono", Consolas, monospace';
    ctx.fillText(human(total), 80, 294);

    ctx.fillStyle = '#F4F6F8';
    ctx.font = '500 20px "JetBrains Mono", Consolas, monospace';
    ctx.fillText(t('share.canvasSplit', { mig: human(migBytes), clean: human(cleanBytes) }), 80, 342);

    if (sys) {
      ctx.fillStyle = sys.used_percent >= 88 ? '#F87171' : '#F59E0B';
      ctx.font = '600 20px "JetBrains Mono", Consolas, monospace';
      ctx.fillText(
        `SYS ${sys.letter}  ${sys.used_percent.toFixed(1)}% USED  (FREE ${human(sys.free_bytes)} / ${human(sys.total_bytes)})`,
        80,
        388,
      );
    }

    ctx.fillStyle = '#181D25';
    ctx.strokeStyle = 'rgba(255,255,255,0.08)';
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.roundRect(650, 178, 466, 332, 12);
    ctx.fill();
    ctx.stroke();

    ctx.fillStyle = '#8B95A5';
    ctx.font = '600 16px "Plus Jakarta Sans", "Microsoft YaHei UI", sans-serif';
    ctx.fillText(t('share.canvasTopAssets'), 678, 216);

    (migration?.assets ?? []).slice(0, 5).forEach((a, idx) => {
      const y = 266 + idx * 48;
      const locName = localizeAsset(a.id, a.name).name;
      ctx.fillStyle = '#F4F6F8';
      ctx.font = '500 18px "Plus Jakarta Sans", "Microsoft YaHei UI", sans-serif';
      ctx.fillText(locName.slice(0, 22), 678, y);
      ctx.fillStyle = '#34D399';
      ctx.font = '600 18px "JetBrains Mono", Consolas, monospace';
      ctx.textAlign = 'right';
      ctx.fillText(human(a.size_bytes), 1088, y);
      ctx.textAlign = 'left';
    });

    ctx.fillStyle = '#555F70';
    ctx.font = '500 16px "JetBrains Mono", Consolas, monospace';
    ctx.fillText(`DevClean v${appVersion}  ·  Lossless Migration  ·  Local-First`, 80, 552);
  }, [open, migration, report, appVersion, locale, t, localizeAsset]);

  if (!open) return null;

  const copyText = () => {
    const sys = migration?.drives?.find((d) => d.is_system);
    const migBytes = migration?.total_migratable_bytes ?? 0;
    const cleanBytes = report?.totals?.expected_release ?? 0;
    const assets = (migration?.assets ?? []).slice(0, 4);
    const lines = [
      t('share.textHeader'),
      sys
        ? t('share.textSys', {
            letter: sys.letter,
            pct: sys.used_percent.toFixed(1),
            free: human(sys.free_bytes),
            total: human(sys.total_bytes),
          })
        : '',
      t('share.textLiberate', {
        total: human(migBytes + cleanBytes),
        mig: human(migBytes),
        clean: human(cleanBytes),
      }),
      assets.length
        ? t('share.textTop', {
            list: assets.map((a) => `${localizeAsset(a.id, a.name).name} ${human(a.size_bytes)}`).join(' / '),
          })
        : '',
      t('share.textFooter'),
    ].filter(Boolean);
    navigator.clipboard?.writeText(lines.join('\n')).then(() => onToast(t('share.copiedToast')));
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t('share.aria')}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal" style={{ maxWidth: 680 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <h2>{t('share.title')}</h2>
          <span className="tag emerald">{t('share.privacyTag')}</span>
        </div>
        <canvas
          ref={canvasRef}
          width={1200}
          height={630}
          style={{
            width: '100%',
            height: 'auto',
            borderRadius: 8,
            border: '1px solid var(--hairline-active)',
            background: '#0B0D10',
          }}
        />
        <div className="modal-actions">
          <button className="btn ghost" type="button" onClick={onClose}>
            {t('common.close')}
          </button>
          <button className="btn ghost" type="button" onClick={copyText}>
            {t('share.copyTextBtn')}
          </button>
          <button
            className="btn primary"
            type="button"
            onClick={() => {
              if (!canvasRef.current) return;
              const link = document.createElement('a');
              link.download = `devclean-report-${new Date().toISOString().slice(0, 10)}.png`;
              link.href = canvasRef.current.toDataURL('image/png');
              link.click();
              onToast(t('share.savedToast'));
            }}
          >
            {t('share.savePngBtn')}
          </button>
        </div>
      </div>
    </div>
  );
};

export interface CmdKItem {
  label: string;
  sub: string;
  run: () => void;
}

export const CommandPalette: React.FC<{
  open: boolean;
  items: CmdKItem[];
  onClose: () => void;
}> = ({ open, items, onClose }) => {
  const { t } = useI18n();
  const [q, setQ] = useState('');
  const [idx, setIdx] = useState(0);

  useEffect(() => {
    if (open) {
      setQ('');
      setIdx(0);
    }
  }, [open]);

  if (!open) return null;

  const filtered = items
    .filter((it) => !q.trim() || `${it.label} ${it.sub}`.toLowerCase().includes(q.trim().toLowerCase()))
    .slice(0, 12);

  return (
    <div
      className="cmdk-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t('cmdk.aria')}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="cmdk-box">
        <div className="cmdk-input-wrap">
          <span className="mono" style={{ color: 'var(--emerald-bright)' }}>&gt;_</span>
          <input
            className="cmdk-input"
            type="text"
            autoFocus
            value={q}
            onChange={(e) => {
              setQ(e.target.value);
              setIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') {
                e.preventDefault();
                setIdx((i) => Math.min(filtered.length - 1, i + 1));
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                setIdx((i) => Math.max(0, i - 1));
              } else if (e.key === 'Enter' && filtered[idx]) {
                e.preventDefault();
                onClose();
                filtered[idx].run();
              }
            }}
            placeholder={t('cmdk.placeholder')}
          />
          <span className="kbd">ESC</span>
        </div>
        <div className="cmdk-list">
          {filtered.length === 0 ? (
            <div className="empty-box" style={{ margin: 8, padding: 18 }}>
              {t('cmdk.empty')}
            </div>
          ) : (
            filtered.map((it, i) => (
              <button
                key={`${it.sub}-${it.label}`}
                className={`cmdk-item${i === idx ? ' selected' : ''}`}
                type="button"
                onMouseEnter={() => setIdx(i)}
                onClick={() => {
                  onClose();
                  it.run();
                }}
              >
                <span>{it.label}</span>
                <span className="cmdk-item-sub">{it.sub}</span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};

export const ProUpgradeModal: React.FC<{
  open: boolean;
  featureName: string;
  onClose: () => void;
  onActivated: (lic: AppStatus['license']) => void;
  onToast: (msg: string, isError?: boolean) => void;
}> = ({ open, featureName, onClose, onActivated, onToast }) => {
  const { t } = useI18n();
  const [keyInput, setKeyInput] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (open) setKeyInput('');
  }, [open]);

  if (!open) return null;

  const activate = async () => {
    const trimmed = keyInput.trim();
    if (!trimmed) return;
    setBusy(true);
    try {
      const next = await ipcCall<AppStatus['license']>('activate_license', { key: trimmed });
      onActivated(next);
      onToast(next?.note ?? t('proModal.activatedToast'));
      onClose();
    } catch (err) {
      const msg = (err as { message?: string })?.message ?? t('proModal.verifyFailed');
      onToast(msg, true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t('proModal.aria')}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal" style={{ maxWidth: 520 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <h2>{t('proModal.title', { feature: featureName })}</h2>
          <span className="tag emerald">{t('proModal.priceTag')}</span>
        </div>
        <div className="modal-body">
          <div>
            {t('proModal.intro1')}
            <strong style={{ color: 'var(--ink)' }}>Pro</strong>
            {t('proModal.intro2')}
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: '8px 12px', background: 'var(--obsidian)', borderRadius: 8, border: '1px solid var(--hairline)' }}>
            <div>{t('proModal.b1')}</div>
            <div>{t('proModal.b2')}</div>
            <div>{t('proModal.b3')}</div>
            <div>{t('proModal.b4')}</div>
          </div>
          <div style={{ display: 'flex', gap: 8, marginTop: 4 }}>
            <input
              className="input"
              type="text"
              style={{ flex: 1 }}
              value={keyInput}
              onChange={(e) => setKeyInput(e.target.value)}
              placeholder={t('proModal.placeholder')}
              autoFocus
            />
            <button
              className="btn primary"
              type="button"
              disabled={!keyInput.trim() || busy}
              onClick={activate}
            >
              {busy ? t('proModal.verifying') : t('proModal.activateBtn')}
            </button>
          </div>
        </div>
        <div className="modal-actions">
          <button className="btn ghost" type="button" onClick={onClose}>
            {t('proModal.later')}
          </button>
          <button
            className="btn"
            type="button"
            onClick={() => {
              navigator.clipboard?.writeText('https://github.com/paulloo/devclean#pro').then(() =>
                onToast(t('proModal.linkCopied')),
              );
            }}
          >
            {t('proModal.copyLink')}
          </button>
        </div>
      </div>
    </div>
  );
};
