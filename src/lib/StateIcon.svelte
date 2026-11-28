<script lang="ts">
  import Icon from './Icon.svelte';
  let { state }: { state: 'queued' | 'work' | 'ok' | 'fail' } = $props();
</script>

<span class="st st-{state}">
  {#if state === 'queued'}<i class="q"></i>
  {:else if state === 'work'}<i class="spin"></i>
  {:else if state === 'ok'}<Icon name="check" class="ic draw" />
  {:else}<Icon name="alert" />{/if}
</span>
