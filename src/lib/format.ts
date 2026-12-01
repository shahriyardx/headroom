import type { Item } from './types';

export function bytes(n: number): string {
  if (n >= 1e12) return `${(n / 1e12).toFixed(1)} TB`;
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} KB`;
  return `${Math.round(n)} B`;
}

/** 9 s, 4 min 9 s. */
export function secs(n: number): string {
  const s = Math.floor(n);
  return s < 60 ? `${s} s` : `${Math.floor(s / 60)} min ${s % 60} s`;
}

export const pct = (a: number, b: number) => (b > 0 ? Math.max(0, (a / b) * 100) : 0);

function short(path: string, home: string) {
  if (path === home) return '~';
  return path.startsWith(home + '/') || path.startsWith(home + '\\') ? '~' + path.slice(home.length) : path;
}

const dirname = (p: string) => p.slice(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\'))) || '/';

/** A home folder at the start of a path becomes ~ (Linux, macOS and Windows). */
export const tilde = (p: string) => p.replace(/^\/home\/[^/]+|^\/Users\/[^/]+|^[A-Za-z]:\\Users\\[^\\]+/, '~');

/** Path shown under a row name: the parent folder for projects and files, else the path itself. */
export function where(item: Item, home: string): string {
  if (!item.path) return '';
  const p = item.area === 'projects' || item.area === 'large_files' || item.area === 'downloads' ? dirname(item.path) : item.path;
  return short(p, home);
}
