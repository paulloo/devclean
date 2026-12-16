import React from 'react';
import type { DriveInfo } from '../types';
import { human } from '../lib/format';

interface OrbitalHudProps {
  drives: DriveInfo[];
  migratableBytes: number;
  targetDrive: string;
  scanning: boolean;
  loaded: boolean;
}

export const OrbitalHud: React.FC<OrbitalHudProps> = ({
  drives,
  migratableBytes,
  targetDrive,
  scanning,
  loaded,
}) => {
  const sysDrive = drives.find((d) => d.is_system) ?? drives[0] ?? null;
  const pct = sysDrive ? Math.max(0, Math.min(100, sysDrive.used_percent || 0)) : 0;
  const outerCirc = 439.8; // 2 * pi * 70
  const outerOffset = sysDrive ? outerCirc * (1 - pct / 100) : outerCirc;
  const migPct =
    sysDrive && sysDrive.total_bytes > 0
      ? Math.min(pct, (migratableBytes / sysDrive.total_bytes) * 100)
      : 0;
  const arcClass = `orbital-arc-used ${pct >= 88 ? 'crit' : pct >= 75 ? '' : 'ok'}`;
  const statusLabel = pct >= 88 ? '爆红警戒' : pct >= 75 ? '偏满预警' : '状态健康';
  const statusTone = pct >= 88 ? 'crimson' : pct >= 75 ? 'amber' : 'emerald';

  return (
    <div className="panel">
      <div className="panel-head">
        <span className="panel-title">多盘实时遥测 · ORBITAL HUD</span>
        <span className="panel-meta">
          {loaded ? `${drives.length} 个本地固定卷 · 实时容量` : '正在读取本地物理卷…'}
        </span>
      </div>

      <div className="orbital-grid">
        <div className="orbital-col">
          <div className={`orbital-wrap${scanning ? ' scanning' : ''}`}>
            <div className="orbital-radar" />
            <svg className="orbital-svg" viewBox="0 0 168 168" aria-label="系统盘实时水位环">
              <circle className="orbital-track" cx="84" cy="84" r="70" strokeWidth="9" />
              <circle
                className={arcClass}
                cx="84"
                cy="84"
                r="70"
                strokeWidth="9"
                strokeDasharray={outerCirc}
                strokeDashoffset={outerOffset.toFixed(1)}
              />
            </svg>
            <div className="orbital-center">
              <div className="orbital-pct">{sysDrive ? `${pct.toFixed(1)}%` : '—%'}</div>
              <div className="orbital-sub">
                <span className="mono">{sysDrive ? sysDrive.letter : 'SYS'}</span>
                <span> 剩余 </span>
                <span className="mono">{sysDrive ? human(sysDrive.free_bytes) : '—'}</span>
              </div>
              {sysDrive && (
                <span className={`tag ${statusTone}`} style={{ marginTop: 6, fontSize: 10 }}>
                  {statusLabel}
                </span>
              )}
            </div>
          </div>

          <div className="orbital-legend">
            <span>
              <i className={`dot-mini ${statusTone}`} />
              已用 <b className="mono">{pct.toFixed(1)}%</b>
            </span>
            <span>
              <i className="dot-mini emerald" />
              可搬家 <b className="mono">{migPct.toFixed(1)}%</b>
            </span>
          </div>
        </div>

        <div className="drive-list">
          {!loaded ? (
            <>
              <div className="skeleton-row" />
              <div className="skeleton-row" />
            </>
          ) : drives.length === 0 ? (
            <div className="empty-box">未探测到本地固定磁盘。</div>
          ) : (
            drives.map((d) => {
              const isCrit = d.used_percent >= 88;
              const isWarn = d.used_percent >= 75 && !isCrit;
              const freeClass = isCrit
                ? 'drive-free-crit'
                : isWarn
                  ? 'drive-free-warn'
                  : 'drive-free-ok';
              const barClass = isCrit ? 'crit' : isWarn ? 'warn' : '';
              const reclaimPct =
                d.is_system && d.total_bytes > 0
                  ? Math.min(d.used_percent, (migratableBytes / d.total_bytes) * 100)
                  : 0;
              const baseUsedPct = Math.max(0, d.used_percent - reclaimPct);

              return (
                <div className="drive-row" key={d.letter}>
                  <div className="drive-top">
                    <div className="drive-id">
                      <span className="drive-letter">{d.letter}</span>
                      {d.is_system ? (
                        <span className="tag">SYS</span>
                      ) : d.letter === targetDrive ? (
                        <span className="tag emerald">推荐目标盘</span>
                      ) : (
                        <span className="tag">数据卷</span>
                      )}
                    </div>
                    <div className="drive-stats">
                      <strong>{human(d.used_bytes)}</strong>
                      <span>/</span>
                      <span>{human(d.total_bytes)}</span>
                      <span className={freeClass}>
                        可用 {human(d.free_bytes)} ({d.used_percent.toFixed(1)}%)
                      </span>
                    </div>
                  </div>
                  <div className="drive-bar-track">
                    <div
                      className={`drive-bar-used ${barClass}`}
                      style={{ width: `${baseUsedPct.toFixed(1)}%` }}
                    />
                    {reclaimPct > 0.4 && (
                      <div
                        className="drive-bar-reclaim"
                        style={{ width: `${reclaimPct.toFixed(1)}%` }}
                        title={`可无损迁出重资产: ${human(migratableBytes)}`}
                      />
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
};
