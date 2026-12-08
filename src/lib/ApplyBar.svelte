<script lang="ts">
  import { Check, LoaderCircle, TriangleAlert } from "@lucide/svelte";

  import { api } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { explain, plural } from "./words";

  const STEPS: Record<string, string> = {
    download: "Descargando",
    copy: "Aplicando",
  };

  // Once there are changes to try, how the last start went is old news.
  const cause = $derived(store.status.phase === "crashed" && store.count === 0 ? store.status.cause : null);
  const needed = $derived(cause?.kind === "needs" ? cause.needs : null);
  const dependent = $derived(cause?.kind === "needs" ? store.mods.find((m) => m.id === cause.id) : undefined);
  const newer = $derived(needed && needed in store.online.updates && !(needed in store.pending) ? needed : null);

  async function withUpdate(id: string) {
    const m = store.mods.find((x) => x.id === id);
    if (!m) return;
    store.update(m);
    await store.apply();
  }
</script>

{#if store.updating}
  <div class="bar" role="status">
    <span class="spin"><LoaderCircle size={18} aria-hidden="true" /></span>
    <span class="grow">{t("Actualizando la app a la versión {v}", { v: store.newer?.version ?? "" })}</span>
  </div>
{:else if store.step !== null}
  <div class="bar" role="status">
    <span class="spin"><LoaderCircle size={18} aria-hidden="true" /></span>
    <span class="grow">{t(STEPS[store.step] ?? "")}</span>
    {#if store.step !== "copy"}<button class="quiet" onclick={() => api.cancel()}>{t("Cancelar")}</button>{/if}
  </div>
{:else if cause}
  <div class="bar failed" role="alert">
    <TriangleAlert size={18} aria-hidden="true" />
    <span class="grow selectable"><strong>{t("El servidor no arrancó.")}</strong> {explain(cause, store.nameOf)}</span>
    {#if cause.kind === "eula"}
      <button class="primary" onclick={() => store.acceptEula()}>{t("Acepto el EULA")}</button>
    {:else if newer}
      <button class="primary" onclick={() => withUpdate(newer)}>{t("Actualizar {n}", { n: store.nameOf(newer) })}</button>
    {:else if needed && !store.mods.some((m) => m.id === needed)}
      <button class="primary" onclick={() => store.findOnModrinth(needed, dependent?.side)}>{t("Agregar {n}", { n: needed })}</button>
    {/if}
  </div>
{:else if store.count > 0}
  <div class="bar">
    <strong class="grow">{plural(store.count, "cambio sin aplicar", "cambios sin aplicar")}</strong>
    <button class="quiet" onclick={() => store.dropAll()}>{t("Descartar")}</button>
    <button class="primary" onclick={() => store.apply()}>
      <Check size={16} aria-hidden="true" />{t(store.live ? "Apagar y aplicar" : "Aplicar")}
    </button>
  </div>
{/if}

<style>
  .bar { grid-column: 2; display: flex; gap: 10px; align-items: center; flex-wrap: wrap; min-height: 52px; padding: 9px 20px; background: var(--bar); border-top: 1px solid var(--line-strong); }
  .failed { background: var(--bad-bg); color: var(--bad-text); }
  .failed button:not(.primary) { background: transparent; border-color: currentColor; }
  .grow { overflow-wrap: anywhere; }
  .spin { display: flex; animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(1turn); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation-duration: 3s; } }
</style>
