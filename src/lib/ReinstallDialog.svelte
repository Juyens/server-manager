<script lang="ts">
  import { LoaderCircle } from "@lucide/svelte";
  import { onMount } from "svelte";

  import Modal from "./Modal.svelte";
  import { api, type Platform, type ServerInfo } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { failure, KINDS, last, PLATFORMS, STEPS, takesPlugins } from "./words";

  // A server in a network can only become one that lets the proxy in by itself.
  let { info, linked }: { info: ServerInfo; linked: boolean } = $props();

  // svelte-ignore state_referenced_locally
  const kinds = KINDS.filter(([k]) => !linked || takesPlugins(k));
  const name = last(store.path ?? "");

  // svelte-ignore state_referenced_locally
  let platform = $state<Platform>(info.platform);
  let versions = $state.raw<string[]>([]);
  let minecraft = $state("");
  let keepWorld = $state(true);
  let typed = $state("");
  let busy = $state(false);
  let error = $state("");

  // Plugins carry over between Paper and its forks; mods are made for one version.
  const swap = $derived(takesPlugins(info.platform) && takesPlugins(platform));
  const ready = $derived(minecraft !== "" && typed.trim() === name);

  async function load(kind: Platform) {
    versions = [];
    minecraft = "";

    try {
      const found = await api.versions(kind);
      if (kind !== platform) return;
      versions = found;
      minecraft = found.includes(info.minecraft) && kind === info.platform ? info.minecraft : (found[0] ?? "");
    } catch (e) {
      error = failure(e);
    }
  }

  async function go(e: SubmitEvent) {
    e.preventDefault();
    const path = store.path;
    if (!ready || !path) return;
    busy = true;
    error = "";
    store.making = null;

    try {
      const settings = await api.reinstallServer(path, { platform, minecraft, keep_world: keepWorld }, typed.trim());
      store.dialog = null;
      await store.settled(settings, "mods");
      store.say(t("{n} reinstalado. Lo anterior está en la Papelera.", { n: name }));
    } catch (err) {
      error = failure(err);
    } finally {
      busy = false;
      store.making = null;
    }
  }

  onMount(() => void load(platform));
</script>

<Modal label={t("Reinstalar {n}", { n: name })} locked={busy}>
  <form onsubmit={go}>
    <h2>{t("Reinstalar {n}", { n: name })}</h2>
    <fieldset disabled={busy}>
      <div class="field">
        <label for="kind">{t("Tipo")}</label>
        <select id="kind" bind:value={platform} onchange={() => load(platform)}>
          {#each kinds as [kind, hint] (kind)}<option value={kind}>{PLATFORMS[kind]} ({t(hint)})</option>{/each}
        </select>
      </div>
      <div class="field">
        <label for="version">{t("Versión")}</label>
        <select id="version" bind:value={minecraft} disabled={versions.length === 0}>
          {#each versions as v (v)}<option value={v}>{v}</option>{/each}
          {#if versions.length === 0}<option value="">{t("Buscando…")}</option>{/if}
        </select>
      </div>
      <div class="field">
        <label for="keep">{t("Conservar el mundo")}</label>
        <input id="keep" class="switch" type="checkbox" role="switch" bind:checked={keepWorld} />
      </div>
      <p class="soft">
        {t(
          swap
            ? "Se quedan los plugins, sus configs y server.properties."
            : "Se quedan server.properties, los operadores y la lista blanca. Los mods o plugins y sus configs no.",
        )}
        {t(keepWorld ? "Lo demás va a la Papelera." : "Lo demás, con el mundo, va a la Papelera.")}
      </p>
      <label for="typed">{t("Escribe")} <strong class="mono selectable">{name}</strong> {t("para confirmar")}</label>
      <input id="typed" class="mono" bind:value={typed} autocomplete="off" spellcheck="false" />
    </fieldset>
    {#if busy}
      <div class="row status" role="status">
        <span class="spin"><LoaderCircle size={18} aria-hidden="true" /></span>
        <span class="grow">{store.making ? `${t(STEPS[store.making.step] ?? store.making.step)}: ${store.making.name}` : t("Preparando…")}</span>
        <button type="button" class="quiet" onclick={() => api.cancel()}>{t("Cancelar")}</button>
      </div>
    {:else}
      {#if error}<p class="bad selectable" role="alert">{error}</p>{/if}
      <div class="row end">
        <button type="button" onclick={() => (store.dialog = null)}>{t("Cancelar")}</button>
        <button class="stop" disabled={!ready}>{t("Reinstalar")}</button>
      </div>
    {/if}
  </form>
</Modal>

<style>
  fieldset { border: 0; margin: 12px 0 0; padding: 0; min-width: 0; }
  fieldset > p { padding: 10px 0 14px; }
  label[for="typed"] { display: block; padding-bottom: 6px; }
  #typed { width: 100%; }
  .end { justify-content: flex-end; margin-top: 20px; }
  .status { margin-top: 20px; min-height: 36px; }
  .bad { padding-top: 10px; overflow-wrap: anywhere; }
  button:disabled { opacity: 0.55; cursor: default; }
  .spin { display: flex; animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(1turn); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation-duration: 3s; } }
</style>
