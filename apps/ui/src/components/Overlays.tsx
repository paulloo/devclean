import React, { useEffect, useRef, useState } from 'react';
import type { AppStatus, MigrationOverview, RulePackage, ScanReport } from '../types';
import { human } from '../lib/format';
import { ipcCall } from '../lib/tauri';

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
            placeholder="请输入 PURGE 确认永久释放空间"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            style={{ width: '100%' }}
            autoFocus
          />
        )}
        <div className="modal-actions">
          <button className="btn ghost" type="button" onClick={onClose}>
            取消
          </button>
          <button
            className={`btn ${modal.danger ? 'danger' : 'primary'}`}
            type="button"
            disabled={blocked}
            onClick={() => modal.onConfirm()}
          >
            {modal.confirmText ?? '确认执行'}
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
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [pkg, setPkg] = useState<RulePackage | null>(null);
  const [includeArtifacts, setIncludeArtifacts] = useState(true);
  const [trayEnabled, setTrayEnabled] = useState(true);
  const [sentinelEnabled, setSentinelEnabled] = useState(true);
  const [thresholdGb, setThresholdGb] = useState(20);
  const [licenseKey, setLicenseKey] = useState('');
  const [rootsText, setRootsText] = useState('');
  const [excludedText, setExcludedText] = useState('');

  useEffect(() => {
    if (!open) return;
    Promise.all([ipcCall<AppStatus>('status'), ipcCall<RulePackage>('rules')])
      .then(([st, r]) => {
        setStatus(st);
        setPkg(r);
        setIncludeArtifacts(Boolean(st.include_artifacts));
        if (st.sentinel) {
          setTrayEnabled(st.sentinel.tray_enabled);
          setSentinelEnabled(st.sentinel.sentinel_enabled);
          setThresholdGb(st.sentinel.threshold_gb);
        }
        setRootsText((st.project_roots ?? []).join('\n'));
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
    onToast('托盘与低空间哨兵配置已保存');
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
      aria-label="规则与设置"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="drawer">
        <div className="drawer-head">
          <div>
            <div className="panel-title">规则与设置</div>
            <div className="panel-meta">
              规则库 v{status?.ruleset_version ?? '1.3.0'} · Ed25519 验签 · L3 硬保护
            </div>
          </div>
          <button className="btn sm ghost" type="button" onClick={onClose}>
            关闭
          </button>
        </div>

        <div className="drawer-body">
          <div className="toggle-row">
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--ink)' }}>
                扫描项目内可重建产物
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                包含 node_modules / target / .venv（L2 需人工勾选）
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
                onToast(next ? '已开启项目内可重建产物扫描' : '已关闭项目内产物扫描');
              }}
            />
          </div>

          <div className="toggle-row">
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--ink)' }}>
                关闭窗口时驻留系统托盘
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                点击窗口关闭按钮时隐藏至托盘，可从托盘右键完全退出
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
                低空间只读哨兵预警
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ash)' }}>
                定时只读检测系统盘余量，绝不静默删文件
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
              <span>工程扫描根目录（每行一个路径）</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const roots = rootsText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                  await ipcCall('set_project_roots', { roots });
                  onToast(`已持久化保存 ${roots.length} 个工程扫描根目录`);
                }}
              >
                保存目录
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
              <span>排除路径白名单（每行一个，永不扫描）</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const paths = excludedText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                  await ipcCall('set_excluded', { paths });
                  onToast(`已持久化保存 ${paths.length} 条排除白名单`);
                }}
              >
                保存白名单
              </button>
            </div>
            <textarea
              className="textarea"
              value={excludedText}
              onChange={(e) => setExcludedText(e.target.value)}
              placeholder="留空表示无额外排除路径"
            />
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>Pro / Team 离线授权（Ed25519 · 零联网验证）</span>
              <span className={`tag ${status?.license?.active ? 'emerald' : ''}`}>
                {(status?.license?.tier ?? 'community').toUpperCase()}
              </span>
            </div>
            <div className="panel-meta">
              {status?.license?.note ?? '开源社区版 · 核心安全引擎永久免费'}
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <input
                className="input"
                type="text"
                style={{ flex: 1 }}
                value={licenseKey}
                onChange={(e) => setLicenseKey(e.target.value)}
                placeholder="输入 DEVCLEAN-... 离线授权码"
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
                    onToast(next?.note ?? '授权已激活');
                  } catch (err) {
                    const msg = (err as { message?: string })?.message ?? '授权码校验失败';
                    onToast(msg, true);
                  }
                }}
              >
                激活
              </button>
            </div>
          </div>

          <div className="field-group">
            <div className="field-label">
              <span>内置规则库与 L3 硬保护清单</span>
              <button
                className="btn sm ghost"
                type="button"
                onClick={async () => {
                  const res = await ipcCall<{ message?: string }>('update_check');
                  onToast(res.message ?? '规则库已是最新签名版本');
                }}
              >
                检查签名更新
              </button>
            </div>
            <div className="panel-meta">
              共 {rules.length} 条规则 · L1 安全 {l1} / L2 复核 {l2} / L3 硬保护 {l3}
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
                      <span className="tag crimson">L3 禁删</span>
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
    ctx.fillText('DevClean · AI 开发者磁盘体检战报', 106, 110);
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
    ctx.fillText('可立即从系统盘解放空间', 80, 206);

    ctx.fillStyle = '#10B981';
    ctx.font = '700 84px "JetBrains Mono", Consolas, monospace';
    ctx.fillText(human(total), 80, 294);

    ctx.fillStyle = '#F4F6F8';
    ctx.font = '500 20px "JetBrains Mono", Consolas, monospace';
    ctx.fillText(`无损搬家 ${human(migBytes)}   |   安全清理 ${human(cleanBytes)}`, 80, 342);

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
    ctx.fillText('TOP 重资产占用（不含任何路径与用户名）', 678, 216);

    (migration?.assets ?? []).slice(0, 5).forEach((a, idx) => {
      const y = 266 + idx * 48;
      ctx.fillStyle = '#F4F6F8';
      ctx.font = '500 18px "Plus Jakarta Sans", "Microsoft YaHei UI", sans-serif';
      ctx.fillText(a.name.slice(0, 16), 678, y);
      ctx.fillStyle = '#34D399';
      ctx.font = '600 18px "JetBrains Mono", Consolas, monospace';
      ctx.textAlign = 'right';
      ctx.fillText(human(a.size_bytes), 1088, y);
      ctx.textAlign = 'left';
    });

    ctx.fillStyle = '#555F70';
    ctx.font = '500 16px "JetBrains Mono", Consolas, monospace';
    ctx.fillText(`DevClean v${appVersion}  ·  Lossless Migration  ·  Local-First`, 80, 552);
  }, [open, migration, report, appVersion]);

  if (!open) return null;

  const copyText = () => {
    const sys = migration?.drives?.find((d) => d.is_system);
    const migBytes = migration?.total_migratable_bytes ?? 0;
    const cleanBytes = report?.totals?.expected_release ?? 0;
    const assets = (migration?.assets ?? []).slice(0, 4);
    const lines = [
      '【DevClean · AI 开发者磁盘体检战报（已脱敏）】',
      sys
        ? `系统盘状态：${sys.letter} 已用 ${sys.used_percent.toFixed(1)}%（剩余 ${human(sys.free_bytes)} / ${human(sys.total_bytes)}）`
        : '',
      `可立即解放：${human(migBytes + cleanBytes)}（无损搬家 ${human(migBytes)} + 安全清理 ${human(cleanBytes)}）`,
      assets.length
        ? 'Top 重资产大户：' + assets.map((a) => `${a.name} ${human(a.size_bytes)}`).join(' / ')
        : '',
      '安全保障：无损联接 · SHA-256 清单可回滚 · 零路径上传',
    ].filter(Boolean);
    navigator.clipboard?.writeText(lines.join('\n')).then(() => onToast('脱敏文本战报已复制'));
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="脱敏体检战报卡"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal" style={{ maxWidth: 680 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <h2>AI 开发者磁盘体检战报卡（已脱敏）</h2>
          <span className="tag emerald">零用户名 · 零路径泄露</span>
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
            关闭
          </button>
          <button className="btn ghost" type="button" onClick={copyText}>
            复制文本战报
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
              onToast('脱敏战报图已保存');
            }}
          >
            保存 PNG 战报图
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
      aria-label="指令面板"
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
            placeholder="输入命令、视图或资产名称（如 huggingface / 扫描 / 战报卡）…"
          />
          <span className="kbd">ESC</span>
        </div>
        <div className="cmdk-list">
          {filtered.length === 0 ? (
            <div className="empty-box" style={{ margin: 8, padding: 18 }}>无匹配指令</div>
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
      onToast(next?.note ?? 'Pro 专业版已激活');
      onClose();
    } catch (err) {
      const msg = (err as { message?: string })?.message ?? '授权码 Ed25519 校验失败';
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
      aria-label="升级 DevClean Pro"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal" style={{ maxWidth: 520 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <h2>解锁 DevClean Pro · {featureName}</h2>
          <span className="tag emerald">¥99 / $29 买断</span>
        </div>
        <div className="modal-body">
          <div>
            核心清理、同卷隔离区回滚与 17 类预置重资产无损搬家永久开源免费。升级 <strong style={{ color: 'var(--ink)' }}>Pro</strong> 解锁深度治理能力：
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: '8px 12px', background: 'var(--obsidian)', borderRadius: 8, border: '1px solid var(--hairline)' }}>
            <div>· 自定义任意目录无损搬家（ComfyUI / 微信 / 游戏与模型目录）</div>
            <div>· 重复大模型权重完整路径定位与跨平台去重</div>
            <div>· Windows + macOS 最多 3 台设备 · 买断含 1 年更新，旧版永久可用</div>
            <div>· 100% 离线 Ed25519 签名验证，零账号绑定、零联网上报</div>
          </div>
          <div style={{ display: 'flex', gap: 8, marginTop: 4 }}>
            <input
              className="input"
              type="text"
              style={{ flex: 1 }}
              value={keyInput}
              onChange={(e) => setKeyInput(e.target.value)}
              placeholder="已有授权码？粘贴 DEVCLEAN-... 立即离线激活"
              autoFocus
            />
            <button
              className="btn primary"
              type="button"
              disabled={!keyInput.trim() || busy}
              onClick={activate}
            >
              {busy ? '验签中…' : '离线激活'}
            </button>
          </div>
        </div>
        <div className="modal-actions">
          <button className="btn ghost" type="button" onClick={onClose}>
            稍后再说
          </button>
          <button
            className="btn"
            type="button"
            onClick={() => {
              navigator.clipboard?.writeText('https://github.com/paulloo/devclean#pro').then(() =>
                onToast('已复制 Pro 授权获取页链接，可在浏览器打开'),
              );
            }}
          >
            复制获取授权链接
          </button>
        </div>
      </div>
    </div>
  );
};
