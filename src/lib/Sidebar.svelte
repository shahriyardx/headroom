<script lang="ts">
  import Icon from './Icon.svelte';
  import { AREAS, OWN_PAGE } from './groups';
  import { app, inArea, selectedLeaves, sizeOf } from './store.svelte';
  import { startup } from './startupState.svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { installUpdate, update } from './update.svelte';

  const live = $derived(app.scanning && !app.quiet);
  const areaSize = (key: string) => (live ? app.areas[key]?.size : app.result ? sizeOf(inArea(key)) : undefined);
  // Same condition +page uses to show the scan screen: nothing to navigate to yet.
  // Locked only while a scan runs: the finished scan screen can be left from here.
  // During a scan: Overview (the scan screen), Startup and every finished area open.
  const locked = (key: string) => !app.result || (live && !['overview', 'startup'].includes(key) && !app.areas[key]);
  function go(key: string) {
    if (live) app.browsing = key !== 'overview';
    app.view = key;
    app.open = null;
    app.reveal = false;
  }
  const appCount = $derived(inArea('apps').length);
  import { bytes, pct } from './format';

  // Sliding highlight behind the active item.
  let buttons: HTMLButtonElement[] = $state([]);
  let pill = $state({ y: 0, h: 0, ready: false });
  $effect(() => {
    void update.version; // the update button moves the items down
    const el = buttons[AREAS.findIndex((a) => a.key === app.view)];
    if (el) pill = { y: el.offsetTop, h: el.offsetHeight, ready: pill.ready || el.offsetHeight > 0 };
  });

  const disk = $derived(app.result?.disk);
  const job = $derived(app.job);
  const chosen = $derived(job ? job.total - job.freed : sizeOf(selectedLeaves().filter((l) => !OWN_PAGE.includes(l.area))));
  const free = $derived(disk ? disk.free + (job && !job.done ? job.freed : 0) : 0);
</script>

<aside class="side">
  <div class="drag" data-tauri-drag-region></div>
  <i class="nav-pill" class:ready={pill.ready} style:transform="translateY({pill.y}px)" style:height="{pill.h}px"></i>
  <div class="brand"><img class="mark" src="/favicon.png" alt="" />Headroom</div>
  {#if update.version}
    <div class="upd">
      {#if update.mode === 'manual'}
        <button onclick={() => openUrl('https://github.com/shahriyardx/headroom/releases/latest')}><Icon name="arrow" />Headroom {update.version} is out</button>
      {:else if update.busy}
        <span class="upd-busy">Updating… {update.pct}%</span><i class="upd-bar" style:width="{update.pct}%"></i>
      {:else}
        <button onclick={installUpdate}><Icon name="refresh" />Update to {update.version}</button>
      {/if}
      {#if update.error}<span class="upd-err" title={update.error}>Update failed. Try again later.</span>{/if}
    </div>
  {/if}
  {#each AREAS as a, i (a.key)}
    {#if a.section && a.section !== AREAS[i - 1]?.section}<div class="grp">{a.section}</div>{/if}
    <button class="item" bind:this={buttons[i]} class:on={app.view === a.key} disabled={locked(a.key)} onclick={() => go(a.key)}>
      <Icon name={a.icon} />{a.label}
      {#if a.key === 'apps'}
        <span class="sz" class:hide={!app.result || live}>{appCount}</span>
      {:else if a.key === 'startup'}
        <span class="sz" class:hide={!startup.items}>{startup.items?.filter((e) => e.on).length ?? ''}</span>
      {:else if !['overview', 'diskmap', 'startup'].includes(a.key)}
        {@const size = areaSize(a.key)}
        <span class="sz" class:hide={size === undefined}>{size === undefined ? '' : bytes(size)}</span>
      {/if}
    </button>
  {/each}
  {#if disk}
    {@const used = disk.used - (free - disk.free)}
    <div class="disk">
      <div class="disk-head"><span>Disk</span><span class="mono">{Math.round(pct(used, disk.total))}% used</span></div>
      <div class="disk-bar">
        <i class="disk-used" style:width="{pct(used - chosen, disk.total)}%"></i>
        <i class="disk-sel" style:width="{pct(chosen, disk.total)}%"></i>
      </div>
      <div class="disk-foot mono">{bytes(free)} free of {bytes(disk.total)}</div>
    </div>
  {/if}
</aside>
