<script lang="ts">
  import Modal from "./Modal.svelte";
  import { t } from "./i18n.svelte";
  import { store } from "./state.svelte";

  // For what cannot be taken back: the server's name has to be typed out.
  let { title, text, name, yes, onyes }: { title: string; text: string; name: string; yes: string; onyes: (typed: string) => void } = $props();

  let typed = $state("");
  const ready = $derived(typed.trim() === name);

  function go(e: SubmitEvent) {
    e.preventDefault();
    if (ready) onyes(typed.trim());
  }
</script>

<Modal label={title}>
  <form onsubmit={go}>
    <h2>{title}</h2>
    <p class="soft">{text}</p>
    <label for="typed">{t("Escribe")} <strong class="mono selectable">{name}</strong> {t("para confirmar")}</label>
    <input id="typed" class="mono" bind:value={typed} autocomplete="off" spellcheck="false" />
    <div class="row">
      <button type="button" onclick={() => (store.dialog = null)}>{t("Cancelar")}</button>
      <button class="stop" disabled={!ready}>{yes}</button>
    </div>
  </form>
</Modal>

<style>
  p { padding: 6px 0 14px; }
  label { display: block; padding-bottom: 6px; }
  input { width: 100%; }
  .row { justify-content: flex-end; flex-wrap: wrap; margin-top: 20px; }
  button:disabled { opacity: 0.5; cursor: default; }
</style>
