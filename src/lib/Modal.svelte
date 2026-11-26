<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  import { store } from "./state.svelte";

  // Locked while it waits on something that would go on without it.
  let { label, top = false, locked = false, children }: { label: string; top?: boolean; locked?: boolean; children: Snippet } = $props();
  let dialog: HTMLDialogElement;

  onMount(() => dialog.showModal());

  // Escape closes on its own; a click on the backdrop should too.
  function outside(e: MouseEvent) {
    if (e.target !== dialog || locked) return;
    const r = dialog.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) dialog.close();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} class:top aria-label={label} onclick={outside} oncancel={(e) => locked && e.preventDefault()} onclose={() => (store.dialog = null)}>
  {@render children()}
</dialog>

<style>
  dialog { color: var(--text); background: var(--pop); border: 1px solid var(--line-strong); border-radius: 11px; padding: 18px; width: min(540px, calc(100vw - 32px)); box-shadow: 0 16px 40px rgb(0 0 0 / 0.4); }
  dialog::backdrop { background: rgb(0 0 0 / 0.5); }
  .top { margin-top: 12vh; }
</style>
