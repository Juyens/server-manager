<script lang="ts">
  import { FlaskConical, LoaderCircle, TriangleAlert } from "@lucide/svelte";

  import { api } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { explain, plural } from "./words";

  const STEPS: Record<string, string> = {
    download: "Descargando",
    trial: "Probando en una copia de tu servidor",
    copy: "Aplicando",
  };

  // Once there are changes to try, how the last start went is old news.
  const crashed = $derived(store.status.phase === "crashed" && store.count === 0 ? store.status.cause : null);
  const cause = $derived(store.failed ?? crashed);
  const needed = $derived(cause?.kind === "needs" ? cause.needs : null);
  const dependent = $derived(cause?.kind === "needs" ? store.mods.find((m) => m.id === cause.id) : undefined);
  // The change to blame: the mod that failed, or the one it misses.
  const culprit = $derived([cause && "id" in cause ? cause.id : null, needed].find((id) => id !== null && id in store.pending) ?? null);
  const newer = $derived(needed && needed in store.online.updates && !(needed in store.pending) ? needed : null);

  async function without(id: string) {
    store.drop(id);
    if (store.count > 0) await store.apply();
  }

  async function withUpdate(id: string) {
    const m = store.mods.find((x) => x.id === id);
    if (!m) return;
    store.update(m);
    await store.apply();
  }
</script>

{#if store.step !== null}
  <div class="bar" role="status">
    <span class="spin"><LoaderCircle size={18} aria-hidden="true" /></span>
    <span class="grow">{t(STEPS[store.step] ?? "")}</span>
    {#if store.step !== "copy"}<button class="quiet" onclick={() => api.cancel()}>{t("Cancelar")}</button>{/if}
  </div>
{:else if cause}
  <div class="bar failed" role="alert">
    <TriangleAlert size={18} aria-hidden="true" />
    <span class="grow selectable"><strong>{t(store.failed ? "La copia no arrancó, tu servidor sigue igual." : "El servidor no arrancó.")}</strong> {explain(cause, store.nameOf)}</span>
    {#if culprit}<button onclick={() => without(culprit)}>{t("Dejar fuera {n}", { n: store.nameOf(culprit) })}</button>{/if}
    {#if cause.kind === "eula"}
      <button class="primary" onclick={() => store.acceptEula()}>{t("Acepto el EULA")}</button>
    {:else if newer}
      <button class="primary" onclick={() => withUpdate(newer)}>{t("Actualizar {n}", { n: store.nameOf(newer) })}</button>
    {:else if needed && !store.mods.some((m) => m.id === needed)}
      <button class="primary" onclick={() => store.findOnModrinth(needed, dependent?.side)}>{t("Agregar {n}", { n: needed })}</button>
    {/if}
    {#if store.failed && !culprit}<button onclick={() => (store.failed = null)}>{t("Entendido")}</button>{/if}
  </div>
{:else if store.count > 0}
  <div class="bar">
    <strong class="grow">{plural(store.count, "cambio sin aplicar", "cambios sin aplicar")}</strong>
    <button class="quiet" onclick={() => store.dropAll()}>{t("Descartar")}</button>
    <button class="primary" onclick={() => store.apply()}>
      <FlaskConical size={16} aria-hidden="true" />{t(store.live ? "Apagar, probar y aplicar" : "Probar y aplicar")}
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
