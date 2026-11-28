import { invoke } from '@tauri-apps/api/core';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';

/** In-app updates. Checked once shortly after start, then every 6 hours. */
export const update = $state({
  version: '',
  /** 'app': install here. 'manual': a package install; point to the download. */
  mode: 'app' as 'app' | 'manual',
  busy: false,
  pct: 0,
  error: '',
});

let found: Update | null = null;

async function look() {
  try {
    update.mode = await invoke<'app' | 'manual'>('update_mode');
    found = await check();
    update.version = found?.version ?? '';
  } catch {
    // Offline, GitHub down or no release yet: try again later, quietly.
  }
}

export function watchUpdates() {
  setTimeout(look, 5000);
  setInterval(look, 6 * 60 * 60 * 1000);
}

export async function installUpdate() {
  if (!found || update.busy) return;
  update.busy = true;
  update.error = '';
  let total = 0;
  let got = 0;
  try {
    await found.downloadAndInstall((e) => {
      if (e.event === 'Started') total = e.data.contentLength ?? 0;
      else if (e.event === 'Progress') {
        got += e.data.chunkLength;
        update.pct = total ? Math.round((got / total) * 100) : 0;
      }
    });
    await relaunch();
  } catch (e) {
    update.error = String(e);
    update.busy = false;
  }
}
