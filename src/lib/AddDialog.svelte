<script lang="ts">
  import { X } from "@lucide/svelte";
  import { onMount } from "svelte";

  import Modal from "./Modal.svelte";
  import Pic from "./Pic.svelte";
  import { api, type Hit } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { describe, failure, side } from "./words";

  const title = t(store.plugins ? "Agregar plugin" : "Agregar mod");
  const where = t(store.plugins ? "Nombre o enlace de Hangar o Modrinth" : "Nombre o enlace de Modrinth");

  const PAUSE = 300;

  let text = $state(store.addQuery);
  let hits = $state.raw<Hit[]>([]);
  let message = $state("");
  let asked = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let input: HTMLInputElement;

  async function search() {
    const mine = ++asked;

    try {
      const found = await api.search(text);
      if (mine !== asked) return;
      hits = found;
      message = found.length > 0 ? "" : t("No hay nada así para {server}.", { server: describe(store.pack?.info ?? null) });
    } catch (e) {
      if (mine !== asked) return;
      hits = [];
      message = failure(e);
    }
  }

  function later() {
    clearTimeout(timer);
    timer = setTimeout(() => void search(), PAUSE);
  }

  function first(e: KeyboardEvent) {
    const hit = hits.find((h) => !store.installed(h.project));
    if (e.key === "Enter" && hit) store.add(hit);
  }

  onMount(() => {
    input.focus();
    void search();

    return () => clearTimeout(timer);
  });
</script>

<Modal label={title} top>
  <header class="row">
    <h2 class="grow">{title}</h2>
    <button class="icon quiet" aria-label={t("Cerrar")} title={t("Cerrar")} onclick={() => (store.dialog = null)}><X size={16} aria-hidden="true" /></button>
  </header>
  <input bind:this={input} bind:value={text} oninput={later} onkeydown={first} aria-label={where} placeholder={where} autocomplete="off" spellcheck="false" />
  <div class="hits">
    {#each hits as h (h.project)}
      {@const has = store.installed(h.project)}
      <button disabled={has} onclick={() => store.add(h)}>
        <Pic src={h.icon} size={28} />
        <span class="grow">{h.title}</span>
        <span class="soft">{has ? t("Ya está") : store.plugins ? (h.project.startsWith("hangar:") ? "Hangar" : "Modrinth") : side(store.addSide ?? h.side)}</span>
      </button>
    {/each}
    {#if message}<p class="soft" role="status">{message}</p>{/if}
  </div>
</Modal>

<style>
  input { width: 100%; min-height: 40px; margin-top: 12px; }
  .hits { display: grid; gap: 2px; margin-top: 8px; min-height: 120px; max-height: 46vh; overflow-y: auto; align-content: start; }
  .hits button { justify-content: flex-start; border: 0; background: transparent; min-height: 44px; gap: 11px; text-align: left; white-space: normal; }
  .hits button:hover:not(:disabled) { background: var(--hover); }
  .hits button:disabled { color: var(--soft); cursor: default; }
  p { padding: 12px 4px; }
</style>
