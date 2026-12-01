<script lang="ts">
  import Icon from './Icon.svelte';
  import { AREAS, GROUPS, OWN_PAGE, RISK } from './groups';
  import { app, busy, cleaning, jobState, leaves, scan, selectedLeaves, sizeOf, tick, toggle } from './store.svelte';
  import StateIcon from './StateIcon.svelte';
  import { Tween } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import { bytes, pct } from './format';
  import type { Item } from './types';

  // Apps are uninstalled from their own screen; they are not junk.
  const all = $derived(leaves().filter((l) => !OWN_PAGE.includes(l.area)));
  const groups = $derived.by(() => {
    const m = new Map<string, Item[]>();
    for (const l of all) if (GROUPS[l.group]) m.set(l.group, [...(m.get(l.group) ?? []), l]);
    return [...m]
      .map(([key, items]) => ({ key, items, ids: items.map((i) => i.id), size: sizeOf(items), safe: items.every((i) => i.selected) }))
      .sort((a, b) => b.size - a.size);
  });
  const safeSize = $derived(sizeOf(all.filter((l) => l.selected)));
  const reviewSize = $derived(sizeOf(all.filter((l) => !l.selected && l.area !== 'large_files')));
  const chosen = $derived(selectedLeaves().filter((l) => !OWN_PAGE.includes(l.area)));
  const chosenSize = $derived(sizeOf(chosen));
  const chosenGroups = $derived(groups.filter((g) => tick(g.ids) !== 'off').length);
  const disk = $derived(app.result!.disk);
  const job = $derived(app.job);
  const freed = new Tween(0, { duration: 600, easing: cubicOut });
  $effect(() => {
    freed.target = job?.freed ?? 0;
  });
  const hero = $derived(bytes(job ? freed.current : safeSize).split(' '));
  // While cleaning: what is left of the job, and what is already free.
  const left = $derived(job ? Math.max(0, job.total - freed.current) : chosenSize);
  const gone = $derived(job && !job.done ? freed.current : 0);
  const sections = [
    { title: 'Recommended', safe: true, note: 'ticked for you' },
    { title: 'Needs a look', safe: false, note: 'not ticked' },
  ];
</script>

<div class="top" data-tauri-drag-region>
  <h2>Overview</h2>
  <div class="r">
    {cleaning() ? 'Cleaning…' : app.scanning ? 'Updating…' : `Scanned at ${app.scannedAt}`}
    <button class="btn" onclick={() => scan()} disabled={app.scanning || busy()}><Icon name="refresh" />Rescan</button>
  </div>
</div>
<div class="body">
  {#if app.last}
    <div class="banner">
      <span>Freed <b>{bytes(app.last.freed)}</b>.{#if app.last.failed.length} {app.last.failed.length} could not be cleaned:{/if}</span>
      <button class="btn quiet" onclick={() => (app.last = null)}>Dismiss</button>
      {#each app.last.failed.slice(0, 3) as f (f.id)}<div class="fail" title={f.name}>{f.name.split(/[\\/]/).pop()}: {f.message}</div>{/each}
      {#if app.last.failed.length > 3}<div class="fail">and {app.last.failed.length - 3} more</div>{/if}
    </div>
  {/if}
  {#if app.error}<div class="notice"><Icon name="alert" /><b>Scan failed</b><span>{app.error}. These numbers may be out of date.</span></div>{/if}
  {#each app.result!.errors as e (e.area)}<div class="notice"><Icon name="alert" /><b>{AREAS.find((a) => a.key === e.area)?.label ?? e.area}</b><span>{e.message}</span></div>{/each}

  <div class="eyebrow">{job ? (job.done ? 'Freed' : 'Freed so far') : 'Safe to clean'}</div>
  <div class="hero">
    <div class="big num">{hero[0]}<small>{hero[1]}</small></div>
    <div class="more">{job ? `of ${bytes(job.total)}` : `+ ${bytes(reviewSize)} more you can review`}</div>
  </div>
  <div class="stor" class:busy={cleaning()}>
    <i class="u" style:width="{pct(disk.used - gone - left, disk.total)}%"></i>
    <i class="f" style:width="{pct(gone, disk.total)}%"></i>
    <i class="c" style:width="{pct(left, disk.total)}%"></i>
  </div>
  <div class="leg">
    <span><em style:background="#3a3a41"></em>Used <b>{bytes(disk.used - gone - left)}</b></span>
    <span><em style:background="var(--fg)"></em>{job ? 'Left to clean' : 'Selected'} <b>{bytes(left)}</b></span>
    <span><em style:background="var(--raise)" style:border="1px solid var(--line-2)"></em>Free <b>{bytes(disk.free + gone)}</b></span>
    <span class="after">After clean: <b>{bytes(disk.free + gone + left)} free</b></span>
  </div>

  {#each sections as sec (sec.title)}
    {@const list = groups.filter((g) => g.safe === sec.safe)}
    {#if list.length}
      <div class="sec">{sec.title}<span class="r">{sec.note}</span></div>
      {#each list as g, gi (g.key)}
        {@const st = jobState(g.ids)}
        <div class="row" class:work={st === 'work'} class:gone={st === 'ok'} class:failed={st === 'fail'} role="button" tabindex="0"
          onclick={() => { app.view = GROUPS[g.key].area; app.open = null; }}
          onkeydown={(e) => { if (e.key === 'Enter') app.view = GROUPS[g.key].area; }}>
          {#if st}<StateIcon state={st} />{:else}
            <button class="cb {tick(g.ids)}" aria-label="Select {GROUPS[g.key].label}" disabled={cleaning()}
              onclick={(e) => { e.stopPropagation(); toggle(g.ids); }}></button>{/if}
          <span class="tile"><Icon name={GROUPS[g.key].icon} /></span>
          <div class="t"><div>{GROUPS[g.key].label}</div><div>{st === 'work' ? 'Cleaning…' : st === 'ok' ? 'Done' : st === 'fail' ? 'Some items could not be cleaned' : st === 'queued' ? 'Waiting' : GROUPS[g.key].note(g.items)}</div></div>
          <span class="pill p-{g.items[0].risk}">{RISK[g.items[0].risk]}</span>
          <span class="s num">{bytes(g.size)}</span>
          <Icon name="chev" class="ic chev" />
        </div>
      {/each}
    {/if}
  {/each}
</div>
<div class="bar">
  <span class="sel"><b>{chosenGroups} groups</b> selected</span>
  <div class="r">
    <button class="btn pri" disabled={!chosen.length || busy()} onclick={() => (app.confirm = chosen.map((l) => l.id))}>
      Clean {bytes(chosenSize)}
    </button>
  </div>
</div>
