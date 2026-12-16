import React from 'react';
import type { AppStatus, TabId } from '../types';

interface SidebarProps {
  tab: TabId;
  onSelectTab: (tab: TabId) => void;
  migrateBadge: string;
  cleanBadge: string;
  auditCount: number;
  status: AppStatus | null;
  onOpenSettings: () => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  tab,
  onSelectTab,
  migrateBadge,
  cleanBadge,
  auditCount,
  status,
  onOpenSettings,
}) => {
  return (
    <aside className="rail">
      <div>
        <div className="brand">
          <div className="brand-emblem" aria-label="DevClean">
            <svg width="20" height="20" viewBox="0 0 64 64" fill="none">
              <path
                d="M14 14V50H30A18 18 0 0 0 48 32"
                stroke="#F4F6F8"
                strokeWidth="6.5"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              <path
                d="M34.1 11.6A18 18 0 0 1 48.5 21"
                stroke="#10B981"
                strokeWidth="6.5"
                strokeLinecap="round"
              />
              <circle cx="30" cy="32" r="4.2" fill="#10B981" />
            </svg>
          </div>
          <div>
            <div className="brand-name">DevClean</div>
            <div className="brand-sub">SHA-256 校验 · 可回滚</div>
          </div>
        </div>

        <nav className="nav" aria-label="主导航">
          <button
            className={`nav-item${tab === 'hub' ? ' active' : ''}`}
            onClick={() => onSelectTab('hub')}
            type="button"
          >
            <span className="nav-item-left">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5">
                <rect x="3" y="3" width="6" height="6" rx="1.2" />
                <rect x="11" y="3" width="6" height="6" rx="1.2" />
                <rect x="3" y="11" width="6" height="6" rx="1.2" />
                <rect x="11" y="11" width="6" height="6" rx="1.2" />
              </svg>
              <span>空间中枢</span>
            </span>
          </button>

          <button
            className={`nav-item${tab === 'migrate' ? ' active' : ''}`}
            onClick={() => onSelectTab('migrate')}
            type="button"
          >
            <span className="nav-item-left">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M4 6h9m0 0-3-3m3 3-3 3" />
                <path d="M16 14H7m0 0 3-3m-3 3 3 3" />
              </svg>
              <span>无损搬家</span>
            </span>
            <span className="nav-badge">{migrateBadge}</span>
          </button>

          <button
            className={`nav-item${tab === 'clean' ? ' active' : ''}`}
            onClick={() => onSelectTab('clean')}
            type="button"
          >
            <span className="nav-item-left">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M13.5 3.5 16.5 6.5 8 15H5v-3l8.5-8.5Z" />
                <path d="M4 17h12" />
              </svg>
              <span>极速清理</span>
            </span>
            <span className="nav-badge">{cleanBadge}</span>
          </button>

          <button
            className={`nav-item${tab === 'projects' ? ' active' : ''}`}
            onClick={() => onSelectTab('projects')}
            type="button"
          >
            <span className="nav-item-left">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M5 7l3 3-3 3" />
                <path d="M10 13h5" />
                <rect x="2.5" y="3.5" width="15" height="13" rx="2" />
              </svg>
              <span>项目与环境</span>
            </span>
          </button>

          <button
            className={`nav-item${tab === 'audit' ? ' active' : ''}`}
            onClick={() => onSelectTab('audit')}
            type="button"
          >
            <span className="nav-item-left">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M4 10a6 6 0 1 0 1.8-4.3L4 7.5" />
                <path d="M4 4v3.5h3.5" />
                <path d="M10 6.8V10l2.2 1.4" />
              </svg>
              <span>审计与回滚</span>
            </span>
            <span className="nav-badge">{auditCount}</span>
          </button>
        </nav>
      </div>

      <div className="rail-foot">
        <button
          className="rail-settings-btn"
          onClick={onOpenSettings}
          type="button"
          title="打开规则与设置抽屉"
        >
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
            <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
              <path d="M10 2.5 16 5v5c0 3.7-2.6 6.4-6 7.5-3.4-1.1-6-3.8-6-7.5V5l6-2.5Z" />
              <path d="m7.5 10 1.8 1.8 3.4-3.6" />
            </svg>
            <span>{status ? `规则库 v${status.ruleset_version}` : '规则库 加载中…'}</span>
          </span>
          <span style={{ fontSize: 10, color: 'var(--steel)' }}>设置</span>
        </button>
        <div className="rail-meta">
          {status ? `v${status.app_version} · 纯本地 · 不提权` : '纯本地 · 不提权 · 不杀进程'}
        </div>
      </div>
    </aside>
  );
};
