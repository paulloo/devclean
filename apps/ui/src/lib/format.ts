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
