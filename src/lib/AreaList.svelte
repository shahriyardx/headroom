<script lang="ts">
  import Icon from './Icon.svelte';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { AREAS, FILES_APP, TO_TRASH, TRASH } from './groups';
  import { app, busy, cleaning, clear, ignore, inArea, jobState, leafIds, sizeOf, tick, toggle } from './store.svelte';
  import StateIcon from './StateIcon.svelte';
  import Empty from './Empty.svelte';
  import { bytes, tilde, where } from './format';

  let { area }: { area: string } = $props();
  let query = $state('');
  let filter = $state<'all' | 'idle' | 'active'>('all');
  // Draw long lists in one go only on request; keeps page changes instant.
  const FIRST = 80;
  let showAll = $state(false);

  const meta = $derived(AREAS.find((a) => a.key === area)!);
  const projects = $derived(area === 'projects');
  const dupes = $derived(area === 'duplicates');
  // Duplicates: tick every copy except the oldest (listed first).
  function keepOldest(it: (typeof items)[number]) {
    clear(it.children.map((c) => c.id));
    for (const c of it.children.slice(1)) app.selected.add(c.id);
  }
  // A group of copies never has every copy ticked: one always stays.
  const picked = (it: (typeof items)[number]) => it.children.filter((c) => app.selected.has(c.id)).length;
  const dupeTick = (it: (typeof items)[number]) => (picked(it) === 0 ? 'off' : picked(it) === it.children.length - 1 ? 'on' : 'mix');
  const lastCopy = (it: (typeof items)[number], id: string) => !app.selected.has(id) && picked(it) >= it.children.length - 1;
  function toggleRow(it: (typeof items)[number], ids: string[]) {
    if (!dupes) toggle(ids);
    else if (picked(it)) clear(ids);
    else keepOldest(it);
  }
  const home = $derived(app.result!.home);
  const items = $derived(inArea(area));
  const rows = $derived(
    items.filter((i) => {
      const q = query.trim().toLowerCase();
      if (q && !`${i.name} ${i.path ?? ''}`.toLowerCase().includes(q)) return false;
      if (filter === 'idle') return i.reasons[0]?.ok;
      if (filter === 'active') return !i.reasons[0]?.ok;
      return true;
    }),
  );
  const allLeaves = $derived(items.flatMap((i) => (i.children.length ? i.children : [i])));
  const chosen = $derived(allLeaves.filter((l) => app.selected.has(l.id)));
  const chosenProjects = $derived(items.filter((p) => p.children.some((c) => app.selected.has(c.id))).length);
  const error = $derived(app.result!.errors.find((e) => e.area === area));
  const flip = (id: string) => (app.open = app.open === id ? null : id);
</script>

<div class="top" data-tauri-drag-region>
  <h2>{#if meta.section}<span class="crumb">{meta.section} /</span>{/if} {meta.label}</h2>
  <div class="r">{items.length} {projects ? 'projects' : dupes ? 'groups of copies' : 'items'}</div>
</div>
{#if items.length}
<div class="tools">
  <label class="search"><Icon name="search" /><input placeholder="Filter" bind:value={query} /></label>
  {#if projects}
    <div class="seg">
      <button class:on={filter === 'all'} onclick={() => (filter = 'all')}>All</button>
      <button class:on={filter === 'idle'} onclick={() => (filter = 'idle')}>Idle 14d+</button>
      <button class:on={filter === 'active'} onclick={() => (filter = 'active')}>Active</button>
    </div>
  {/if}
</div>
{/if}
<div class="list" class:p={projects}>
  {#if error}<Empty kind="error" {area} message={error.message} />
  {:else if !items.length}<Empty kind="clean" {area} />
  {:else if !rows.length}<Empty kind="filter" {area} onclear={() => { query = ''; filter = 'all'; }} />{/if}
  {#if rows.length}
    <div class="thead">
      <div></div><div>{projects ? 'Project' : dupes ? 'File' : 'Name'}</div><div>{projects ? 'Folders' : dupes ? 'Copies' : 'Details'}</div>
      {#if projects}<div>Last commit</div>{/if}<div>Size</div><div></div>
    </div>
  {/if}
  {#each showAll ? rows : rows.slice(0, FIRST) as it, ri (it.id)}
    {@const ids = leafIds(it)}
    {@const st = jobState(ids)}
    <div class="tr" class:work={st === 'work'} class:gone={st === 'ok'} class:failed={st === 'fail'} class:open={app.open === it.id} class:dim={(dupes ? dupeTick(it) : tick(ids)) === 'off'} role="button" tabindex="0"
      onclick={() => flip(it.id)} onkeydown={(e) => { if (e.key === 'Enter') flip(it.id); }}>
      {#if st}<StateIcon state={st} />{:else}
        <button class="cb {dupes ? dupeTick(it) : tick(ids)}" aria-label="Select {it.name}" title={dupes ? 'Ticks every copy but the oldest' : ''} disabled={cleaning()} onclick={(e) => { e.stopPropagation(); toggleRow(it, ids); }}></button>{/if}
      <div><div class="nm">{it.name}</div>{#if it.path}<div class="pth">{where(it, home)}</div>{/if}</div>
      {#if projects}
        <div class="fl">{#each it.children as c, i (c.id)}{#if i}{' · '}{/if}<span class:b={app.selected.has(c.id)}>{c.name}</span>{/each}</div>
        <div class="when" class:idle={it.reasons[0]?.ok}>{it.meta}</div>
      {:else}
        <div class="fl">{it.meta ?? ''}</div>
      {/if}
      <div class="s num">{bytes(it.size)}</div>
      <Icon name="chev" class="ic chev" />
    </div>
    {#if app.open === it.id}
      <div class="exp">
        <div class="card">
          {#each it.children as c, ci (c.id)}
            {@const cs = jobState([c.id])}
            <div class="fold" class:wide={dupes}>
              {#if cs}<StateIcon state={cs} />{:else}<button class="cb {app.selected.has(c.id) ? 'on' : 'off'}" aria-label="Select {c.name}" title={dupes && lastCopy(it, c.id) ? 'One copy always stays' : ''} disabled={cleaning() || (dupes && lastCopy(it, c.id))} onclick={() => toggle([c.id])}></button>{/if}
              {#if dupes && c.path}<button class="n reveal" title="Show in {FILES_APP}" onclick={() => revealItemInDir(c.path!)}>{tilde(c.name)}</button>
              {:else}<span class="n">{c.name}</span>{/if}<span class="d">{dupes && ci === 0 ? 'oldest · ' : ''}{c.meta}</span><span class="z num">{bytes(c.size)}</span>
            </div>
          {/each}
          <div class="info">
            <div>
              <div class="lbl">{it.risk === 'safe' ? 'Why it is safe' : 'Why it needs a look'}</div>
              <ul class="why">
                {#each it.reasons as r (r.text)}<li class:bad={!r.ok}><Icon name={r.ok ? 'check' : 'alert'} />{r.text}</li>{/each}
              </ul>
            </div>
            <div class="links">
              {#if it.path}<button onclick={() => revealItemInDir(it.path!)}>Open folder</button>{/if}
              {#if projects}<button onclick={() => ignore(it)}>Never suggest this project</button>{/if}
              {#if dupes}<button disabled={cleaning()} onclick={() => keepOldest(it)}>Keep oldest, tick the rest</button>{/if}
            </div>
          </div>
        </div>
      </div>
    {/if}
  {/each}
  {#if !showAll && rows.length > FIRST}
    <button class="show-all" onclick={() => (showAll = true)}>Show all {rows.length} · {rows.length - FIRST} more</button>
  {/if}
</div>
{#if items.length}
<div class="bar">
  <span class="sel">
    {#if projects}<b>{chosen.length} folders</b> in {chosenProjects} projects{:else}<b>{chosen.length} items</b>{/if}
    · <b class="num">{bytes(sizeOf(chosen))}</b>
  </span>
  <div class="r">
    {#if dupes}<button class="btn quiet" disabled={cleaning()} onclick={() => rows.forEach(keepOldest)}>Select all extra copies</button>{/if}
    <button class="btn quiet" disabled={cleaning()} onclick={() => clear(allLeaves.map((l) => l.id))}>Clear selection</button>
    <button class="btn pri" disabled={!chosen.length || busy()} onclick={() => (app.confirm = chosen.map((l) => l.id))}>
      {TO_TRASH.includes(area) ? `Move ${bytes(sizeOf(chosen))} to ${TRASH}` : `Delete ${bytes(sizeOf(chosen))}`}
    </button>
  </div>
</div>
{/if}
