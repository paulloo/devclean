export function human(bytes: number | undefined | null): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = Number(bytes) || 0;
  let u = 0;
  while (val >= 1024 && u < units.length - 1) {
    val /= 1024;
    u += 1;
  }
  return u === 0 ? `${Math.round(val)} B` : `${val.toFixed(1)} ${units[u]}`;
}

export function humanSplit(bytes: number | undefined | null): { num: string; unit: string } {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = Number(bytes) || 0;
  let u = 0;
  while (val >= 1024 && u < units.length - 1) {
    val /= 1024;
    u += 1;
  }
  return {
    num: u === 0 ? String(Math.round(val)) : val.toFixed(1),
    unit: units[u],
  };
}

export const CAT_LABEL: Record<string, string> = {
  ai_models: 'AI 模型',
  package_store: '包管理',
  sdk_and_ide: 'SDK / IDE',
};

export const TREND_CAT_LABEL: Record<string, string> = {
  ai: 'AI Agent 与模型',
  packages: '包管理器缓存',
  artifacts: '项目构建产物',
  editor: '编辑器缓存',
  other: '其他开发缓存',
};
