<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import { TRASH } from './groups';
  import { bytes, tilde } from './format';
  import { app } from './store.svelte';
  import { map, type MapNode } from './diskMapState.svelte';

  let w = $state(0);
  let h = $state(0);
  let busyTrash = $state(false);
  let confirming = $state(false);
  let error = $state('');

  // Paths Headroom already knows how to clean: shown green.
  const cleanable = $derived(new Set((app.result?.items ?? []).flatMap((i) => [i, ...i.children]).map((i) => i.path).filter(Boolean)));

  // Blocks under 1% of the folder become one "smaller items" block: tiny
  // boxes cannot show a name and only add noise.
  const MAX = 30;
  const MIN_SHARE = 0.01;
  const shown = $derived.by(() => {
    const nodes = map.nodes.filter((n) => n.size > 0);
    const sum = nodes.reduce((s, n) => s + n.size, 0);
    const big = nodes.filter((n, k) => k < MAX && n.size >= sum * MIN_SHARE);
    const rest = nodes.slice(big.length);
    if (!rest.length) return big;
    const other: MapNode = { name: `${rest.length} smaller ${rest.length === 1 ? 'item' : 'items'}`, path: '', size: rest.reduce((s, n) => s + n.size, 0), files: rest.reduce((s, n) => s + n.files, 0), dir: false, days: 0 };
    return [...big, other];
  });
  // Every block gets at least 5% of the area, so one huge folder never squeezes
  // the others into unreadable slivers. Labels keep the real sizes.
  const rects = $derived.by(() => {
    const sum = shown.reduce((s, n) => s + n.size, 0);
    return squarify(shown.map((n) => Math.max(n.size, sum * 0.05)), w, h);
  });
  const total = $derived(map.current?.size ?? 0);
  const sel = $derived(map.nodes.find((n) => n.path === map.selected) ?? null);

  type Rect = { x: number; y: number; w: number; h: number };
  // Squarified treemap (Bruls, Huizing, van Wijk): rows of blocks kept close to square.
  function squarify(values: number[], W: number, H: number): Rect[] {
    const sum = values.reduce((a, b) => a + b, 0);
    if (!sum || W <= 0 || H <= 0) return [];
    const areas = values.map((v) => (v / sum) * W * H);
    const out: Rect[] = [];
    let x = 0, y = 0, rw = W, rh = H, i = 0;
    const worst = (row: number[], side: number) => {
      const s = row.reduce((a, b) => a + b, 0);
      return Math.max((side * side * Math.max(...row)) / (s * s), (s * s) / (side * side * Math.min(...row)));
    };
    while (i < areas.length) {
      const side = Math.min(rw, rh);
      let row = [areas[i]];
      let j = i + 1;
      while (j < areas.length && worst([...row, areas[j]], side) <= worst(row, side)) row = [...row, areas[j++]];
      const s = row.reduce((a, b) => a + b, 0);
      if (rw >= rh) {
        const cw = s / rh;
        let yy = y;
        for (const a of row) { out.push({ x, y: yy, w: cw, h: a / cw }); yy += a / cw; }
        x += cw; rw -= cw;
      } else {
        const ch = s / rw;
        let xx = x;
        for (const a of row) { out.push({ x: xx, y, w: a / ch, h: ch }); xx += a / ch; }
        y += ch; rh -= ch;
      }
      i = j;
    }
    return out;
  }

  function pick(n: MapNode) {
    if (!n.path) return;
    confirming = false;
    if (map.selected === n.path && n.dir) map.open(n.path);
    else map.selected = n.path;
  }

  async function trashIt() {
    if (!sel) return;
    if (!confirming) { confirming = true; return; }
    busyTrash = true;
    error = '';
    try {
      const size = sel.size;
      await invoke('map_trash', { path: sel.path });
      await map.afterTrash(size);
    } catch (e) {
      error = String(e);
    } finally {
      busyTrash = false;
      confirming = false;
    }
  }

  onMount(() => {
    if (!map.root && !map.building) map.build();
  });
  const days = (d: number) => (d === 0 ? 'today' : d === 1 ? '1 day ago' : `${d} days ago`);
</script>

<div class="top" data-tauri-drag-region>
  <button class="btn quiet up" aria-label="Up one folder" disabled={!map.current || map.current.path === map.root?.path} onclick={() => map.up()}><Icon name="up" /></button>
  <h2>
    {#if map.current && map.current.path !== map.root?.path}<span class="crumb">{tilde(map.current.path.slice(0, map.current.path.length - map.current.name.length))}</span>{map.current.name}
    {:else}<span class="crumb">Files /</span> Disk map{/if}
  </h2>
  <div class="r">
    {#if map.root}<div class="legend"><span><em class="lg-dir"></em>Folder</span><span><em class="lg-clean"></em>Headroom can clean it</span></div>
      <button class="btn quiet" disabled={map.building} onclick={() => map.build()}><Icon name="refresh" />Measure again</button>{/if}
  </div>
</div>

{#if map.building || !map.root}
  <div class="map-wait">
    <div class="loader"><i></i><i></i><i></i></div>
    <h4>Measuring your home folder</h4>
    <p class="mono">{map.files.toLocaleString()} files</p>
  </div>
{:else}
  <div class="mapwrap">
    <div class="map" bind:clientWidth={w} bind:clientHeight={h}>
      {#each shown as n, k (n.path || n.name)}
        {@const r = rects[k]}
        {#if r}
          <button class="blk" class:sel={n.path && n.path === map.selected} class:clean={cleanable.has(n.path)} class:rest={!n.path}
            style:left="{r.x + 3}px" style:top="{r.y + 3}px" style:width="{Math.max(r.w - 6, 0)}px" style:height="{Math.max(r.h - 6, 0)}px"
            title="{n.name} · {bytes(n.size)}" onclick={() => pick(n)} ondblclick={() => n.dir && n.path && map.open(n.path)}>
            {#if r.w > 56 && r.h > 34}<span class="n">{n.name}</span><span class="z">{bytes(n.size)}</span>{:else if r.w > 40 && r.h > 18}<span class="z">{bytes(n.size)}</span>{/if}
          </button>
        {/if}
      {/each}
    </div>
    <aside class="panel">
      {#if sel}
        <div><h3>{sel.name}</h3><div class="path">{tilde(sel.path)}</div></div>
        <div class="big">{bytes(sel.size).split(' ')[0]}<small>{bytes(sel.size).split(' ')[1]}</small></div>
        <div class="kv">
          <span>Share of this folder</span><b>{total ? Math.round((sel.size / total) * 100) : 0}%</b>
          <span>Files</span><b>{sel.files.toLocaleString()}</b>
          <span>Last changed</span><b>{days(sel.days)}</b>
        </div>
        {#if cleanable.has(sel.path)}<div class="hint-ok"><Icon name="check" />Headroom can clean this safely. Find it in the scan results.</div>{/if}
        {#if sel.dir}<p class="tip">Click it again to open it.</p>{/if}
        {#if error}<p class="err">{error}</p>{/if}
        <div class="acts">
          <button class="btn" onclick={() => revealItemInDir(sel.path)}><Icon name="ext" />Show</button>
          <button class="btn" class:warn={confirming} disabled={busyTrash} onclick={trashIt}><Icon name="trash" />{confirming ? `Move ${bytes(sel.size)} to ${TRASH}?` : `Move to ${TRASH}`}</button>
        </div>
      {:else if map.current}
        <div><h3>{map.current.name === '~' ? 'Home folder' : map.current.name}</h3><div class="path">{tilde(map.current.path)}</div></div>
        <div class="big">{bytes(map.current.size).split(' ')[0]}<small>{bytes(map.current.size).split(' ')[1]}</small></div>
        <div class="kv"><span>Files</span><b>{map.current.files.toLocaleString()}</b><span>Items here</span><b>{map.nodes.length}</b></div>
        <div>
          <div class="lbl">Biggest here</div>
          <div class="inside">
            {#each map.nodes.slice(0, 5) as n (n.path)}
              <button class="row" onclick={() => (map.selected = n.path)}><span>{n.name}</span><span>{bytes(n.size)}</span><i class="meter"><i style:width="{total ? (n.size / total) * 100 : 0}%"></i></i></button>
            {/each}
          </div>
        </div>
        <p class="tip">Click a block to see it. Click it again to open it.</p>
      {/if}
    </aside>
  </div>
{/if}
