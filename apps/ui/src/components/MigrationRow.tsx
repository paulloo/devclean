import React from 'react';
import type { MigrationAsset } from '../types';
import { CAT_LABEL, human } from '../lib/format';

interface MigrationRowProps {
  asset: MigrationAsset;
  targetDrive: string;
  migrating: boolean;
  onMigrate: (asset: MigrationAsset) => void;
  onRollback: (migrationId: string, name: string) => void;
  onCopyEnv: (cmd: string) => void;
}

export const MigrationRow: React.FC<MigrationRowProps> = ({
  asset,
  targetDrive,
  migrating,
  onMigrate,
  onRollback,
  onCopyEnv,
}) => {
  const drive = targetDrive || 'D:';
  const sep = drive.startsWith('/') ? '/' : '\\';
  const targetPreview =
    asset.target_path ?? `${drive}${sep}DevClean-Migrated${sep}${asset.id}`;
  const envCmd = asset.env_hint
    ? drive.startsWith('/')
      ? `export ${asset.env_hint}="${targetPreview}"`
      : `setx ${asset.env_hint} "${targetPreview}"`
    : '';

  return (
    <div className="pipe-row">
      <div style={{ minWidth: 0 }}>
        <div className="pipe-title">
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {asset.name}
          </span>
          <span className="tag">{CAT_LABEL[asset.category] ?? '资产'}</span>
          {asset.env_hint && (
            <button
              className="env-btn"
              type="button"
              title={`点击复制环境变量命令: ${envCmd}`}
              onClick={() => onCopyEnv(envCmd)}
            >
              ENV: {asset.env_hint}
            </button>
          )}
        </div>
        <div className="pipe-desc">{asset.description}</div>
        {asset.id === 'pnpm_store' && (
          <div className="pipe-advisory">
            跨盘硬链接提示：NTFS 硬链接无法跨盘；若代码仓库在目标盘可恢复硬链接省空间，仍在 C 盘则跨盘会退化为拷贝。
          </div>
        )}
      </div>

      <div className="pipe-flow">
        <div className="pipe-path" title={asset.source_path}>
          {asset.display_path}
        </div>
        {asset.status === 'migrated' ? (
          <span className="junction-badge">已联接 · Junction → {targetPreview}</span>
        ) : asset.status === 'locked' ? (
          <span className="tag amber">{asset.locking_processes.join(', ')} 运行中 · 安全拦截</span>
        ) : (
          <span className="junction-badge">Junction → {targetPreview}</span>
        )}
      </div>

      <div className="pipe-size">
        {human(asset.size_bytes)}
        <small>{asset.file_count.toLocaleString()} 文件</small>
      </div>

      <div className="pipe-action">
        {asset.status === 'migrated' ? (
          asset.migration_id ? (
            <button
              className="btn sm ghost"
              type="button"
              disabled={migrating}
              onClick={() => onRollback(asset.migration_id!, asset.name)}
            >
              一键回迁
            </button>
          ) : (
            <span className="tag emerald">已迁移</span>
          )
        ) : asset.status === 'locked' ? (
          <button className="btn sm ghost" type="button" disabled>
            请先关闭进程
          </button>
        ) : (
          <button
            className="btn sm primary"
            type="button"
            disabled={!targetDrive || migrating}
            onClick={() => onMigrate(asset)}
          >
            无损搬家
          </button>
        )}
      </div>
    </div>
  );
};
