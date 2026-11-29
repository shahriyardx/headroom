<script lang="ts">
  import Icon from './Icon.svelte';
  import { GROUPS, IS_LINUX, IS_WINDOWS, TO_TRASH, TRASH } from './groups';
  import { app, clean, leaves, sizeOf } from './store.svelte';
  import { bytes } from './format';

  let { ids }: { ids: string[] } = $props();
  const chosen = $derived(leaves().filter((l) => ids.includes(l.id)));
  const total = $derived(sizeOf(chosen));
  const parents = $derived(new Map((app.result?.items ?? []).map((i) => [i.id, i])));
  const apps = $derived(new Set(chosen.filter((l) => l.area === 'apps').map((l) => l.parent)));
  const onlyApps = $derived(chosen.every((l) => l.area === 'apps'));
  // One row per group, or per app with the parts that go ("App, Cache").
  const rows = $derived.by(() => {
    const m = new Map<string, { size: number; parts: Set<string> }>();
    for (const l of chosen) {
      const isApp = l.area === 'apps';
      const k = isApp ? (parents.get(l.parent ?? '')?.name ?? 'App') : (GROUPS[l.group]?.label ?? 'Large files');
      const r = m.get(k) ?? { size: 0, parts: new Set<string>() };
      r.size += l.size;
      if (isApp) r.parts.add(l.name);
      m.set(k, r);
    }
    return [...m].map(([name, r]) => ({ name, size: r.size, parts: [...r.parts].join(', ') })).sort((a, b) => b.size - a.size);
  });
  const needsRoot = $derived(
    IS_WINDOWS
      ? chosen.some((l) => l.group === 'win_update')
      : IS_LINUX && chosen.some((l) => l.group === 'logs' || l.group === 'packages' || l.group === 'snap_old' || (l.group === 'app_part' && ['package', 'aur', 'deb', 'rpm', 'snap'].includes(parents.get(l.parent ?? '')?.kind ?? ''))),
  );
  const steam = $derived(chosen.some((l) => l.group === 'app_part' && parents.get(l.parent ?? '')?.kind === 'steam'));
  const toTrash = $derived(chosen.some((l) => TO_TRASH.includes(l.area)));
  const risky = $derived(chosen.some((l) => l.risk !== 'safe'));
</script>

<!-- No fade: WebKitGTK redraws all text under a fading full-window layer (flicker). -->
<div class="scrim">
  <div class="dlg" role="dialog" aria-modal="true" aria-labelledby="confirm-title">
    <div class="hd">
      <h3 id="confirm-title">{onlyApps ? `Uninstall ${apps.size} ${apps.size === 1 ? 'app' : 'apps'}?` : `Clean ${bytes(total)}?`}</h3>
      <p>
        {onlyApps
          ? `${bytes(total)} will be removed: the apps and the parts you ticked. Anything you did not tick stays.`
          : risky
          ? 'Some items you picked need a look. Check the list before you go on.'
          : 'Everything below can be rebuilt or downloaded again. Your files in Documents, Pictures and Videos are never touched.'}
      </p>
    </div>
    <ul>
      {#each rows as r (r.name)}<li><span>{r.name}{#if r.parts}<small>{r.parts}</small>{/if}</span><span>{bytes(r.size)}</span></li>{/each}
      <li><span>Total</span><span>{bytes(total)}</span></li>
    </ul>
    {#if needsRoot}<div class="hint"><Icon name="lock" />{IS_WINDOWS ? 'This needs admin rights. Windows asks once.' : 'This needs your password. You will see one prompt.'}</div>{/if}
    {#if steam}<div class="hint"><Icon name="alert" />Steam opens and asks you to confirm each game.</div>{/if}
    {#if toTrash}<div class="hint"><Icon name="trash" />Files go to the {TRASH}, so you can get them back. Empty the {TRASH} to free the space.</div>{/if}
    <div class="ft">
      <button class="btn" onclick={() => (app.confirm = null)}>Cancel</button>
      <button class="btn pri" onclick={() => clean(ids)}>{onlyApps ? 'Uninstall' : `Clean ${bytes(total)}`}</button>
    </div>
  </div>
</div>
