<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import { tilde } from './format';
  import { startup, type StartupEntry } from './startupState.svelte';

  let error = $state('');
  let working = $state<string | null>(null);

  async function load() {
    error = '';
    try {
      startup.items = await invoke<StartupEntry[]>('startup_list');
    } catch (e) {
      error = String(e);
    }
  }

  async function flip(e: StartupEntry) {
    if (working) return;
    working = e.id;
    error = '';
    try {
      await invoke('startup_set', { id: e.id, on: !e.on });
      e.on = !e.on;
    } catch (err) {
      error = `${e.name}: ${err}`;
    } finally {
      working = null;
    }
  }

  onMount(load);
  const on = $derived((startup.items ?? []).filter((e) => e.on).length);
  const hue = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
</script>

<div class="top" data-tauri-drag-region>
  <h2><span class="crumb">Apps /</span> Startup</h2>
  <div class="r">{#if startup.items}{startup.items.length} apps · {on} start with your computer{/if}</div>
</div>
<div class="list startup-list">
  <div class="st-note"><Icon name="info" />These apps start when you log in. Turning one off only stops that: the app stays installed, and you can turn it on again.</div>
  {#if error}<div class="notice"><Icon name="alert" /><span>{error}</span></div>{/if}
  {#if !startup.items}
    <div class="map-wait"><div class="loader"><i></i><i></i><i></i></div></div>
  {:else if !startup.items.length}
    <div class="map-wait"><h4>Nothing starts with your computer</h4><p>Apps you set to start at login show up here.</p></div>
  {:else}
    <div class="thead"><div></div><div>App</div><div>Kind</div><div class="rt">On</div></div>
    {#each startup.items as e (e.id)}
      <div class="tr" class:off={!e.on}>
        <span class="appic" style:background={e.on ? `hsl(${hue(e.name)} 38% 34%)` : 'var(--hover)'}>{e.name.slice(0, 1).toUpperCase()}</span>
        <div><div class="nm">{e.name}</div><div class="pth">{tilde(e.detail)}</div></div>
        <span class="tag">{e.kind}{#if e.admin} · admin{/if}</span>
        <button class="tog" class:on={e.on} role="switch" aria-checked={e.on} aria-label="Start {e.name} at login" disabled={working !== null} onclick={() => flip(e)}></button>
      </div>
    {/each}
  {/if}
</div>
