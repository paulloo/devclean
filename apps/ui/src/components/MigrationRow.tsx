import React from 'react';
import type { MigrationAsset } from '../types';
import { human } from '../lib/format';
import { useI18n, type MessageKey } from '../lib/i18n';

interface MigrationRowProps {
  asset: MigrationAsset;
  targetDrive: string;
  migrating: boolean;
  onMigrate: (asset: MigrationAsset) => void;
  onRollback: (migrationId: string, name: string) => void;
  onCopyEnv: (cmd: string) => void;
}

const CAT_KEY: Record<string, MessageKey> = {
  ai_models: 'cat.ai_models',
  package_store: 'cat.package_store',
  sdk_and_ide: 'cat.sdk_and_ide',
};

export const MigrationRow: React.FC<MigrationRowProps> = ({
  asset,
  targetDrive,
  migrating,
  onMigrate,
  onRollback,
  onCopyEnv,
}) => {
  const { t, localizeAsset } = useI18n();
  const localized = localizeAsset(asset.id, asset.name, asset.description);
  const drive = targetDrive || 'D:';
  const sep = drive.startsWith('/') ? '/' : '\\';
  const targetPreview =
    asset.target_path ?? `${drive}${sep}DevClean-Migrated${sep}${asset.id}`;
  const envCmd = asset.env_hint
    ? drive.startsWith('/')
      ? `export ${asset.env_hint}="${targetPreview}"`
      : `setx ${asset.env_hint} "${targetPreview}"`
    : '';

  const catLabel = CAT_KEY[asset.category] ? t(CAT_KEY[asset.category]) : t('common.asset');

  return (
    <div className="pipe-row">
      <div style={{ minWidth: 0 }}>
        <div className="pipe-title">
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {localized.name}
          </span>
          <span className="tag">{catLabel}</span>
          {asset.env_hint && (
            <button
              className="env-btn"
              type="button"
              title={t('mig.envTitle', { cmd: envCmd })}
              onClick={() => onCopyEnv(envCmd)}
            >
              ENV: {asset.env_hint}
            </button>
          )}
        </div>
        <div className="pipe-desc">{localized.description}</div>
        {asset.id === 'pnpm_store' && (
          <div className="pipe-advisory">{t('mig.pnpmAdvisory')}</div>
        )}
      </div>

      <div className="pipe-flow">
        <div className="pipe-path" title={asset.source_path}>
          {asset.display_path}
        </div>
        {asset.status === 'migrated' ? (
          <span className="junction-badge">
            {t('mig.statusMigrated', { target: targetPreview })}
          </span>
        ) : asset.status === 'locked' ? (
          <span className="tag amber">
            {t('mig.statusLocked', { procs: asset.locking_processes.join(', ') })}
          </span>
        ) : (
          <span className="junction-badge">
            {t('mig.statusReady', { target: targetPreview })}
          </span>
        )}
      </div>

      <div className="pipe-size">
        {human(asset.size_bytes)}
        <small>{t('mig.filesCount', { count: asset.file_count.toLocaleString() })}</small>
      </div>

      <div className="pipe-action">
        {asset.status === 'migrated' ? (
          asset.migration_id ? (
            <button
              className="btn sm ghost"
              type="button"
              disabled={migrating}
              onClick={() => onRollback(asset.migration_id!, localized.name)}
            >
              {t('mig.rollbackBtn')}
            </button>
          ) : (
            <span className="tag emerald">{t('mig.migratedTag')}</span>
          )
        ) : asset.status === 'locked' ? (
          <button className="btn sm ghost" type="button" disabled>
            {t('mig.closeProcBtn')}
          </button>
        ) : (
          <button
            className="btn sm primary"
            type="button"
            disabled={!targetDrive || migrating}
            onClick={() => onMigrate(asset)}
          >
            {t('mig.migrateBtn')}
          </button>
        )}
      </div>
    </div>
  );
};
