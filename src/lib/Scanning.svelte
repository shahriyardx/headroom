<script lang="ts">
  import { untrack } from 'svelte';
  import { Tween } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import Icon from './Icon.svelte';
  import { app, scan } from './store.svelte';
  import { bytes } from './format';

  // One ring per scanner, inner to outer. Logs, Trash and Packages share a ring.
  const RINGS = [
    { key: 'system', label: 'Logs, Trash, Packages', icon: 'log', areas: ['logs', 'trash', 'packages'] },
    { key: 'toolchains', label: 'Toolchains', icon: 'wrench', areas: ['toolchains'] },
    { key: 'app_caches', label: 'App caches', icon: 'globe', areas: ['app_caches'] },
    { key: 'projects', label: 'Projects', icon: 'folder', areas: ['projects'] },
    { key: 'large_files', label: 'Large files', icon: 'file', areas: ['large_files'] },
    { key: 'docker', label: 'Docker', icon: 'box', areas: ['docker'] },
  ];
  const C = 210, R0 = 78, STEP = 22, MAX_DOTS = 26;
  type Dot = { x: number; y: number; risk: string; big: boolean; delay: number };

  const rings = $derived(
    RINGS.map((r) => {
      const parts = r.areas.map((a) => app.areas[a]).filter(Boolean);
      const sum = (k: 'size' | 'count' | 'safe' | 'review' | 'careful') => parts.reduce((s, p) => s + p[k], 0);
      return {
        ...r,
        done: parts.length === r.areas.length,
        size: sum('size'),
        count: sum('count'),
        safe: sum('safe'),
        review: sum('review'),
        careful: sum('careful'),
      };
    }),
  );
  const RING_AREAS = RINGS.flatMap((r) => r.areas);
  const found = $derived(Object.values(app.areas).filter((a) => RING_AREAS.includes(a.area)).reduce((s, a) => s + a.size, 0));
  const finished = $derived(!app.scanning && app.reveal);

  const counter = new Tween(0, { duration: 700, easing: cubicOut });
  $effect(() => {
    counter.target = found;
  });

  let now = $state(Date.now());
  $effect(() => {
    if (!app.scanning) return;
    const t = setInterval(() => (now = Date.now()), 100);
    return () => clearInterval(t);
  });
  const secs = $derived(app.scanning ? (now - app.started) / 1000 : app.scanSecs);

  // Dots appear on a ring when its area finishes, coloured by what was found there.
  let dots = $state<Dot[]>([]);
  const placed = new Set<string>();
  $effect(() => {
    rings.forEach((r, i) => {
      if (!r.done || placed.has(r.key)) return;
      placed.add(r.key);
      // Dot count follows how many items were found; colours follow bytes per risk.
      const n = Math.min(MAX_DOTS, r.count);
      const share = (b: number) => (b && n ? Math.max(1, Math.round((b / Math.max(r.size, 1)) * n)) : 0);
      const risks = [
        ...Array(share(r.safe)).fill('safe'),
        ...Array(share(r.review)).fill('review'),
        ...Array(share(r.careful)).fill('careful'),
      ];
      const radius = R0 + i * STEP;
      const fresh = risks.map((risk, k) => {
        const a = Math.random() * Math.PI * 2;
        return { x: C + Math.cos(a) * radius, y: C + Math.sin(a) * radius, risk, big: Math.random() < 0.18, delay: k * 35 };
      });
      dots = [...untrack(() => dots), ...fresh];
    });
  });

  // Hold the finished screen briefly, then show the results.
  $effect(() => {
    if (!finished) return;
    const t = setTimeout(() => (app.reveal = false), 1800);
    return () => clearTimeout(t);
  });

  const gb = (n: number) => (n / 1e9).toFixed(1);
  const w = (part: number, whole: number) => `${whole ? (part / whole) * 100 : 0}%`;
  const doneCount = $derived(rings.filter((r) => r.done).length);
  const totals = $derived({
    safe: rings.reduce((s, r) => s + r.safe, 0),
    review: rings.reduce((s, r) => s + r.review, 0),
    careful: rings.reduce((s, r) => s + r.careful, 0),
  });
  const tip = (r: { safe: number; review: number; careful: number }) =>
    ([['Safe', r.safe], ['Needs a look', r.review], ['Careful', r.careful]] as const)
      .filter(([, b]) => b > 0)
      .map(([k, b]) => `${k}: ${bytes(b)}`)
      .join('  ·  ');
  const short = (p: string) => p.replace(/^\/home\/[^/]+/, '~');
</script>

<div class="top" data-tauri-drag-region>
  <h2>{finished ? 'Scan complete' : 'Scanning'}</h2>
  <div class="r mono">{secs.toFixed(1)} s</div>
</div>

{#if !app.scanning && !app.reveal}
  <div class="scan-idle">
    <h3>{app.error || 'Ready to scan'}</h3>
    <button class="btn pri" onclick={() => scan()}>Scan</button>
  </div>
{:else}
  <div class="stage" class:done={finished}>
    <div class="radar-wrap">
      <div class="radar">
        <svg viewBox="0 0 420 420">
          {#each rings as r, i (r.key)}
            <circle class="ring" class:live={!r.done} class:fin={r.done} cx={C} cy={C} r={R0 + i * STEP} />
          {/each}
        </svg>
        <div class="sweep"></div>
        {#each dots as d, k (k)}
          <i class="dot {d.risk}" class:big={d.big} style:left="{d.x}px" style:top="{d.y}px" style:animation-delay="{d.delay}ms"></i>
        {/each}
        <div class="core">
          <div class="lbl">{finished ? 'Found in total' : 'Found so far'}</div>
          <div class="num">{gb(counter.current)}<small>GB</small></div>
          <div class="sub">{app.files.toLocaleString()} files</div>
        </div>
      </div>
      <div class="ticker">
        {#if finished}Done in {secs.toFixed(1)} s · {app.files.toLocaleString()} files checked
        {:else if app.path}<b>scanning</b> {short(app.path)}{/if}
      </div>
    </div>
    <div class="areas">
      <div class="ahead"><h3>Areas</h3><span class="count"><b>{doneCount}</b> of {rings.length}</span></div>
      <div class="alist">
        {#each rings as r (r.key)}
          <div class="a" class:live={!r.done} class:fin={r.done} title={r.done ? tip(r) : ''}>
            <div class="r1">
              <Icon name={r.icon} />
              <span class="nm">{r.label}</span>
              {#if r.done}<span class="sz">{gb(r.size)} GB</span>
              {:else}<span class="loader"><i></i><i></i><i></i></span>{/if}
            </div>
            <div class="rbar">
              <i class="s" style:width={r.done ? w(r.safe, r.size) : '0%'}></i>
              <i class="v" style:width={r.done ? w(r.review, r.size) : '0%'}></i>
              <i class="c" style:width={r.done ? w(r.careful, r.size) : '0%'}></i>
            </div>
          </div>
        {/each}
      </div>
      <div class="atotal">
        <div class="r1"><span>{finished ? 'Found in total' : 'Found so far'}</span><b>{gb(found)} GB</b></div>
        <div class="rbar">
          <i class="s" style:width={w(totals.safe, found)}></i>
          <i class="v" style:width={w(totals.review, found)}></i>
          <i class="c" style:width={w(totals.careful, found)}></i>
        </div>
        <div class="tl">
          <span>Safe<b>{gb(totals.safe)} GB</b></span>
          <span>Needs a look<b>{gb(totals.review)} GB</b></span>
          <span>Careful<b>{gb(totals.careful)} GB</b></span>
        </div>
      </div>
    </div>
  </div>
  <div class="bar">
    <div class="legend">
      <span><em style:background="var(--safe)"></em>Safe</span>
      <span><em style:background="var(--review)"></em>Needs a look</span>
      <span><em style:background="var(--careful)"></em>Careful</span>
    </div>
    {#if finished}<div class="r"><button class="btn pri reveal-btn" onclick={() => (app.reveal = false)}>See results</button></div>{/if}
  </div>
{/if}
