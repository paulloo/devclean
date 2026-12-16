import React from 'react';
import type { HistoryTrend } from '../types';
import { human, TREND_CAT_LABEL } from '../lib/format';

interface TrendChartProps {
  trend: HistoryTrend | null;
}

export const TrendChart: React.FC<TrendChartProps> = ({ trend }) => {
  const snaps = trend?.snapshots ?? [];

  if (!trend) {
    return (
      <div className="panel">
        <div className="panel-head">
          <span className="panel-title">近 30 天占用趋势 (纯本地汇总 · 零路径留存)</span>
          <span className="panel-meta">正在读取本地趋势快照…</span>
        </div>
        <div className="empty-box" style={{ padding: 16 }}>正在加载趋势数据…</div>
      </div>
    );
  }

  if (snaps.length < 2) {
    return (
      <div className="panel">
        <div className="panel-head">
          <span className="panel-title">近 30 天占用趋势 (纯本地汇总 · 零路径留存)</span>
          <span className="panel-meta">已记录 {snaps.length} 次快照</span>
        </div>
        <div className="empty-box" style={{ padding: 16 }}>
          已记录 {snaps.length} 次本地扫描快照（满 2 次即可绘制 30 天占用变化曲线与增长归因）。
        </div>
      </div>
    );
  }

  const recent = snaps.slice(-20);
  const vals = recent.map((s) => Number(s.expected_release) || 0);
  const maxV = Math.max(...vals, 1);
  const minV = Math.min(...vals);
  const span = Math.max(maxV - minV, 1);
  const w = 520;
  const h = 76;
  const pts = vals.map((v, i) => {
    const x = recent.length === 1 ? w : (i / (recent.length - 1)) * w;
    const y = h - 8 - ((v - minV) / span) * (h - 18);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const areaPts = `0,${h} ${pts.join(' ')} ${w},${h}`;

  const delta = Number(trend.delta_bytes) || 0;
  const sign = delta >= 0 ? '+' : '-';
  const deltaClass = delta > 0 ? 'amber' : 'emerald';
  const topCat = trend.fastest_growing_category
    ? TREND_CAT_LABEL[trend.fastest_growing_category] ?? trend.fastest_growing_category
    : '无明显增长';
  const topDelta = Number(trend.fastest_growing_delta) || 0;

  return (
    <div className="panel">
      <div className="panel-head">
        <span className="panel-title">近 30 天占用趋势 (纯本地汇总 · 零路径留存)</span>
        <span className="panel-meta">
          {snaps.length} 次历史快照 · 最近 {human(vals[vals.length - 1])}
        </span>
      </div>
      <div className="trend-wrap">
        <svg className="trend-svg" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-label="近30天占用趋势">
          <defs>
            <linearGradient id="trendGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#10B981" stopOpacity="0.28" />
              <stop offset="100%" stopColor="#10B981" stopOpacity="0.0" />
            </linearGradient>
          </defs>
          <polygon points={areaPts} fill="url(#trendGrad)" />
          <polyline
            points={pts.join(' ')}
            fill="none"
            stroke="#10B981"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        <div className="trend-stats">
          <span className="panel-meta">周期净变化</span>
          <span className={`tag ${deltaClass}`} style={{ width: 'fit-content' }}>
            {sign}
            {human(Math.abs(delta))}
          </span>
          <span className="panel-meta" style={{ marginTop: 4 }}>增长最快类别</span>
          <span className="mono" style={{ fontSize: 12, color: 'var(--ink)' }}>
            {topCat}
            {topDelta > 0 ? ` (+${human(topDelta)})` : ''}
          </span>
        </div>
      </div>
    </div>
  );
};
