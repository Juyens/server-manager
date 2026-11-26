<script lang="ts">
  import { Package } from "@lucide/svelte";

  let { src, size = 24 }: { src?: string | null; size?: number } = $props();
  let broken = $state(false);
</script>

{#if src && !broken}
  <img src={src} alt="" style:width="{size}px" style:height="{size}px" onerror={() => (broken = true)} />
{:else}
  <span style:width="{size}px" style:height="{size}px"><Package size={Math.round(size * 0.65)} strokeWidth={1.75} aria-hidden="true" /></span>
{/if}

<style>
  img, span { flex: none; border-radius: 18%; object-fit: contain; }
  span { display: inline-grid; place-items: center; background: var(--hover); color: var(--soft); }
</style>
