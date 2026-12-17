import React from 'react';
import type { HistoryTrend } from '../types';
import { human } from '../lib/format';
import { useI18n, type MessageKey } from '../lib/i18n';

interface TrendChartProps {
  trend: HistoryTrend | null;
}

const TREND_CAT_KEY: Record<string, MessageKey> = {
  ai: 'trendCat.ai',
  packages: 'trendCat.packages',
  artifacts: 'trendCat.artifacts',
  editor: 'trendCat.editor',
  other: 'trendCat.other',
};

export const TrendChart: React.FC<TrendChartProps> = ({ trend }) => {
  const { t } = useI18n();
  const snaps = trend?.snapshots ?? [];

  if (!trend) {
    return (
      <div className="panel">
        <div className="panel-head">
          <span className="panel-title">{t('trend.title')}</span>
          <span className="panel-meta">{t('trend.reading')}</span>
        </div>
        <div className="empty-box" style={{ padding: 16 }}>
          {t('trend.loading')}
        </div>
      </div>
    );
  }

  if (snaps.length < 2) {
    return (
      <div className="panel">
        <div className="panel-head">
          <span className="panel-title">{t('trend.title')}</span>
          <span className="panel-meta">{t('trend.recordedMeta', { count: snaps.length })}</span>
        </div>
        <div className="empty-box" style={{ padding: 16 }}>
          {t('trend.needMore', { count: snaps.length })}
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
    ? TREND_CAT_KEY[trend.fastest_growing_category]
      ? t(TREND_CAT_KEY[trend.fastest_growing_category])
      : trend.fastest_growing_category
    : t('trend.noGrowth');
  const topDelta = Number(trend.fastest_growing_delta) || 0;

  return (
    <div className="panel">
      <div className="panel-head">
        <span className="panel-title">{t('trend.title')}</span>
        <span className="panel-meta">
          {t('trend.summaryMeta', { count: snaps.length, latest: human(vals[vals.length - 1]) })}
        </span>
      </div>
      <div className="trend-wrap">
        <svg className="trend-svg" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-label={t('trend.aria')}>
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
          <span className="panel-meta">{t('trend.netChange')}</span>
          <span className={`tag ${deltaClass}`} style={{ width: 'fit-content' }}>
            {sign}
            {human(Math.abs(delta))}
          </span>
          <span className="panel-meta" style={{ marginTop: 4 }}>
            {t('trend.fastestCategory')}
          </span>
          <span className="mono" style={{ fontSize: 12, color: 'var(--ink)' }}>
            {topCat}
            {topDelta > 0 ? ` (+${human(topDelta)})` : ''}
          </span>
        </div>
      </div>
    </div>
  );
};
