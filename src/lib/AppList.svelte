<script lang="ts">
  import Icon from './Icon.svelte';
  import StateIcon from './StateIcon.svelte';
  import Empty from './Empty.svelte';
  import { app, busy, cleaning, clear, inArea, jobState, sizeOf, tick } from './store.svelte';
  import { bytes } from './format';
  import type { Item } from './types';

  type Filter = 'all' | 'packages' | 'appimage' | 'web' | 'steam';
  const FILTERS: [Filter, string][] = [['all', 'All'], ['packages', 'Packages'], ['appimage', 'AppImages'], ['web', 'Web apps'], ['steam', 'Games']];
  const PACKAGE_KINDS = ['package', 'aur', 'deb', 'rpm', 'flatpak', 'snap', 'hand'];
  const TAG: Record<string, string> = {
    package: 'pacman', aur: 'AUR', deb: 'apt', rpm: 'rpm', flatpak: 'Flatpak', snap: 'Snap', appimage: 'AppImage', web: 'Web app', steam: 'Steam game', hand: 'Installed by hand',
    mac: 'App', appstore: 'App Store', win: 'App',
  };

  let query = $state('');
  let filter = $state<Filter>('all');

  const items = $derived(inArea('apps'));
  const rows = $derived(
    items.filter((i) => {
      const q = query.trim().toLowerCase();
      if (q && !`${i.name} ${i.meta ?? ''}`.toLowerCase().includes(q)) return false;
      if (filter === 'all') return true;
      if (filter === 'packages') return PACKAGE_KINDS.includes(i.kind ?? '');
      return i.kind === filter;
    }),
  );
  const counts = $derived({
    packages: items.filter((i) => PACKAGE_KINDS.includes(i.kind ?? '')).length,
    web: items.filter((i) => i.kind === 'web').length,
    appimage: items.filter((i) => i.kind === 'appimage').length,
  });
  const allParts = $derived(items.flatMap((i) => i.children));
  const chosen = $derived(allParts.filter((p) => app.selected.has(p.id)));
  const chosenApps = $derived(items.filter((i) => i.children.some((c) => app.selected.has(c.id))));
  const error = $derived(app.result!.errors.find((e) => e.area === 'apps'));

  const ids = (it: Item) => it.children.map((c) => c.id);
  const leftovers = (it: Item) => it.children.filter((c) => c.group !== 'app_part');
  // The source detail after the tag: "pacman · chromium" -> "chromium".
  const detail = (it: Item) => (it.meta ?? '').split(' · ').slice(1).join(' · ');
  // A running app's App part is Careful: it cannot be picked until the app is closed.
  const canPick = (it: Item, part: Item) => !it.locked && !(part.group === 'app_part' && part.risk === 'careful');
  // One tick removes the whole app only when its App part is plainly safe. Running
  // apps and apps installed by hand are chosen part by part in the card instead.
  const quickPick = (it: Item) => !it.locked && it.children.find((c) => c.group === 'app_part')?.risk === 'safe';

  // Ticking an app ticks every part it may remove: the app, its cache, and its settings and data.
  function toggleApp(it: Item) {
    if (!quickPick(it)) return;
    if (tick(ids(it)) !== 'off') clear(ids(it));
    else for (const c of it.children) if (canPick(it, c)) app.selected.add(c.id);
  }
  function togglePart(it: Item, part: Item) {
    if (!canPick(it, part)) return;
    if (app.selected.has(part.id)) app.selected.delete(part.id);
    else app.selected.add(part.id);
  }
  const flip = (id: string) => (app.open = app.open === id ? null : id);

  // Letter tile when an app has no icon: a calm colour from its name.
  const hue = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const short = (p: string | null) => (p ?? '').replace(app.result!.home, '~');
</script>

<div class="top" data-tauri-drag-region>
  <h2><span class="crumb">Apps /</span> Uninstaller</h2>
  <div class="r">{items.length} apps{#if app.result?.os === 'linux'} · {counts.packages} packages, {counts.web} web apps, {counts.appimage} AppImages{/if}</div>
</div>
{#if items.length}
  <div class="tools">
    <label class="search"><Icon name="search" /><input placeholder="Filter apps" bind:value={query} /></label>
    <div class="seg" class:hidden={app.result?.os !== 'linux'}>
      {#each FILTERS as [key, label] (key)}
        <button class:on={filter === key} onclick={() => (filter = key)}>{label}</button>
      {/each}
    </div>
    <span class="sort">Sorted by size</span>
  </div>
{/if}
<div class="list ul">
  {#if error}<Empty kind="error" area="apps" message={error.message} />
  {:else if !items.length}<Empty kind="clean" area="apps" />
  {:else if !rows.length}<Empty kind="filter" area="apps" onclear={() => { query = ''; filter = 'all'; }} />
  {:else}
    <div class="thead"><div></div><div></div><div>App</div><div>Leftovers</div><div>Size</div><div></div></div>
  {/if}
  {#each rows as it (it.id)}
    {@const st = jobState(ids(it))}
    {@const left = leftovers(it)}
    <div class="tr" class:open={app.open === it.id} class:locked={it.locked} class:work={st === 'work'} class:gone={st === 'ok'}
      role="button" tabindex="0" onclick={() => flip(it.id)} onkeydown={(e) => { if (e.key === 'Enter') flip(it.id); }}>
      {#if st}<StateIcon state={st} />
      {:else if it.locked}<span class="lockic" title="Locked"><Icon name="lock" /></span>
      {:else}<button class="cb {tick(ids(it))}" aria-label="Select {it.name}" disabled={cleaning() || !quickPick(it)}
          title={quickPick(it) ? '' : 'Open the row to choose what to remove'} onclick={(e) => { e.stopPropagation(); toggleApp(it); }}></button>{/if}
      {#if it.icon}<img class="appic img" src={it.icon} alt="" />
      {:else}<span class="appic" style:background="hsl({hue(it.name)} 38% 34%)">{it.name.slice(0, 1).toUpperCase()}</span>{/if}
      <div class="who">
        <div class="nm">{it.name}</div>
        <div class="src"><span class="tag">{TAG[it.kind ?? ''] ?? it.kind}</span>{it.locked ? it.reasons[0]?.text.replace('. Headroom will not remove it.', '') : detail(it)}</div>
      </div>
      <div class="left">
        {#if left.length}<b class="num">{bytes(sizeOf(left))}</b> in {left.length} {left.length === 1 ? 'folder' : 'folders'}{:else}—{/if}
      </div>
      <div class="s num">{bytes(it.size)}</div>
      <Icon name="chev" class="ic chev" />
    </div>
    {#if app.open === it.id}
      <div class="exp">
        <div class="card">
          {#each it.children as c (c.id)}
            {@const cs = jobState([c.id])}
            <div class="part">
              {#if cs}<StateIcon state={cs} />
              {:else}<button class="cb {app.selected.has(c.id) ? 'on' : 'off'}" aria-label="Select {c.name}" disabled={cleaning() || !canPick(it, c)} onclick={() => togglePart(it, c)}></button>{/if}
              <span class="k">{c.name}<small>{c.meta}</small></span>
              <span class="p">{c.group === 'app_part' ? (detail(it) || short(c.path)) : short(c.path)}</span>
              <span class="z num">{bytes(c.size)}</span>
            </div>
          {/each}
          <div class="info">
            <div>
              <div class="lbl">Before you uninstall</div>
              <ul class="why">
                {#each it.reasons as r (r.text)}<li class:bad={!r.ok}><Icon name={r.ok ? 'check' : 'alert'} />{r.text}</li>{/each}
              </ul>
            </div>
          </div>
        </div>
      </div>
    {/if}
  {/each}
</div>
{#if items.length}
  <div class="bar">
    <span class="sel"><b>{chosenApps.length} {chosenApps.length === 1 ? 'app' : 'apps'}</b> · <b class="num">{bytes(sizeOf(chosen))}</b> will be removed</span>
    <div class="r">
      <button class="btn quiet" disabled={cleaning()} onclick={() => clear(allParts.map((p) => p.id))}>Clear selection</button>
      <button class="btn pri" disabled={!chosen.length || busy()} onclick={() => (app.confirm = chosen.map((p) => p.id))}>
        Uninstall {chosenApps.length || ''} {chosenApps.length === 1 ? 'app' : 'apps'}
      </button>
    </div>
  </div>
{/if}
