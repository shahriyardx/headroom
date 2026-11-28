import type { Item, Risk } from './types';

export const RISK: Record<Risk, string> = { safe: 'Safe', review: 'Review', careful: 'Careful' };

/** Running on Windows (WebView2). Known before the first scan finishes. */
export const IS_WINDOWS = typeof navigator !== 'undefined' && navigator.userAgent.includes('Windows');

/** What the Trash and the logs are called on this system. */
export const TRASH = IS_WINDOWS ? 'Recycle Bin' : 'Trash';
const WIN_LABEL: Record<string, string> = { trash: 'Recycle Bin', logs: 'Crash dumps' };

const ALL_AREAS = [
  { key: 'overview', label: 'Overview', icon: 'gauge', section: '' },
  { key: 'projects', label: 'Projects', icon: 'folder', section: 'Developer' },
  { key: 'docker', label: 'Docker', icon: 'box', section: 'Developer' },
  { key: 'toolchains', label: 'Toolchains', icon: 'wrench', section: 'Developer' },
  { key: 'app_caches', label: 'App caches', icon: 'globe', section: 'System' },
  { key: 'logs', label: 'Logs', icon: 'log', section: 'System' },
  { key: 'trash', label: 'Trash', icon: 'trash', section: 'System' },
  { key: 'packages', label: 'Packages', icon: 'pkg', section: 'System' },
  { key: 'apps', label: 'Uninstaller', icon: 'grid', section: 'System' },
  { key: 'large_files', label: 'Large files', icon: 'file', section: 'Files' },
];

// Windows has no package cache to clean.
export const AREAS = IS_WINDOWS
  ? ALL_AREAS.filter((a) => a.key !== 'packages').map((a) => ({ ...a, label: WIN_LABEL[a.key] ?? a.label }))
  : ALL_AREAS;

const projectsIn = (l: Item[]) => new Set(l.map((i) => i.parent)).size;
const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

interface Group {
  label: string;
  icon: string;
  area: string;
  note: (leaves: Item[]) => string;
}

/** Overview rows. Large files has no row on purpose. */
export const GROUPS: Record<string, Group> = {
  turbo: { label: 'Turbo build caches', icon: 'layers', area: 'projects', note: (l) => `${plural(projectsIn(l), 'repo')} · Turborepo rebuilds these on the next build` },
  docker_build: { label: 'Docker build cache', icon: 'box', area: 'docker', note: (l) => `${l[0].meta} · rebuilt on the next build` },
  toolchains: { label: 'Developer caches', icon: 'wrench', area: 'toolchains', note: (l) => `${l.map((i) => i.name).join(', ')} · downloaded again when needed` },
  docker_images: { label: 'Unused Docker images', icon: 'box', area: 'docker', note: (l) => `${l[0].meta} · no container uses them` },
  idle_projects: { label: 'Idle project folders', icon: 'folder', area: 'projects', note: (l) => `${plural(l.length, 'folder')} in ${plural(projectsIn(l), 'project')} · no commits for 14+ days` },
  logs: { label: 'Logs', icon: 'log', area: 'logs', note: (l) => l[0].meta ?? 'Old log files' },
  trash: { label: 'Trash', icon: 'trash', area: 'trash', note: () => 'Files you already deleted' },
  packages: { label: 'Old packages', icon: 'pkg', area: 'packages', note: (l) => l[0].meta ?? 'Old package versions' },
  docker_volumes: { label: 'Docker volumes', icon: 'db', area: 'docker', note: (l) => `${plural(l.length, 'volume')} not attached · may hold database data` },
  active_projects: { label: 'Active project folders', icon: 'folder', area: 'projects', note: (l) => `${plural(l.length, 'folder')} in ${plural(projectsIn(l), 'project')} · changed in the last 14 days` },
  app_caches: { label: 'App caches', icon: 'globe', area: 'app_caches', note: (l) => l.slice(0, 3).map((i) => i.name).join(', ') + (l.length > 3 ? ` and ${l.length - 3} more` : '') },
};

if (IS_WINDOWS) {
  GROUPS.trash.label = 'Recycle Bin';
  GROUPS.logs.label = 'Crash dumps';
}
