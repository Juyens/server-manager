<script lang="ts">
  import Modal from "./Modal.svelte";
  import { store } from "./state.svelte";

  let { title, text, no, yes, onyes }: { title: string; text: string; no: string; yes: string; onyes: () => void } = $props();
</script>

<Modal label={title}>
  <h2>{title}</h2>
  <p class="soft">{text}</p>
  <div class="row">
    <button onclick={() => (store.dialog = null)}>{no}</button>
    {#if yes}<button class="stop" onclick={onyes}>{yes}</button>{/if}
  </div>
</Modal>

<style>
  p { padding-top: 6px; }
  .row { justify-content: flex-end; flex-wrap: wrap; margin-top: 20px; }
</style>
