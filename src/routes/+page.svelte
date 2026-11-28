<script lang="ts">
  import '@fontsource-variable/geist';
  import '@fontsource-variable/geist-mono';
  import '../app.css';
  import { onMount } from 'svelte';
  import { app, start } from '$lib/store.svelte';
  import Sidebar from '$lib/Sidebar.svelte';
  import Overview from '$lib/Overview.svelte';
  import AreaList from '$lib/AreaList.svelte';
  import AppList from '$lib/AppList.svelte';
  import DiskMap from '$lib/DiskMap.svelte';
  import Startup from '$lib/Startup.svelte';
  import Confirm from '$lib/Confirm.svelte';
  import Scanning from '$lib/Scanning.svelte';
  import Access from '$lib/Access.svelte';
  import ActivityBar from '$lib/ActivityBar.svelte';
  import { busy } from '$lib/store.svelte';
  import { AREAS } from '$lib/groups';
  import { watchUpdates } from '$lib/update.svelte';

  const scanningView = $derived((app.scanning && !app.quiet && !app.browsing) || app.reveal || !app.result);
  const key = $derived(scanningView ? 'scan' : app.view);

  // Keyboard: 1-9 jump to a page, up/down walk the sidebar. Ignored while typing.
  function keys(e: KeyboardEvent) {
    if ((app.scanning && !app.quiet) || !app.result || app.confirm || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.target instanceof HTMLInputElement) return;
    const i = AREAS.findIndex((a) => a.key === app.view);
    let next = -1;
    if (/^[1-9]$/.test(e.key)) next = Number(e.key) - 1;
    else if (e.key === 'ArrowDown') next = Math.min(AREAS.length - 1, i + 1);
    else if (e.key === 'ArrowUp') next = Math.max(0, i - 1);
    if (next < 0 || next >= AREAS.length) return;
    e.preventDefault();
    app.view = AREAS[next].key;
    app.reveal = false;
    app.open = null;
  }

  onMount(() => {
    start();
    watchUpdates();
  });
</script>

<svelte:window onkeydown={keys} />

<div class="win" class:busy={app.scanning || busy()}>
  <Sidebar />
  <section class="main">
    <!-- Pages switch instantly: WebKitGTK re-renders text during whole-page fades,
         which shows as glitter. Motion comes from the sidebar highlight instead. -->
    {#key key}
      <div class="view">
        {#if app.access === 'needed' && !app.result}
          <Access />
        {:else if scanningView}
          <Scanning />
        {:else if app.view === 'overview'}
          <Overview />
        {:else if app.view === 'startup'}
          <Startup />
        {:else if app.view === 'diskmap'}
          <DiskMap />
        {:else if app.view === 'apps'}
          <AppList />
        {:else}
          <AreaList area={app.view} />
        {/if}
      </div>
    {/key}
    {#if app.job && !scanningView}<ActivityBar />{/if}
  </section>
  {#if app.confirm}<Confirm ids={app.confirm} />{/if}
</div>
