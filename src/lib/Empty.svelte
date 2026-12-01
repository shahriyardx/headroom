<script lang="ts">
  import Icon from './Icon.svelte';
  import { IS_WINDOWS } from './groups';
  import { app, busy, rescanDocker, scan } from './store.svelte';

  type Kind = 'clean' | 'error' | 'filter';
  let { kind, area, message = '', onclear }: { kind: Kind; area: string; message?: string; onclear?: () => void } = $props();

  // Docker has its own scanner, so its page rescans only Docker.
  const rescan = () => (area === 'docker' ? rescanDocker() : scan());

  // [title, line, location]
  const COPY: Record<string, [string, string, string]> = {
    apps: ['No apps found', 'Apps in your launcher show up here.', 'launcher entries'],
    projects: ['No build folders', 'Projects with node_modules, .venv, .next, .turbo or target show up here.', '~'],
    docker: ['Docker is tidy', 'No unused images, build cache or loose volumes.', 'Docker'],
    toolchains: ['Tool caches are small', 'go, uv, npm, pnpm, bun, mise and cargo caches show up here.', '~/.cache'],
    app_caches: ['App caches are small', 'Big caches from your apps show up here.', '~/.cache'],
    logs: ['Logs are small', 'The system journal is under 200 MB.', 'systemd journal'],
    trash: ['Trash is empty', 'Files you delete in other apps show up here.', '~/.local/share/Trash'],
    packages: ['No old packages', 'Old package versions, old snap versions and unused Flatpak runtimes show up here.', 'pacman, snap, Flatpak'],
    large_files: ['No large files', `Files over 1 GB in your home folder${IS_WINDOWS ? ' and other drives' : ''} show up here.`, '~'],
    downloads: ['No old downloads', 'Downloads nobody changed for 90 days show up here.', '~/Downloads'],
    duplicates: ['No duplicates', 'Exact copies of files over 1 MB show up here.', '~'],
    leftovers: ['No leftovers', 'Settings and data of apps you removed show up here after 90 days unused.', '~/.config, ~/.local/share'],
    iphone: ['No iPhone backups', 'Backups of iPhones and iPads show up here.', 'MobileSync'],
  };
  // macOS keeps these in different places.
  const MAC: Record<string, [string, string, string]> = {
    toolchains: ['Developer caches are small', 'Xcode, npm, pip, Go and other developer caches show up here.', '~/Library/Caches'],
    app_caches: ['App caches are small', 'Big caches from your apps show up here.', '~/Library/Caches'],
    logs: ['Logs are small', 'Log files apps write in ~/Library/Logs show up here.', '~/Library/Logs'],
    trash: ['Trash is empty', 'Files you delete in Finder show up here.', '~/.Trash'],
    packages: ['No old downloads', 'Old Homebrew downloads and versions show up here.', 'Homebrew cache'],
    apps: ['No apps found', 'Apps in /Applications show up here.', '/Applications'],
    leftovers: ['No leftovers', 'Data of apps you removed shows up here after 90 days unused.', '~/Library'],
  };
  const WIN: Record<string, [string, string, string]> = {
    toolchains: ['Developer caches are small', 'npm, pnpm, yarn, bun, pip, uv, Go, Cargo, Gradle and NuGet caches show up here.', '~\\AppData'],
    app_caches: ['App caches are small', 'Cache folders inside your apps\' AppData folders show up here.', '~\\AppData'],
    logs: ['No crash reports', 'Crash dumps and error reports show up here.', '~\\AppData\\Local'],
    trash: ['Recycle Bin is empty', 'Files you delete in File Explorer show up here.', 'Recycle Bin'],
    packages: ['System files are small', 'Temporary files and old Windows Update downloads show up here.', '%TEMP%'],
    apps: ['No apps found', 'Apps from Apps & features show up here.', 'Installed apps'],
    leftovers: ['No leftovers', 'Data of apps you removed shows up here after 90 days unused.', '~\\AppData'],
  };
  const copy = $derived((app.result?.os === 'macos' ? MAC[area] : app.result?.os === 'windows' ? WIN[area] : undefined) ?? COPY[area] ?? ['Nothing here', 'Nothing to clean.', '~']);
  const icon = $derived(kind === 'clean' ? 'check' : kind === 'error' ? 'alert' : 'search');

  // A few dots on the outer two rings, at fixed angles (percent of the orbit box).
  const dot = (a: number, r: number) => ({ x: 50 + Math.cos(a) * r, y: 50 + Math.sin(a) * r });
  const OUTER = [0.3, 2.2, 4.1].map((a) => dot(a, 50));
  const INNER = [1.1, 3.6].map((a) => dot(a, 36.9));
</script>

<div class="es es-{kind}">
  <div class="orbit">
    <div class="r"></div><div class="r"></div><div class="r"></div>
    <div class="spin">{#each OUTER as d, k (k)}<i style:left="{d.x}%" style:top="{d.y}%"></i>{/each}</div>
    <div class="spin back">{#each INNER as d, k (k)}<i style:left="{d.x}%" style:top="{d.y}%"></i>{/each}</div>
    <div class="core"><Icon name={icon} class={kind === 'clean' ? 'ic draw' : 'ic'} /></div>
  </div>
  {#if kind === 'clean'}
    <h4>{copy[0]}</h4>
    <p>{copy[1]}</p>
    <div class="meta"><span>Checked {app.scannedAt}</span><span>{copy[2]}</span></div>
    <button class="btn" onclick={rescan} disabled={busy()}><Icon name="refresh" />Rescan</button>
  {:else if kind === 'error'}
    <h4>{message}</h4>
    <p>Fix this, then scan again.</p>
    <button class="btn" onclick={rescan} disabled={busy()}><Icon name="refresh" />Rescan</button>
  {:else}
    <h4>No matches</h4>
    <p>Nothing here matches your filter. <button class="link" onclick={onclear}>Clear filter</button></p>
  {/if}
</div>
