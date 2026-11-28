<script lang="ts">
  import { Tween } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import Icon from './Icon.svelte';
  import { app } from './store.svelte';
  import { bytes } from './format';

  const job = $derived(app.job!);
  const finished = $derived(Object.values(job.steps).filter((s) => s === 'ok' || s === 'fail').length);
  const pct = $derived((finished / Math.max(job.ids.length, 1)) * 100);
  const freed = new Tween(0, { duration: 600, easing: cubicOut });
  $effect(() => {
    freed.target = job.freed;
  });
  const BURST = Array.from({ length: 12 }, (_, k) => {
    const a = (k / 12) * Math.PI * 2, r = 22 + (k % 3) * 5;
    return { x: Math.cos(a) * r, y: Math.sin(a) * r };
  });
</script>

<div class="act" class:fin={job.done}>
  <i class="line" style:width="{job.done ? 100 : pct}%"></i>
  <div class="ring">
    <svg viewBox="0 0 30 30">
      <circle class="trk" cx="15" cy="15" r="12" />
      <circle class="val" cx="15" cy="15" r="12" pathLength="100" style:stroke-dashoffset={100 - (job.done ? 100 : pct)} />
    </svg>
    {#if job.done}
      <div class="mid"><Icon name="check" class="ic draw" /></div>
      <div class="burst">{#each BURST as b, k (k)}<i style:--x="{b.x}px" style:--y="{b.y}px"></i>{/each}</div>
    {/if}
  </div>
  {#if job.done}
    <div class="tt">All done<span>{finished} items in {job.secs.toFixed(1)} s</span></div>
    <div class="cur">{app.scanning ? 'Updating the numbers…' : 'Numbers updated'}</div>
  {:else}
    <div class="tt">Cleaning<span>{finished} of {job.ids.length}</span></div>
    <div class="cur mono">{job.current || 'Starting…'}</div>
  {/if}
  <div class="freed"><span class="num">{bytes(freed.current)}</span><small>freed</small></div>
</div>
