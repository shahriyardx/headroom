<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { skipAccess } from './store.svelte';
</script>

<div class="scan-idle access">
  <h3>Allow access once</h3>
  <p>Headroom reads your folders to find what is safe to clean. Without Full Disk Access, macOS asks again for every folder.</p>
  <ol>
    <li>Open Settings below</li>
    <li>Turn on <b>Headroom</b> (press + to add it if it is missing)</li>
    <li>Come back: the scan starts by itself</li>
  </ol>
  <div class="acts">
    <button class="btn pri" onclick={() => invoke('open_full_disk_access')}>Open Settings</button>
    <button class="btn quiet" onclick={skipAccess}>Scan anyway</button>
  </div>
</div>
