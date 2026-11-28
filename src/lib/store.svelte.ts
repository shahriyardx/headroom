import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { SvelteSet } from 'svelte/reactivity';
import type { CleanResult, Item, Job, Progress, ScanResult, Step } from './types';

export const app = $state({
  view: 'overview',
  result: null as ScanResult | null,
  scannedAt: '',
  scanning: false,
  /** Rescan without the scanning screen (after a clean). */
  quiet: false,
  /** Keep the finished scanning screen up for a moment before the results. */
  reveal: false,
  started: 0,
  scanSecs: 0,
  /** Areas finished in the running scan (their items are in `result` already). */
  areas: {} as Record<string, Omit<Extract<Progress, { kind: 'area' }>, 'items'>>,
  /** A finished area's page is open while the scan still runs. */
  browsing: false,
  files: 0,
  path: '',
  job: null as Job | null,
  /** Ticked leaf ids (project folders and every non-project item). */
  selected: new SvelteSet<string>(),
  open: null as string | null,
  /** Leaf ids waiting in the Confirm dialog. */
  confirm: null as string[] | null,
  last: null as CleanResult | null,
  error: '',
  /** Full Disk Access (macOS): 'needed' shows the one-time setup screen instead of scanning. */
  access: 'checking' as 'checking' | 'ok' | 'needed' | 'skipped',
  /** Area being rescanned on its own (Docker). */
  refreshing: '',
});

export const inArea = (area: string): Item[] => app.result?.items.filter((i) => i.area === area) ?? [];

export const leafIds = (item: Item): string[] => (item.children.length ? item.children.map((c) => c.id) : [item.id]);

export function leaves(): Item[] {
  return (app.result?.items ?? []).flatMap((i) =>
    i.children.length ? i.children.map((c) => ({ ...c, parent: i.id })) : [i],
  );
}

export const sizeOf = (list: Item[]) => list.reduce((s, i) => s + i.size, 0);

export const selectedLeaves = () => leaves().filter((l) => app.selected.has(l.id));

export function tick(ids: string[]): 'on' | 'off' | 'mix' {
  const n = ids.filter((id) => app.selected.has(id)).length;
  return n === 0 ? 'off' : n === ids.length ? 'on' : 'mix';
}

export function toggle(ids: string[]) {
  const on = tick(ids) !== 'on';
  for (const id of ids) {
    if (on) app.selected.add(id);
    else app.selected.delete(id);
  }
}

export function clear(ids: string[]) {
  for (const id of ids) app.selected.delete(id);
}

let poll: ReturnType<typeof setInterval> | undefined;

/** First scan. Without Full Disk Access macOS asks once per protected folder, so ask for it once instead. */
export async function start() {
  if (await invoke<boolean>('full_disk_access')) {
    app.access = 'ok';
    return scan();
  }
  app.access = 'needed';
  poll = setInterval(async () => {
    if (!(await invoke<boolean>('full_disk_access'))) return;
    clearInterval(poll);
    app.access = 'ok';
    scan();
  }, 1500);
}

/** Scan anyway; macOS will ask folder by folder. */
export function skipAccess() {
  clearInterval(poll);
  app.access = 'skipped';
  scan();
}

export async function scan(quiet = false) {
  if (app.scanning) return;
  // A dialog opened on the old results must not survive into the new ones.
  Object.assign(app, { scanning: true, quiet, browsing: false, confirm: null, areas: {}, files: 0, path: '', error: '', started: Date.now() });
  // A full scan fills the result area by area, so finished pages open early.
  const first = !app.result;
  if (!quiet) {
    app.selected.clear();
    if (first) {
      const [home, os] = await invoke<[string, string]>('home_and_os');
      app.result = { home, os, items: [], disk: { total: 0, used: 0, free: 0 }, errors: [] };
    }
  }
  const stop = await listen<Progress>('scan-progress', (e) => {
    const p = e.payload;
    if (p.kind === 'tick') {
      app.files = p.files;
      app.path = p.path;
      return;
    }
    const { items, ...area } = p;
    app.areas[p.area] = area;
    if (quiet || !app.result) return;
    app.result.items = app.result.items.filter((i) => i.area !== p.area).concat(items);
    for (const l of items.flatMap((i) => (i.children.length ? i.children : [i]))) if (l.selected) app.selected.add(l.id);
  });
  try {
    const r = await invoke<ScanResult>('scan');
    // Keep what was ticked during the scan (ids stay the same), minus what is gone.
    const kept = new Set(app.selected);
    app.result = r;
    app.selected.clear();
    for (const l of leaves()) if (kept.has(l.id)) app.selected.add(l.id);
    app.scannedAt = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    app.scanSecs = (Date.now() - app.started) / 1000;
    if (!quiet && !app.browsing) app.reveal = true;
  } catch (e) {
    app.error = String(e);
    if (first && !quiet) app.result = null;
  } finally {
    stop();
    app.scanning = false;
    app.quiet = false;
    app.browsing = false;
  }
}

/** After a clean: drop what is gone and read the disk again, without a full scan. */
async function afterClean(done: string[]) {
  if (app.scanning || !app.result) return;
  Object.assign(app, { scanning: true, quiet: true });
  let ok = true;
  try {
    const [items, disk] = await invoke<[Item[], ScanResult['disk']]>('after_clean', { done });
    const kept = new Set(app.selected);
    app.result = { ...app.result, items, disk };
    app.selected.clear();
    for (const l of leaves()) if (kept.has(l.id)) app.selected.add(l.id);
  } catch {
    ok = false;
  }
  Object.assign(app, { scanning: false, quiet: false });
  if (!ok) await scan(true);
}

/** Rescan Docker alone, e.g. after starting the daemon, without redoing the whole scan. */
export async function rescanDocker() {
  const r = app.result;
  if (!r || busy()) return;
  app.refreshing = 'docker';
  const stale = r.items.filter((i) => i.area === 'docker').flatMap(leafIds);
  // The old error stays up while scanning, so the page never flashes "tidy" in between.
  const others = () => r.errors.filter((e) => e.area !== 'docker');
  try {
    const found = await invoke<Item[]>('rescan_docker');
    r.items = [...r.items.filter((i) => i.area !== 'docker'), ...found];
    r.errors = others();
    for (const id of stale) app.selected.delete(id);
    for (const i of found) for (const l of i.children.length ? i.children : [i]) if (l.selected) app.selected.add(l.id);
  } catch (e) {
    r.errors = [...others(), { area: 'docker', message: String(e) }];
  } finally {
    app.refreshing = '';
  }
}

/** Clean in the background. The UI stays usable; rows and the activity bar follow `app.job`. */
export async function clean(ids: string[]) {
  const chosen = leaves().filter((l) => ids.includes(l.id));
  app.confirm = null;
  app.job = {
    ids,
    names: Object.fromEntries(chosen.map((l) => [l.id, l.name])),
    sizes: Object.fromEntries(chosen.map((l) => [l.id, l.size])),
    total: sizeOf(chosen),
    steps: {},
    current: '',
    freed: 0,
    done: false,
    secs: 0,
    started: Date.now(),
  };
  const job = app.job;
  const stop = await listen<[string, Step]>('clean-progress', (e) => {
    const [id, step] = e.payload;
    job.steps[id] = step;
    if (step === 'start') job.current = job.names[id] ?? '';
    if (step === 'ok') job.freed += job.sizes[id] ?? 0;
  });
  let done: string[] | null = null;
  try {
    const r = await invoke<CleanResult>('clean', { ids });
    job.freed = r.freed;
    done = r.done;
    if (r.failed.length) app.last = r;
  } catch (e) {
    app.last = { freed: job.freed, failed: [{ id: '', name: 'Clean', message: String(e) }], done: [] };
  } finally {
    stop();
    job.done = true;
    job.secs = (Date.now() - job.started) / 1000;
  }
  if (done) await afterClean(done);
  else await scan(true);
  setTimeout(() => {
    if (app.job === job) app.job = null;
  }, 3500);
}

/** Cleaning state of a row: null when the row is not part of the running job. */
export function jobState(ids: string[]): null | 'queued' | 'work' | 'ok' | 'fail' {
  const job = app.job;
  if (!job || !ids.some((id) => job.ids.includes(id))) return null;
  const steps = ids.map((id) => job.steps[id]);
  if (steps.includes('start')) return 'work';
  if (steps.every((s) => s && s !== 'start')) return steps.includes('fail') ? 'fail' : 'ok';
  return 'queued';
}

/** A clean is running: nothing can be ticked. A rescan after it still lets you tick (ids stay the same). */
export const cleaning = () => !!app.job && !app.job.done;

/** True while cleaning or scanning: nothing can be removed. */
export const busy = () => (!!app.job && !app.job.done) || app.scanning || !!app.refreshing;

export async function ignore(item: Item) {
  if (!item.path || !app.result) return;
  await invoke('ignore_project', { path: item.path });
  clear(leafIds(item));
  app.result.items = app.result.items.filter((i) => i.id !== item.id);
}
