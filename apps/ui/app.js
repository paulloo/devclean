'use strict';

/* DevClean UI v2 controller.
   Every number on screen comes from a Tauri IPC command. The prototype's
   illustrative whole-disk figures, 30-day trend and full-disk treemap are
   deliberately NOT faked here: the lens aggregates real scan candidates and
   the trend card states that snapshot persistence is not enabled yet. */

const $ = (sel, root) => (root || document).querySelector(sel);
const $$ = (sel, root) => Array.prototype.slice.call((root || document).querySelectorAll(sel));
const T = window.__TAURI__ || null;
const invoke = T && T.core ? T.core.invoke.bind(T.core) : null;
const listen = T && T.event ? T.event.listen.bind(T.event) : null;

const state = {
  tab: 'overview',
  status: null,
  report: null,
  selected: new Set(),
  pendingIds: [],
  scan: 'idle',            // idle | running | cancelling
  projectsScan: 'idle',    // independent state machine
  projectResult: null,
  batches: [],
  purgeId: null,
  lensGroup: null,
  retryContext: 'scan',
  loaded: { settings: false, environments: false },
  groupsCollapsed: new Set(),
  filters: { text: '', level: '', group: '', sort: 'risk' },
  ruleCount: 0,
  protectedRuleCount: 0,
};

const MODULES = {
  overview:     { title: '空间总览',   sub: '看清占用，安全释放',                 tint: 'var(--tint-cache)',      accent: 'var(--mod-cache)' },
  clean:        { title: '缓存清理',   sub: '逐项核对，先移动后释放',             tint: 'var(--tint-cache)',      accent: 'var(--mod-cache)' },
  projects:     { title: '项目扫描',   sub: '递归发现工程，只读画像与目录跳转',     tint: 'var(--tint-artifacts)',  accent: 'var(--mod-artifacts)' },
  environments: { title: '环境占用',   sub: 'WSL / Docker / 系统级只读盘点',       tint: 'var(--tint-env)',        accent: 'var(--mod-env)' },
  batches:      { title: '清理记录',   sub: '可整批撤销，彻底清除才释放',           tint: 'var(--tint-system)',     accent: 'var(--mod-system)' },
  settings:     { title: '规则与设置', sub: '规则、白名单与隐私',                   tint: 'var(--tint-editor)',     accent: 'var(--mod-editor)' },
};

const GROUPS = [
  { key: 'ai',         name: 'AI Agent 与本地模型', color: '#8B5CF6', note: 'L1 / L2 · AI 开发栈专项',     hint: '后果摘要：日志与内核缓存可自动重建；本地模型权重重新下载耗时较长；Skills/会话/凭据为 L3 硬保护' },
  { key: 'packages',   name: '包管理器缓存',       color: '#378ADD', note: 'L1 · 官方缓存，可重建',       hint: '后果摘要：清理后首次 install / build 会重新下载依赖，缓存随日常开发复发' },
  { key: 'artifacts',  name: '项目内可重建产物',   color: '#639922', note: 'L2 · 默认不勾选',             hint: '后果摘要：下次 install / build 重建，需确认目录内无手工改动' },
  { key: 'editor',     name: '编辑器缓存',         color: '#7F77DD', note: 'L1 / L3 · 结构与版本相关',    hint: '后果摘要：缓存可重建；用户配置、会话与凭据属于 L3 硬保护，禁止清理' },
  { key: 'other',      name: '其他开发工具缓存',   color: '#1D9E75', note: 'L1 · 浏览器与测试运行时',     hint: '后果摘要：首次运行测试 / 构建时重新下载浏览器与依赖包' },
  { key: 'protected',  name: '受保护与阻断',       color: '#888780', note: 'L3 禁删 / 程序占用 · 无清理入口', hint: '后果摘要：不提供清理入口；程序占用项请先退出对应程序后再扫描' },
];

const TILES = [
  { key: 'ai',        name: 'AI 与模型',    ico: 'A', color: '#8B5CF6',              note: 'Claude / Codex / MCP / HF / Torch', level: 'L1/L2' },
  { key: 'packages',  name: '包管理器缓存', ico: 'P', color: 'var(--mod-cache)',     note: 'npm / pnpm / Cargo / Go / Conda',   level: 'L1' },
  { key: 'artifacts', name: '项目内产物',   ico: 'N', color: 'var(--mod-artifacts)', note: 'node_modules / target / .venv',     level: 'L2' },
  { key: 'editor',    name: '编辑器缓存',   ico: 'E', color: 'var(--mod-editor)',    note: 'VS Code / JetBrains / VS',          level: 'L1' },
  { key: 'env',       name: '环境占用',     ico: 'X', color: 'var(--mod-system)',    note: 'WSL / Docker / 系统级 · 只读引导',  level: 'X' },
];

const PHASES = {
  probe: '探测工具路径', measure: '统计缓存占用', artifacts: '扫描项目内产物',
  done: '汇总双口径统计', projects: '发现并分析项目',
};

const SUGGESTION = {
  Active: '活跃',
  ReviewRecommended: '建议复核',
  OrphanWorktree: '孤儿 Worktree · 建议清理',
  ExcludedDirty: '有未提交变更，排除',
  ExcludedRetained: '已标记保留',
  ExcludedUnversioned: '非版本库，仅供参考',
};

function esc(value) {
  return String(value == null ? '' : value).replace(/[&<>"']/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[c]));
}

function human(bytes) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = Number(bytes) || 0;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit += 1; }
  return unit === 0 ? `${Math.round(value)} B` : `${value.toFixed(1)} ${units[unit]}`;
}

function toast(message, isError = false) {
  const el = $('#toast');
  el.textContent = message;
  el.className = `toast${isError ? ' error' : ''}`;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => el.classList.add('hidden'), 3000);
}

function showGlobalError(err, context) {
  const code = err && err.code ? err.code : 'UNKNOWN';
  const message = err && err.message ? err.message : String(err);
  const retryable = err && err.retryable ? '可重试' : '不可自动重试';
  $('#global-error-text').textContent = `[${code}] ${message} · ${retryable}`;
  state.retryContext = context || 'scan';
  $('#btn-retry-scan').textContent = state.retryContext === 'projects' ? '重新扫描项目' : '重新扫描';
  $('#global-error').classList.remove('hidden');
}

function hideGlobalError() { $('#global-error').classList.add('hidden'); }

async function call(cmd, args = {}, opts = {}) {
  if (!invoke) {
    toast('请在 DevClean 桌面窗口中打开本页面', true);
    throw new Error('Tauri runtime unavailable');
  }
  try {
    return await invoke(cmd, args);
  } catch (raw) {
    let err;
    try { err = typeof raw === 'string' ? JSON.parse(raw) : raw; }
    catch { err = { code: 'UNKNOWN', message: String(raw) }; }
    if (opts.quiet) toast(err.message || '操作失败', true);
    else showGlobalError(err, opts.context || 'command');
    throw err;
  }
}

/* ---------- classification (real candidate fields only) ---------- */
function categorize(c) {
  if (c.level === 'L3' || c.blocked_reason) return 'protected';
  const id = String(c.rule_id || '').toLowerCase();
  if (id.startsWith('artifacts.')) return 'artifacts';
  if (/^(claude|codex|gemini|chatgpt|cursor|windsurf|trae|opencode|mcp|huggingface|modelscope|torch|triton|whisper|ai\.)/.test(id)) return 'ai';
  if (/^(npm|pnpm|yarn|bun|cargo|go|pip|uv|poetry|conda|gradle|maven|nuget|deno|composer|pub|node|scoop)\./.test(id)) return 'packages';
  if (/(vscode|electron|jetbrains|visualstudio|vscodium|\.caches$)/.test(id)) return 'editor';
  return 'other';
}

function selectable(c) {
  return c.level !== 'L3' && !c.blocked_reason && c.state === 'Candidate';
}

function candidates() {
  return state.report ? state.report.candidates : [];
}

function groupItems(key) {
  return candidates().filter((c) => categorize(c) === key);
}

function sumSize(list) {
  return list.reduce((total, c) => total + (Number(c.size_physical) || 0), 0);
}

function quarantinedBatches() {
  return state.batches.filter((b) => b.status === 'Completed' || b.status === 'PartiallyCompleted');
}

function daysLeft(createdAt, retention) {
  const created = new Date(createdAt).getTime();
  if (!Number.isFinite(created)) return retention;
  const elapsed = Math.max(0, Math.floor((Date.now() - created) / 86400000));
  return Math.max(0, retention - elapsed);
}

/* ---------- module navigation + hero ---------- */
function goto(tab) {
  const m = MODULES[tab];
  if (!m) return;
  state.tab = tab;
  $('#window').style.setProperty('--active-tint', m.tint);
  $('#window').style.setProperty('--active-accent', m.accent);
  $$('.nav-item').forEach((b) => b.classList.toggle('active', b.dataset.tab === tab));
  $$('.view').forEach((v) => v.classList.toggle('active', v.id === `view-${tab}`));
  $('#page-title').textContent = m.title;
  $('#page-subtitle').textContent = m.sub;
  $('#views').scrollTop = 0;
  updateHero();
  if (tab === 'batches') loadBatches().catch(() => {});
  if (tab === 'environments' && !state.loaded.environments) loadEnvironments().catch(() => {});
  if (tab === 'settings' && !state.loaded.settings) loadSettings().catch(() => {});
}

function setRing(pct) {
  const value = Math.max(0, Math.min(100, Number(pct) || 0));
  $('#ring-progress').setAttribute('stroke-dashoffset', String(Math.round(452 * (1 - value / 100))));
  $('#ring-pct').textContent = `${Math.round(value)}%`;
}

function setHeroRing(pct, label) {
  const value = Math.max(0, Math.min(100, Number(pct) || 0));
  $('#hero-ring-arc').setAttribute('stroke-dashoffset', String(Math.round(201 * (1 - value / 100))));
  $('#hero-ring-value').textContent = Number.isFinite(value) && label !== '—' ? `${Math.round(value)}%` : '—';
  const small = $('#hero-ring-value').nextElementSibling;
  if (small) small.textContent = label;
}

function heroStats(rows) {
  $('#hero-stats').innerHTML = rows
    .map((r) => `<div class="hero-stat"><b class="num">${esc(r[0])}</b>${esc(r[1])}</div>`)
    .join('');
}

function updateHero() {
  let eyebrow = '本次扫描 · 物理去重口径';
  let title = '—';
  let desc = '尚未扫描。点击「开始扫描」生成只读候选清单。';
  let stats = [['—', '候选项'], ['—', 'L1 可重建'], ['—', 'L2 需确认']];
  let ringPct = 0;
  let ringLabel = '—';

  if (state.tab === 'projects') {
    const res = state.projectResult;
    if (res) {
      const projects = res.projects || [];
      const kinds = new Set(projects.map((p) => p.kind).filter(Boolean));
      const git = projects.filter((p) => p.is_git_repo).length;
      const dirty = projects.filter((p) => p.has_uncommitted_changes).length;
      eyebrow = `项目发现 · ${res.roots_scanned} 个根目录 · 遍历 ${res.dirs_visited} 个目录`;
      title = `${projects.length} <small>个项目</small>`;
      desc = `可重建产物合计 ${human(projects.reduce((a, p) => a + (Number(p.rebuildable_size) || 0), 0))}（目录口径） · 只读画像，不删除项目本体${res.truncated ? ' · 结果已截断' : ''}`;
      stats = [[`${kinds.size} 种`, '项目类型'], [`${git} 个`, 'git 仓库'], [`${dirty} 个`, '有未提交变更']];
      ringPct = projects.length ? (git / projects.length) * 100 : 0;
      ringLabel = 'git 仓库';
    } else {
      eyebrow = '项目发现 · 递归 manifest 识别';
      title = '—';
      desc = '尚未扫描。点击「扫描项目目录」发现工程，可一键跳转到对应目录。';
      stats = [['只读', '不删除项目'], ['白名单', '目录跳转'], ['5 层', '遍历上限']];
    }
  } else if (state.tab === 'environments') {
    eyebrow = 'PRD §17 · 跨边界只读盘点 · 双口径';
    title = 'X <small>只读边界</small>';
    desc = '当前版本不自动探测 WSL / Docker / 系统级占用，不显示任何体积数字；仅提供人工诊断命令。';
    stats = [['未探测', 'WSL2 VHDX'], ['未探测', 'Docker'], ['未探测', '系统级']];
  } else if (state.tab === 'batches') {
    const pending = quarantinedBatches();
    const pendingBytes = pending.reduce((a, b) => a + (Number(b.totals.expected_release) || 0), 0);
    const purged = state.batches.filter((b) => b.status === 'Purged');
    const purgedBytes = purged.reduce((a, b) => a + (Number(b.totals.expected_release) || 0), 0);
    const retention = state.status ? state.status.quarantine_retention_days : 90;
    eyebrow = 'manifest + SHA-256 · 批次可审计';
    title = `${human(pendingBytes)} <small>隔离中（未释放）</small>`;
    desc = `空间尚未释放 · 保留期 ${retention} 天 · 彻底清除后才真正释放，且不可恢复`;
    stats = [[`${pending.length} 个`, '待处理批次'], [human(purgedBytes), '已真正释放'], [`${retention} 天`, '隔离保留期']];
    ringPct = state.batches.length ? (pending.length / state.batches.length) * 100 : 0;
    ringLabel = '待处理';
  } else if (state.tab === 'settings') {
    const s = state.status;
    eyebrow = s
      ? `规则库 v${s.ruleset_version} · Ed25519 验签 · 遥测${s.telemetry && s.telemetry.enabled ? '开启' : '关闭'}`
      : '规则与设置';
    title = `${state.ruleCount || '—'} <small>条规则</small>`;
    desc = 'L3 硬保护规则不可削弱或移除 · 排除目录白名单优先于所有规则';
    stats = [['v' + (s ? s.ruleset_version : '—'), '规则版本'], [s ? s.platform : '—', '平台'], [s ? `${s.quarantine_retention_days} 天` : '—', '隔离保留期']];
    ringPct = state.ruleCount ? (state.protectedRuleCount / state.ruleCount) * 100 : 0;
    ringLabel = '硬保护';
  } else if (state.report) {
    const t = state.report.totals;
    const l1 = candidates().filter((c) => c.level === 'L1' && selectable(c));
    const l2 = candidates().filter((c) => c.level === 'L2' && selectable(c));
    const blocked = candidates().filter((c) => !selectable(c));
    eyebrow = `本次扫描 · 规则 v${state.report.ruleset_version} · ${state.report.platform}`;
    title = `${human(t.expected_release)} <small>预计释放（彻底清除后）</small>`;
    desc = `逻辑占用 ${human(t.size_logical)}（含硬链接重复） · ${t.candidate_count} 个候选项 · ${(state.report.warnings || []).length} 条提示`;
    stats = [[`${l1.length} 项`, 'L1 可重建'], [`${l2.length} 项`, 'L2 需确认'], [`${blocked.length} 项`, '禁删 / 阻断']];
    ringPct = t.candidate_count ? ((l1.length + l2.length) / t.candidate_count) * 100 : 0;
    ringLabel = '可选中';
  }

  $('#hero-eyebrow').textContent = eyebrow;
  $('#hero-title').innerHTML = title;
  $('#hero-desc').textContent = desc;
  heroStats(stats);
  setHeroRing(ringPct, ringLabel);
}

/* ---------- overview: tiles + read-only lens + diagnostics + quarantine ---------- */
function renderTiles() {
  $('#tiles').innerHTML = TILES.map((t, i) => {
    if (t.key === 'env') {
      return `<div class="module-tile" data-tile="${i}">
        <div class="tile-ico" style="background:${t.color}">${t.ico}</div>
        <div class="tile-name">${esc(t.name)}</div>
        <div class="tile-value num">只读</div>
        <div class="tile-note">${esc(t.note)}</div>
        <div class="tile-foot"><span class="level x">X</span><button class="tile-go">查看 →</button></div>
      </div>`;
    }
    const items = groupItems(t.key);
    const cls = t.level === 'L1' ? 'l1' : 'l2';
    return `<div class="module-tile" data-tile="${i}">
      <div class="tile-ico" style="background:${t.color}">${t.ico}</div>
      <div class="tile-name">${esc(t.name)}</div>
      <div class="tile-value num">${items.length ? human(sumSize(items)) : '—'}</div>
      <div class="tile-note">${esc(t.note)} · ${items.length ? `${items.length} 项 · 物理去重口径` : '本次扫描未发现'}</div>
      <div class="tile-foot"><span class="level ${cls}">${t.level}</span><button class="tile-go">查看 →</button></div>
    </div>`;
  }).join('');
}

function lensGroups() {
  return GROUPS.filter((g) => g.key !== 'protected')
    .map((g) => ({ key: g.key, name: g.name, color: g.color, size: sumSize(groupItems(g.key)), items: groupItems(g.key) }))
    .filter((g) => g.size > 0)
    .sort((a, b) => b.size - a.size);
}

function renderLens() {
  const groups = lensGroups();
  const active = state.lensGroup ? groups.find((g) => g.key === state.lensGroup) : null;
  const data = active
    ? active.items.slice().sort((a, b) => b.size_physical - a.size_physical).slice(0, 5)
        .map((c) => ({ name: c.tool, size: c.size_physical, color: active.color, path: c.path, leaf: true }))
    : groups.map((g) => ({ name: g.name, size: g.size, color: g.color, key: g.key, leaf: false }));

  $('#lens-crumb').innerHTML = active
    ? `<button data-crumb="1">全部类别</button><span>›</span><span>${esc(active.name)}</span><span style="margin-left:auto">只读下钻 · 无删除入口</span>`
    : '<span>本次扫描已识别候选</span><span style="margin-left:auto">点击方块下钻到候选项</span>';

  $('#lens-rows').innerHTML = data.length
    ? data.map((d, i) => `<div class="lens-row" data-lens-row="${i}"><i style="background:${d.color}"></i><b>${esc(d.name)}</b><span class="num">${human(d.size)}</span></div>`).join('')
    : '<div class="lens-row"><b>尚未扫描</b><span>—</span></div>';

  const positions = [
    'grid-column:1;grid-row:1 / 3', 'grid-column:2;grid-row:1',
    'grid-column:2;grid-row:2', 'grid-column:3;grid-row:1', 'grid-column:3;grid-row:2',
  ];
  $('#lens-map').innerHTML = data.slice(0, 5).map((d, i) => `
    <div class="lens-cell" data-lens-cell="${i}" style="${positions[i]};background:${d.color}">
      <b>${esc(d.name)}</b><small class="num">${human(d.size)}</small>
      <span class="drill">${d.leaf ? '只读' : '点击下钻 ›'}</span>
    </div>`).join('') || '<div class="group-empty">暂无可展示的候选项，请先执行扫描。</div>';

  $('#lens-foot').textContent = active
    ? `当前为「${active.name}」内按体积排序的前 ${data.length} 个候选项（物理去重口径）。空间透镜只读，删除必须走缓存清理流程。`
    : '仅展示本次扫描已识别的候选项，不是整盘构成；点击方块可下钻。空间透镜只读，不提供批量选择删除。';
}

function renderDiagnostics() {
  if (!state.report) {
    $('#scan-meta').textContent = '尚未扫描';
    $('#level-bars').innerHTML = '';
    $('#overview-warnings').textContent = '尚未扫描。';
    return;
  }
  $('#scan-meta').textContent = `报告 ${state.report.id.slice(0, 8)} · 规则 v${state.report.ruleset_version}`;
  const levels = [
    { key: 'L1', label: 'L1 官方缓存，可重建', color: 'var(--green)' },
    { key: 'L2', label: 'L2 可重建产物，需确认', color: 'var(--amber)' },
    { key: 'L3', label: 'L3 禁删 / 被阻断', color: 'var(--red)' },
  ];
  const total = candidates().length || 1;
  $('#level-bars').innerHTML = levels.map((l) => {
    const list = candidates().filter((c) => c.level === l.key);
    const pct = (list.length / total) * 100;
    return `<div class="level-bar">
      <div class="level-bar-top"><span>${esc(l.label)}</span><span class="num">${list.length} 项 · ${human(sumSize(list))}</span></div>
      <div class="level-bar-track"><div class="level-bar-fill" style="width:${pct.toFixed(1)}%;background:${l.color}"></div></div>
    </div>`;
  }).join('');
  const warnings = state.report.warnings || [];
  $('#overview-warnings').innerHTML = warnings.length
    ? warnings.map((w) => `<div class="warn">[${esc(w.code)}] ${esc(w.tool)}：${esc(w.message)}</div>`).join('')
    : '<span>本次扫描无警告，所有计入的路径都经过探测确认。</span>';
}

function renderQuarantine() {
  const pending = quarantinedBatches();
  const bytes = pending.reduce((a, b) => a + (Number(b.totals.expected_release) || 0), 0);
  const retention = state.status ? state.status.quarantine_retention_days : 90;
  const latest = pending[0] ? daysLeft(pending[0].created_at, retention) : retention;
  const health = $('#health-badge');
  health.textContent = pending.length ? `${pending.length} 个批次隔离中 · 空间未释放` : '只读 · 未执行任何清理';
  health.classList.toggle('pending', pending.length > 0);

  $('#q-title').textContent = pending.length
    ? `批次 ${pending[0].batch_id.slice(0, 8)} · 隔离中 ${human(bytes)}`
    : '隔离区为空';
  $('#q-sub').textContent = pending.length
    ? `空间尚未释放 · 保留期剩余约 ${latest} 天 · 共 ${pending.length} 个待处理批次`
    : '当前没有待处理的批次';
  $('#q-track').style.width = pending.length ? `${Math.min(100, Math.max(4, (latest / retention) * 100))}%` : '0%';
  $('#btn-quick-restore').disabled = pending.length === 0;

  const step = state.scan !== 'idle' ? '扫描'
    : state.selected.size ? '审阅'
      : pending.length ? '隔离' : '扫描';
  const steps = ['扫描', '审阅', '确认', '隔离', '清除 / 恢复'];
  $('#steps-flow').innerHTML = steps
    .map((s, i) => `${i ? '<span>·</span>' : ''}<span class="${s === step ? 'on' : ''}">${s}</span>`)
    .join('');
}

function renderAdvisor() {
  const s = state.status;
  const all = candidates();
  const blocked = all.filter((c) => !selectable(c));
  const pending = quarantinedBatches();
  $('#advisor-summary').textContent = all.length
    ? `规则 v${s ? s.ruleset_version : '—'} · ${all.length} 个候选 · ${blocked.length} 项被挡住`
    : '等待扫描。扫描后这里只给诊断与提醒，不含执行按钮。';
  $('#advisor-list').innerHTML = [
    ['L1 官方缓存', `${all.filter((c) => c.level === 'L1' && selectable(c)).length} 项，可重建`],
    ['L2 项目产物', `${all.filter((c) => c.level === 'L2' && selectable(c)).length} 项，需逐项确认`],
    ['禁删 / 阻断', `${blocked.length} 项（L3 或程序占用）`],
    ['隔离中批次', `${pending.length} 个 · 保留 ${s ? s.quarantine_retention_days : 90} 天`],
    ['隐私边界', '路径与内容永不离机'],
  ].map((r) => `<div><b>${esc(r[0])}：</b>${esc(r[1])}</div>`).join('');
}

function renderOverview() {
  renderTiles();
  renderLens();
  renderDiagnostics();
  renderQuarantine();
  renderAdvisor();
  updateHero();
}

/* ---------- candidates: grouped, filtered, always showing consequences ---------- */
function fillGroupFilter() {
  $('#filter-group').innerHTML = '<option value="">全部类别</option>' +
    GROUPS.map((g) => `<option value="${g.key}">${esc(g.name)}</option>`).join('');
}

function renderCandidates() {
  const box = $('#candidate-groups');
  if (!state.report) {
    box.innerHTML = '<div class="group"><div class="group-empty">尚未扫描，当前没有任何候选项。<br><button class="btn" data-action="scan" style="margin-top:8px">开始扫描</button></div></div>';
    updateSelection();
    return;
  }
  const q = state.filters.text.toLowerCase();
  const level = state.filters.level;
  const group = state.filters.group;
  const sort = state.filters.sort;
  let html = '';

  GROUPS.forEach((g) => {
    if (group && group !== g.key) return;
    let list = groupItems(g.key).filter((c) => (!level || c.level === level)
      && (!q || `${c.tool} ${c.rule_id} ${c.path}`.toLowerCase().includes(q)));
    if (!list.length) return;
    if (sort === 'size') list = list.slice().sort((a, b) => b.size_physical - a.size_physical);
    const collapsed = state.groupsCollapsed.has(g.key);
    const sum = sumSize(list);
    html += `<div class="group">
      <div class="group-head" data-group="${g.key}">
        <span class="caret">${collapsed ? '▸' : '▾'}</span>
        <b>${esc(g.name)}</b>
        <span class="g-size num">${human(sum)}</span>
        <span class="g-note">${esc(g.note)} · ${list.length} 项</span>
      </div>
      <div class="group-hint">${esc(g.hint)} · 组内核对：${human(sum)} 为预计释放（彻底清除后口径）</div>
      <div class="group-body ${collapsed ? 'hidden' : ''}" id="group-body-${g.key}">
        ${list.map((c) => {
          const ok = selectable(c);
          const cls = c.level.toLowerCase();
          const checked = state.selected.has(c.id) ? 'checked' : '';
          return `<div class="crow ${ok ? '' : 'blocked'}">
            <div><input type="checkbox" class="cand-check" data-id="${esc(c.id)}" ${checked} ${ok ? '' : 'disabled'} aria-label="选择 ${esc(c.tool)}" /></div>
            <div><span class="level ${cls}">${esc(c.level)}</span></div>
            <div><b>${esc(c.tool)}</b>
              <div class="path mono">${esc(c.path)}</div>
              <div class="reason">规则 ${esc(c.rule_id)} · ${esc(c.reason)} · ${c.file_count} 文件</div>
            </div>
            <div class="size num">${human(c.size_physical)}</div>
            <div class="consequence">${c.blocked_reason ? `<span class="badge blocked">${esc(c.blocked_reason)}</span> ` : ''}${esc(c.rebuild_hint || '—')}</div>
          </div>`;
        }).join('')}
      </div>
    </div>`;
  });

  if (!html) {
    html = '<div class="group"><div class="group-empty">没有匹配的候选项。<br><button class="btn" data-action="reset-filter" style="margin-top:8px">清空筛选</button></div></div>';
  }
  box.innerHTML = html;
  updateSelection();
}

function updateSelection() {
  let bytes = 0;
  for (const c of candidates()) if (state.selected.has(c.id)) bytes += Number(c.size_physical) || 0;
  $('#sel-count').textContent = `已选 ${state.selected.size} 项 · 预计释放 ${human(bytes)}（彻底清除后）· 移动到隔离区不会立即释放空间`;
  $('#btn-clean').disabled = state.selected.size === 0;
}

/* ---------- scan state machine ---------- */
function setScanUI(next) {
  state.scan = next;
  const running = next !== 'idle';
  const cancelling = next === 'cancelling';
  $('#scan-progress').classList.toggle('hidden', !running);
  $('#scan-overlay').classList.toggle('hidden', !running);
  $('#btn-cancel-scan').classList.toggle('hidden', !running);
  $('#btn-scan-top').disabled = running;
  $('#btn-scan-top').textContent = running ? '扫描中…' : '开始扫描';
  $('#btn-cancel-scan').disabled = cancelling;
  $('#btn-cancel-scan').textContent = cancelling ? '正在取消…' : '取消扫描';
  $('#btn-cancel-overlay').disabled = cancelling;
  $('#btn-cancel-overlay').textContent = cancelling ? '正在取消…' : '取消扫描';
  if (next === 'running') {
    $('#scan-progress-bar').style.width = '2%';
    $('#scan-progress-label').textContent = '准备扫描…';
    $('#scan-phase').textContent = '准备扫描…';
    $('#scan-sub').textContent = '只读遍历，不改动任何文件。可随时取消，取消后保留上次结果。';
    setRing(0);
  }
}

function renderProgress(p) {
  const ratio = p.total ? Math.min(1, p.current / p.total) : 0;
  let pct;
  if (p.phase === 'probe') pct = 4 + ratio * 10;
  else if (p.phase === 'measure') pct = 14 + ratio * 64;
  else if (p.phase === 'artifacts') pct = 78 + ratio * 20;
  else if (p.phase === 'done') pct = 100;
  else pct = ratio * 100;
  $('#scan-progress-bar').style.width = `${Math.min(100, pct)}%`;
  $('#scan-progress-label').textContent = `${PHASES[p.phase] || p.phase} ${p.current}/${p.total} · ${p.label}`;
  $('#scan-phase').textContent = PHASES[p.phase] || p.phase;
  $('#scan-sub').textContent = `${p.label} · 只读遍历，不改动任何文件。`;
  setRing(pct);
}

async function doScan() {
  if (state.scan !== 'idle') { toast('扫描正在进行中，可点「取消扫描」中止'); return; }
  hideGlobalError();
  setScanUI('running');
  try {
    const res = await call('scan', {}, { context: 'scan' });
    if (!res.started) {
      setScanUI('idle');
      toast(res.reason || '扫描正在进行中');
    }
  } catch { setScanUI('idle'); }
}

function cancelScan() {
  if (state.scan !== 'running') return;
  setScanUI('cancelling');
  call('cancel_scan', {}, { quiet: true }).catch(() => {});
  $('#scan-phase').textContent = '正在取消…';
  $('#scan-progress-label').textContent = '正在停止扫描…';
}

async function onScanDone(payload) {
  try {
    state.report = await call('scan_result', {}, { context: 'scan' });
  } catch { setScanUI('idle'); return; }
  state.selected.clear();
  state.groupsCollapsed.clear();
  state.lensGroup = null;
  renderCandidates();
  renderOverview();
  setScanUI('idle');
  toast(`扫描完成：${payload.count != null ? payload.count : state.report.totals.candidate_count} 个候选项 · 预计释放 ${human(state.report.totals.expected_release)}（彻底清除后）`);
  if (state.tab === 'overview') goto('clean');
}

function onScanError(payload) {
  setScanUI('idle');
  showGlobalError(payload, 'scan');
}

function onScanCancelled() {
  setScanUI('idle');
  toast('扫描已取消，保留上次结果，未改动任何文件');
}

/* ---------- confirmation + purge ---------- */
function showModal(req) {
  $('#modal-stats').innerHTML =
    `<span>已选 <b>${req.items.length} 项</b></span>` +
    `<span>预计释放 <b>${human(req.expected_release)}</b>（彻底清除后）</span>` +
    `<span>L3 禁删 <b>${req.l3_excluded} 项</b></span>`;
  const shown = req.items.slice(0, 10);
  $('#modal-items').innerHTML = shown.map((i) =>
    `<div class="modal-item">[${esc(i.level)}] ${esc(i.path)} · ${human(i.size)} · ${esc(i.rule_id)}` +
    `<span class="consequence">后果：${esc(i.rebuild_hint || '无额外影响')}</span></div>`
  ).join('') + (req.items.length > 10
    ? `<div class="modal-item">…另有 ${req.items.length - 10} 项未展开</div>` : '');
  $('#modal-notes').innerHTML = (req.notes || []).map((n) => `<div>· ${esc(n)}</div>`).join('');
  $('#modal-confirm').checked = false;
  $('#btn-modal-exec').disabled = true;
  $('#modal').classList.remove('hidden');
}

function hideModal() {
  $('#modal').classList.add('hidden');
  state.pendingIds = [];
}

function closeModalById(id) { $(`#${id}`).classList.add('hidden'); }

async function confirmClean() {
  const ids = Array.from(state.selected);
  if (!ids.length) { toast('请先选择要清理的项目'); return; }
  const req = await call('prepare', { ids }, { context: 'command' });
  state.pendingIds = ids;
  showModal(req);
}

async function executeClean() {
  const ids = state.pendingIds.slice();
  if (!ids.length) return;
  const batch = await call('clean', { ids }, { context: 'command' });
  hideModal();
  state.selected.clear();
  toast(`批次完成：成功 ${batch.totals.succeeded} 项，失败 ${batch.totals.failed} 项；已移入隔离区，空间尚未释放`);
  await loadBatches();
  renderOverview();
  await doScan();
}

function canPurge(status) {
  return status === 'Completed' || status === 'PartiallyCompleted';
}

function batchLabel(status) {
  if (canPurge(status)) return '<span class="level l2">隔离中</span>';
  if (status === 'Purged') return '<span class="badge">已彻底清除</span>';
  if (status === 'RolledBack') return '<span class="badge">已撤销</span>';
  return `<span class="badge">${esc(status)}</span>`;
}

function renderBatches() {
  const box = $('#batch-list');
  if (!state.batches.length) {
    box.innerHTML = '<div class="group"><div class="group-empty">暂无清理记录。勾选候选项并二次确认后，才会生成批次。</div></div>';
    return;
  }
  box.innerHTML = state.batches.map((b) => {
    const terminal = !canPurge(b.status);
    const reason = b.status === 'Purged' ? '已彻底清除，不可恢复'
      : b.status === 'RolledBack' ? '已整批撤销' : '终态批次不可再操作';
    const meta = b.status === 'Purged'
      ? `已真正释放 ${human(b.totals.expected_release)} · 不可恢复`
      : b.status === 'RolledBack' ? '文件已放回原路径 · 未释放空间'
        : `占用隔离区 ${human(b.totals.expected_release)} · 空间尚未释放`;
    return `<div class="batch">
      <div>
        <div class="batch-title">${esc(b.batch_id)} · ${batchLabel(b.status)}</div>
        <div class="batch-meta">${esc(b.created_at)} · ${b.totals.items} 项 · 成功 ${b.totals.succeeded} · 失败 ${b.totals.failed} · ${esc(meta)}</div>
      </div>
      <div class="batch-actions">
        <button class="btn restore-btn" data-id="${esc(b.batch_id)}" ${terminal ? 'disabled' : ''} ${terminal ? `title="${esc(reason)}"` : ''}>整批撤销</button>
        <button class="btn danger-outline purge-btn" data-id="${esc(b.batch_id)}" ${terminal ? 'disabled' : ''} ${terminal ? `title="${esc(reason)}"` : ''}>彻底清除…</button>
      </div>
    </div>`;
  }).join('');
}

async function loadBatches() {
  state.batches = await call('batches', {}, { context: 'command' });
  renderBatches();
  renderQuarantine();
  updateHero();
}

async function restoreBatch(id) {
  const batch = await call('restore', { batchId: id }, { context: 'command' });
  toast(`撤销完成，批次状态：${batch.status} · 文件已放回原路径`);
  await loadBatches();
  renderOverview();
  await doScan();
}

function showPurgeModal(id) {
  state.purgeId = id;
  $('#purge-batch-id').textContent = `批次 ${id} · 此操作不可撤销，隔离副本将被永久删除`;
  $('#purge-input').value = '';
  $('#btn-purge-exec').disabled = true;
  $('#purge-modal').classList.remove('hidden');
  $('#purge-input').focus();
}

function hidePurgeModal() {
  $('#purge-modal').classList.add('hidden');
  state.purgeId = null;
}

async function executePurge() {
  if (!state.purgeId || $('#purge-input').value.trim() !== 'PURGE') return;
  const id = state.purgeId;
  const batch = await call('purge_batch', { batchId: id, confirm: 'PURGE' }, { context: 'command' });
  hidePurgeModal();
  toast(`批次 ${batch.batch_id} 已彻底清除，磁盘空间已真正释放`);
  await loadBatches();
  renderOverview();
}

/* ---------- project discovery + one-click directory jump ---------- */
function setProjectScanUI(next) {
  state.projectsScan = next;
  const running = next !== 'idle';
  const cancelling = next === 'cancelling';
  $('#project-progress').classList.toggle('hidden', !running);
  $('#btn-projects').disabled = running;
  $('#btn-projects').textContent = running ? '扫描中…' : '扫描项目目录';
  $('#btn-cancel-projects').classList.toggle('hidden', !running);
  $('#btn-cancel-projects').disabled = cancelling;
  $('#btn-cancel-projects').textContent = cancelling ? '正在取消…' : '取消扫描';
  if (next === 'running') {
    $('#project-progress-bar').style.width = '2%';
    $('#project-progress-label').textContent = '准备发现项目…';
  }
}

function renderProjectProgress(p) {
  const ratio = p.total ? Math.min(1, p.current / p.total) : 0;
  $('#project-progress-bar').style.width = `${Math.max(2, Math.min(100, ratio * 100))}%`;
  $('#project-progress-label').textContent = `${PHASES[p.phase] || p.phase} ${p.current}/${p.total} · ${p.label}`;
}

async function doProjectScan() {
  if (state.projectsScan !== 'idle') { toast('项目扫描正在进行中'); return; }
  hideGlobalError();
  setProjectScanUI('running');
  try {
    const res = await call('scan_projects', { roots: null }, { context: 'projects' });
    if (!res.started) {
      setProjectScanUI('idle');
      toast(res.reason || '项目扫描正在进行中');
    }
  } catch { setProjectScanUI('idle'); }
}

function cancelProjectScan() {
  if (state.projectsScan !== 'running') return;
  setProjectScanUI('cancelling');
  call('cancel_project_scan', {}, { quiet: true }).catch(() => {});
  $('#project-progress-label').textContent = '正在停止项目扫描…';
}

async function onProjectsDone() {
  try {
    state.projectResult = await call('project_result', {}, { context: 'projects' });
  } catch { setProjectScanUI('idle'); return; }
  renderProjects();
  setProjectScanUI('idle');
  updateHero();
  const res = state.projectResult;
  toast(`项目发现完成：${res.projects.length} 个项目 · ${res.roots_scanned} 个根目录${res.truncated ? ' · 结果已截断' : ''}`);
}

function onProjectsError(payload) {
  setProjectScanUI('idle');
  showGlobalError(payload, 'projects');
}

function onProjectsCancelled() {
  setProjectScanUI('idle');
  toast('项目扫描已取消，未改动任何文件');
}

function renderProjects() {
  const res = state.projectResult;
  const rows = $('#project-rows');
  if (!res) {
    $('#project-count').textContent = '尚未扫描';
    $('#project-summary').textContent = '';
    rows.innerHTML = '<tr><td colspan="7" class="empty">点击「扫描项目目录」递归发现工程。<br><button class="btn" data-action="projects" style="margin-top:8px">扫描项目目录</button></td></tr>';
    return;
  }
  const list = res.projects || [];
  const rebuildable = list.reduce((a, p) => a + (Number(p.rebuildable_size) || 0), 0);
  const review = list.filter((p) => p.suggestion === 'ReviewRecommended').length;
  const orphanWt = list.filter((p) => p.suggestion === 'OrphanWorktree').length;
  $('#project-count').textContent = `${list.length} 个项目${orphanWt ? `（含 ${orphanWt} 个孤儿 Worktree）` : ''} · ${res.roots_scanned} 个根目录 · 遍历 ${res.dirs_visited} 个目录 · 可重建产物 ${human(rebuildable)}（目录口径）`;
  const notes = [];
  if (res.truncated) notes.push('⚠ 已达到遍历或项目数量上限，结果不完整；请在「规则与设置」中收窄项目根目录。');
  for (const w of res.warnings || []) notes.push(`⚠ ${w}`);
  if (orphanWt) notes.push(`发现 ${orphanWt} 个孤儿 Git Worktree（已合并或超 14 天未活跃且无未提交变更），建议复核后用 git worktree remove 清理。`);
  if (review) notes.push(`${review} 个项目建议复核：长期未动，可归档后由你手动处理；应用不删除项目本体。`);
  $('#project-summary').innerHTML = notes.length
    ? notes.map((n) => `<div class="warn">${esc(n)}</div>`).join('')
    : '<div>结果完整，未达到上限。项目扫描为只读画像，不提供删除项目本体的操作。</div>';

  if (!list.length) {
    rows.innerHTML = '<tr><td colspan="7" class="empty">未发现带 manifest 的工程。可在「规则与设置」中指定项目根目录。</td></tr>';
    return;
  }
  rows.innerHTML = list.map((p) => {
    const isReview = p.suggestion === 'ReviewRecommended' || p.suggestion === 'OrphanWorktree';
    const kind = p.kind || 'Unknown';
    const wtMeta = p.is_worktree
      ? `<div class="path">Worktree${p.worktree_branch ? ` · ${esc(p.worktree_branch)}` : ''}${p.worktree_merged ? ' · 已合并' : ''}</div>`
      : '';
    return `<tr>
      <td><b>${esc(p.name)}</b>${p.is_worktree ? ' <span class="badge">Worktree</span>' : ''}
        <div class="path mono">${esc(p.path)}</div>
        <div class="path">${esc((p.manifests || []).join(', ') || '—')}${p.is_git_repo ? ' · git' : ''}</div>
        ${wtMeta}
      </td>
      <td><span class="badge">${esc(kind)}</span></td>
      <td class="num">${p.activity_days == null ? '—' : `${p.activity_days} 天`}</td>
      <td class="num">${human(p.total_size)}</td>
      <td class="num">${human(p.rebuildable_size)}</td>
      <td><span class="badge ${isReview ? 'review' : ''}">${esc(SUGGESTION[p.suggestion] || p.suggestion)}</span>
        ${p.has_uncommitted_changes ? '<div class="path">有未提交变更</div>' : ''}
        ${p.retained ? '<div class="path">已标记保留</div>' : ''}
      </td>
      <td><div class="project-actions">
        <button class="btn open-btn" data-open="${esc(p.path)}" title="在系统文件管理器中打开">打开目录</button>
        <button class="btn retain-btn" data-retain="${esc(p.path)}" ${p.retained ? 'disabled' : ''}>标记保留</button>
      </div></td>
    </tr>`;
  }).join('');
}

async function openProject(path) {
  await call('open_project_location', { path }, { context: 'command' });
  toast('已在系统文件管理器中打开该目录');
}

/* ---------- settings ---------- */
async function loadRules() {
  const pkg = await call('rules', {}, { context: 'command' });
  state.ruleCount = pkg.rules.length;
  state.protectedRuleCount = pkg.rules.filter((r) => r.protected).length;
  $('#rules-count-tag').textContent = `${pkg.rules.length} 条 · v${pkg.version}`;
  $('#rules-version-tag').textContent = `v${pkg.version}`;
  $('#rule-rows').innerHTML = pkg.rules.map((r) => `<tr>
    <td class="mono">${esc(r.id)}</td><td>${esc(r.tool)}</td>
    <td><span class="level ${r.level.toLowerCase()}">${esc(r.level)}</span></td>
    <td>${r.enabled ? '是' : '否'}</td>
    <td>${r.protected ? '硬保护' : r.opt_in ? '可选启用' : '—'}</td>
    <td class="path">${esc(r.reason)}</td>
    <td class="consequence">${esc(r.rebuild_hint || '—')}</td>
  </tr>`).join('');
  updateHero();
}

async function loadUpdate() {
  const s = await call('update_check', {}, { context: 'command' });
  const changes = (s.changes || []).map((c) =>
    `<div>· ${esc(c.rule_id)} ${esc(c.kind)} ${c.from_level || '—'} → ${c.to_level || '—'}${c.needs_confirmation ? '（需人工确认）' : ''}</div>`
  ).join('');
  $('#update-info').innerHTML =
    `当前 v${esc(s.current_version)}${s.incoming_version ? `，可用 v${esc(s.incoming_version)}` : ''}<br>${esc(s.message)}${s.offline ? '（离线，使用本地规则）' : ''}` +
    (changes ? `<div style="margin-top:8px">${changes}</div>` : '');
}

async function loadSettings() {
  state.loaded.settings = true;
  await Promise.all([loadRules(), loadUpdate()]);
}

async function loadStatus() {
  const s = await call('status', {}, { context: 'command' });
  state.status = s;
  $('#side-status').textContent = `v${s.app_version} · 规则 ${s.ruleset_version} · 遥测${s.telemetry && s.telemetry.enabled ? '开启' : '关闭'}`;
  $('#telemetry-tag').textContent = s.telemetry && s.telemetry.enabled ? '已开启' : '已关闭';
  $('#telemetry-info').textContent = `待上报 ${s.telemetry ? s.telemetry.pending : 0} 条；允许字段：${s.telemetry ? (s.telemetry.allowed_keys || []).join(', ') : '—'}`;
  $('#artifacts-toggle').checked = !!s.include_artifacts;
  $('#project-roots-input').value = (s.project_roots || []).join(', ');
  $('#roots-status').textContent = (s.project_roots || []).length
    ? `当前 ${s.project_roots.length} 个根目录 · 隔离区保留 ${s.quarantine_retention_days} 天`
    : '未探测到默认根目录，可手动填写 · 留空恢复自动探测';
  if (s.scan_running && state.scan === 'idle') setScanUI('running');
  if (s.projects_running && state.projectsScan === 'idle') setProjectScanUI('running');
  renderAdvisor();
  updateHero();
}

/* ---------- events ---------- */
function bindEvents() {
  if (!listen) return;
  listen('scan://progress', (e) => renderProgress(e.payload || {}));
  listen('scan://done', (e) => onScanDone(e.payload || {}));
  listen('scan://error', (e) => onScanError(e.payload || {}));
  listen('scan://cancelled', () => onScanCancelled());
  listen('projects://progress', (e) => renderProjectProgress(e.payload || {}));
  listen('projects://done', () => onProjectsDone());
  listen('projects://error', (e) => onProjectsError(e.payload || {}));
  listen('projects://cancelled', () => onProjectsCancelled());
}

function bind() {
  // Navigation is split into three groups, each in its own .nav container.
  $$('.nav-item').forEach((btn) => btn.addEventListener('click', () => goto(btn.dataset.tab)));

  $('#btn-scan-top').addEventListener('click', doScan);
  $('#btn-cancel-scan').addEventListener('click', cancelScan);
  $('#btn-cancel-overlay').addEventListener('click', cancelScan);
  $('#btn-dismiss-error').addEventListener('click', hideGlobalError);
  $('#btn-retry-scan').addEventListener('click', () => {
    hideGlobalError();
    if (state.retryContext === 'projects') doProjectScan(); else doScan();
  });

  $('#advisor').addEventListener('click', () => {
    const list = $('#advisor-list');
    const willOpen = list.classList.contains('hidden');
    list.classList.toggle('hidden', !willOpen);
    $('#advisor-caret').textContent = willOpen ? '收起 ▴' : '展开 ▾';
    $('#advisor').setAttribute('aria-expanded', willOpen ? 'true' : 'false');
  });
  $('#advisor').addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); $('#advisor').click(); }
  });

  $('#tiles').addEventListener('click', (e) => {
    const tile = e.target.closest('.module-tile');
    if (!tile) return;
    const t = TILES[Number(tile.dataset.tile)];
    if (!t) return;
    if (t.key === 'env') { goto('environments'); return; }
    state.filters.group = t.key;
    $('#filter-group').value = t.key;
    goto('clean');
    renderCandidates();
    toast(`已筛选「${t.name}」· 未执行任何清理`);
  });

  $('#lens-map').addEventListener('click', (e) => {
    const cell = e.target.closest('.lens-cell');
    if (!cell) return;
    const groups = lensGroups();
    const active = state.lensGroup ? groups.find((g) => g.key === state.lensGroup) : null;
    if (active) { toast('空间透镜只读 · 删除需走缓存清理流程'); return; }
    const group = groups[Number(cell.dataset.lensCell)];
    if (!group) return;
    state.lensGroup = group.key;
    renderLens();
    toast(`已下钻至「${group.name}」· 只读视图`);
  });
  $('#lens-crumb').addEventListener('click', (e) => {
    if (!e.target.closest('[data-crumb]')) return;
    state.lensGroup = null;
    renderLens();
  });
  $('#lens-rows').addEventListener('click', (e) => {
    const row = e.target.closest('.lens-row');
    if (!row) return;
    $$('.lens-row').forEach((r) => r.classList.remove('on'));
    row.classList.add('on');
  });

  $('#btn-quick-restore').addEventListener('click', () => {
    const pending = quarantinedBatches();
    if (pending.length) restoreBatch(pending[0].batch_id);
  });
  $('#btn-goto-batches').addEventListener('click', () => goto('batches'));

  ['#filter-text', '#filter-level', '#filter-group', '#filter-sort'].forEach((sel) => {
    $(sel).addEventListener(sel === '#filter-text' ? 'input' : 'change', (e) => {
      state.filters.text = $('#filter-text').value.trim();
      state.filters.level = $('#filter-level').value;
      state.filters.group = $('#filter-group').value;
      state.filters.sort = $('#filter-sort').value;
      if (sel === '#filter-sort' && e.target.value === 'size') toast('体积排序不表示清理优先级');
      renderCandidates();
    });
  });
  $('#btn-select-l1').addEventListener('click', () => {
    if (!state.report) { toast('请先扫描'); return; }
    for (const c of candidates()) if (c.level === 'L1' && selectable(c)) state.selected.add(c.id);
    renderCandidates();
    toast('已全选 L1 · L2 默认不勾选');
  });
  $('#btn-clear-sel').addEventListener('click', () => { state.selected.clear(); renderCandidates(); });
  $('#btn-clean').addEventListener('click', confirmClean);

  $('#candidate-groups').addEventListener('click', (e) => {
    const action = e.target.closest('[data-action]');
    if (action) {
      if (action.dataset.action === 'scan') doScan();
      if (action.dataset.action === 'reset-filter') {
        state.filters = { text: '', level: '', group: '', sort: 'risk' };
        $('#filter-text').value = ''; $('#filter-level').value = '';
        $('#filter-group').value = ''; $('#filter-sort').value = 'risk';
        renderCandidates();
      }
      return;
    }
    const head = e.target.closest('.group-head');
    if (head) {
      const key = head.dataset.group;
      const body = $(`#group-body-${key}`);
      if (!body) return;
      const collapsed = body.classList.toggle('hidden');
      if (collapsed) state.groupsCollapsed.add(key); else state.groupsCollapsed.delete(key);
      head.querySelector('.caret').textContent = collapsed ? '▸' : '▾';
      return;
    }
  });
  $('#candidate-groups').addEventListener('change', (e) => {
    const box = e.target.closest('.cand-check');
    if (!box) return;
    if (box.checked) state.selected.add(box.dataset.id);
    else state.selected.delete(box.dataset.id);
    updateSelection();
  });

  $('#modal-confirm').addEventListener('change', (e) => { $('#btn-modal-exec').disabled = !e.target.checked; });
  $('#btn-modal-exec').addEventListener('click', executeClean);
  $$('[data-close]').forEach((el) => el.addEventListener('click', () => {
    const id = el.dataset.close;
    if (id === 'purge-modal') hidePurgeModal(); else { closeModalById(id); hideModal(); }
  }));
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    hideModal(); hidePurgeModal();
  });

  $('#btn-projects').addEventListener('click', doProjectScan);
  $('#btn-cancel-projects').addEventListener('click', cancelProjectScan);
  $('#project-rows').addEventListener('click', async (e) => {
    const action = e.target.closest('[data-action]');
    if (action && action.dataset.action === 'projects') { doProjectScan(); return; }
    const open = e.target.closest('.open-btn');
    if (open) { await openProject(open.dataset.open); return; }
    const retain = e.target.closest('.retain-btn');
    if (retain) {
      await call('mark_retained', { path: retain.dataset.retain }, { context: 'command' });
      toast('已标记为保留，该项目不再出现在建议列表');
      await doProjectScan();
    }
  });

  $('#btn-batches').addEventListener('click', () => loadBatches().catch(() => {}));
  $('#btn-probe-env').addEventListener('click', () => loadEnvironments().catch(() => {}));
  $('#batch-list').addEventListener('click', (e) => {
    const restore = e.target.closest('.restore-btn');
    if (restore) { restoreBatch(restore.dataset.id); return; }
    const purge = e.target.closest('.purge-btn');
    if (purge) showPurgeModal(purge.dataset.id);
  });
  $('#purge-input').addEventListener('input', (e) => {
    $('#btn-purge-exec').disabled = e.target.value.trim() !== 'PURGE';
  });
  $('#btn-purge-exec').addEventListener('click', executePurge);

  $('#btn-update').addEventListener('click', () => loadUpdate().catch(() => {}));
  $('#btn-clear-telemetry').addEventListener('click', async () => {
    await call('clear_telemetry', {}, { context: 'command' });
    await loadStatus();
    toast('本地遥测队列已清空');
  });
  $('#btn-save-excluded').addEventListener('click', async () => {
    const paths = $('#excluded-input').value.split(',').map((s) => s.trim()).filter(Boolean);
    await call('set_excluded', { paths }, { context: 'command' });
    toast(`已保存 ${paths.length} 个排除目录`);
  });
  $('#btn-save-roots').addEventListener('click', async () => {
    const roots = $('#project-roots-input').value.split(',').map((s) => s.trim()).filter(Boolean);
    await call('set_project_roots', { roots }, { context: 'command' });
    await loadStatus();
    toast(roots.length ? `已保存 ${roots.length} 个项目根目录` : '已恢复自动探测的项目根目录');
  });
  $('#artifacts-toggle').addEventListener('change', async (e) => {
    await call('set_include_artifacts', { enabled: e.target.checked }, { context: 'command' });
    toast(e.target.checked ? '下次扫描将包含项目内可重建产物' : '下次扫描仅包含全局缓存');
  });
}

async function loadEnvironments() {
  const btn = $('#btn-probe-env');
  const statusEl = $('#env-status');
  if (btn) btn.disabled = true;
  if (statusEl) statusEl.textContent = '正在只读探测 WSL2 与 Docker…';
  try {
    const res = await call('probe_environments', {}, { context: 'command', quiet: true });
    state.loaded.environments = true;
    const wsl = res.wsl || {};
    $('#env-wsl-val').textContent = wsl.detected ? human(wsl.total_bytes) : '未检测到';
    const wslLines = [esc(wsl.note || '')];
    (wsl.distros || []).forEach((d) => {
      wslLines.push(`${esc(d.name)}：<b>${esc(human(d.size_bytes))}</b>`);
    });
    $('#env-wsl-detail').innerHTML = wslLines.filter(Boolean).join('<br />');

    const docker = res.docker || {};
    $('#env-docker-val').textContent = docker.running
      ? `${human(docker.total_bytes)}（可回收 ${human(docker.reclaimable_bytes)}）`
      : (docker.detected ? '引擎未运行' : '未检测到');
    const dockerLines = [esc(docker.note || '')];
    (docker.items || []).forEach((it) => {
      dockerLines.push(`${esc(it.kind)}：${esc(it.size_text)}（可回收 ${esc(it.reclaimable_text)}）`);
    });
    $('#env-docker-detail').innerHTML = dockerLines.filter(Boolean).join('<br />');
    if (statusEl) statusEl.textContent = '只读探测完成（数据不计入缓存清理的预计释放）';
  } catch (err) {
    if (statusEl) statusEl.textContent = `探测失败：${err && err.message ? err.message : err}`;
  } finally {
    if (btn) btn.disabled = false;
  }
}

async function loadHistory() {
  try {
    const trend = await call('scan_history', {}, { context: 'command', quiet: true });
    const noteEl = $('#trend-note');
    const chartEl = $('#trend-chart');
    if (!noteEl || !chartEl) return;
    const snaps = trend.snapshots || [];
    if (snaps.length === 0) {
      noteEl.textContent = '尚无本地趋势快照；执行一次扫描后将自动记录脱敏分类体积变化。';
      chartEl.innerHTML = '';
      return;
    }
    if (snaps.length === 1) {
      noteEl.textContent = `已记录 1 次本地脱敏快照（可释放 ${human(snaps[0].expected_release)}）；下次扫描后即可生成 30 天增长趋势。`;
      chartEl.innerHTML = '';
      return;
    }
    const delta = Number(trend.delta_bytes) || 0;
    const sign = delta >= 0 ? '+' : '-';
    const catNames = { ai: 'AI Agent/模型', packages: '包管理器', artifacts: '项目产物', editor: '编辑器', other: '其他' };
    const fastest = trend.fastest_growing_category
      ? ` · 增长最快：${catNames[trend.fastest_growing_category] || trend.fastest_growing_category} (+${human(Math.abs(trend.fastest_growing_delta || 0))})`
      : '';
    noteEl.textContent = `近 30 天变化：${sign}${human(Math.abs(delta))}（共 ${snaps.length} 次脱敏快照）${fastest}`;

    const recent = snaps.slice(-14);
    const maxVal = Math.max(1, ...recent.map((s) => Number(s.expected_release) || 0));
    const bars = recent.map((s, idx) => {
      const h = Math.max(4, Math.round(((Number(s.expected_release) || 0) / maxVal) * 44));
      const x = idx * 18 + 2;
      const y = 48 - h;
      const dateStr = String(s.ts || '').slice(5, 10);
      return `<rect x="${x}" y="${y}" width="12" height="${h}" rx="3" fill="#378ADD" opacity="${idx === recent.length - 1 ? '1' : '0.55'}"><title>${esc(dateStr)}: ${esc(human(s.expected_release))}</title></rect>`;
    }).join('');
    chartEl.innerHTML = `<svg viewBox="0 0 ${recent.length * 18 + 4} 50" height="50" style="width:100%;max-width:320px;display:block" role="img" aria-label="近 14 次扫描趋势">${bars}</svg>`;
  } catch {
    // Non-fatal: overview remains usable without history.
  }
}

bindEvents();
bind();
fillGroupFilter();
renderTiles();
renderLens();
renderQuarantine();
renderAdvisor();
renderCandidates();
renderProjects();
loadHistory();
goto('overview');
loadStatus().catch(() => {});
