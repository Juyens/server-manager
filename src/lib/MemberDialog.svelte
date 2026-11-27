<script lang="ts">
  import { Copy, LoaderCircle, X } from "@lucide/svelte";
  import { onMount } from "svelte";

  import Modal from "./Modal.svelte";
  import { api, type Join, type Platform } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { failure, last, PLATFORMS } from "./words";

  type Way = "new" | "existing" | "remote";

  const WAYS: [Way, string][] = [
    ["new", "Nuevo"],
    ["existing", "De una carpeta"],
    ["remote", "En otra PC"],
  ];
  // A new Fabric server would still lack the FabricProxy-Lite mod to be let in.
  const KINDS: Platform[] = ["paper", "purpur", "folia"];
  const NAME = /^[A-Za-z0-9_-]{1,32}$/;
  const ADDRESS = /^[^\s:]+:\d{1,5}$/;

  let way = $state<Way>("new");
  let name = $state("");
  let platform = $state<Platform>("paper");
  let versions = $state.raw<string[]>([]);
  let minecraft = $state("");
  let port = $state(25566);
  let eula = $state(false);
  let folder = $state("");
  let address = $state("");
  let busy = $state(false);
  let error = $state("");

  const taken = $derived(store.net?.members.some((m) => m.name === name) ?? false);
  const ready = $derived(
    NAME.test(name) &&
      !taken &&
      (way === "new" ? minecraft !== "" && eula && port > 0 && port < 65536 : way === "existing" ? folder !== "" : ADDRESS.test(address.trim())),
  );

  async function load(kind: Platform) {
    versions = [];
    minecraft = "";

    try {
      const found = await api.versions(kind);
      if (kind !== platform) return;
      versions = found;
      minecraft = found[0] ?? "";
    } catch (e) {
      error = failure(e);
    }
  }

  async function pick() {
    folder = (await api.pickFolder()) ?? folder;
    if (folder && !name) name = last(folder).replace(/[^A-Za-z0-9_-]/g, "");
  }

  async function go(e: SubmitEvent) {
    e.preventDefault();
    if (!ready) return;
    const how: Join =
      way === "new" ? { kind: "new", platform, minecraft, port, eula } : way === "existing" ? { kind: "existing", path: folder } : { kind: "remote", address: address.trim() };
    busy = true;
    error = "";
    store.making = null;

    try {
      store.net = await api.networkAdd(store.path!, name, how);
      await store.refreshLibrary();
      store.dialog = null;
      store.say(t("{n} está en la network.", { n: name }));
    } catch (err) {
      error = failure(err);
    } finally {
      busy = false;
      store.making = null;
    }
  }

  onMount(() => {
    void load("paper");
    const bind = Number(store.net?.network.bind.split(":").at(-1)) || 25565;
    void api.freePort(bind + 1).then((p) => (port = p));
  });
</script>

<Modal label={t("Agregar servidor a la network")} locked={busy}>
  <form onsubmit={go}>
    <header class="row">
      <h2 class="grow">{t("Agregar servidor")}</h2>
      {#if !busy}<button type="button" class="icon quiet" aria-label={t("Cerrar")} title={t("Cerrar")} onclick={() => (store.dialog = null)}><X size={16} aria-hidden="true" /></button>{/if}
    </header>
    <div class="tabs" role="radiogroup" aria-label={t("De dónde")}>
      {#each WAYS as [value, label] (value)}
        <button type="button" role="radio" aria-checked={way === value} class:on={way === value} disabled={busy} onclick={() => (way = value)}>{t(label)}</button>
      {/each}
    </div>
    <fieldset disabled={busy}>
      {#if way === "existing"}
        <div class="field">
          <span><span class="label">{t("Carpeta")}</span><span class="soft mono">{folder || t("Ninguna")}</span></span>
          <button type="button" onclick={pick}>{t("Elegir carpeta")}</button>
        </div>
      {/if}
      <div class="field">
        <label for="member">{t("Nombre en la network")}</label>
        <input id="member" bind:value={name} spellcheck="false" autocomplete="off" />
      </div>
      {#if way === "new"}
        <div class="field">
          <label for="kind">{t("Tipo")}</label>
          <select id="kind" bind:value={platform} onchange={() => load(platform)}>
            {#each KINDS as kind (kind)}<option value={kind}>{PLATFORMS[kind]}</option>{/each}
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
          <label for="port">{t("Puerto")}</label>
          <input id="port" type="number" min="1" max="65535" bind:value={port} />
        </div>
        <label class="eula">
          <input type="checkbox" bind:checked={eula} />
          <span>{t("Acepto el EULA de Minecraft")} <span class="soft">(aka.ms/MinecraftEULA)</span></span>
        </label>
      {:else if way === "remote"}
        <div class="field">
          <label for="address">{t("Dirección")} <span class="soft">({t("IP:puerto")})</span></label>
          <input id="address" class="mono" bind:value={address} placeholder="192.168.1.20:25566" spellcheck="false" autocomplete="off" />
        </div>
        <div class="field">
          <span><span class="label">{t("Código")}</span><span class="soft">{t("Pégalo en esa PC, en Network.")}</span></span>
          <span class="row">
            <code class="mono selectable">{store.net?.network.code}</code>
            <button type="button" class="icon quiet" aria-label={t("Copiar código")} title={t("Copiar")} onclick={() => navigator.clipboard.writeText(store.net?.network.code ?? "")}><Copy size={16} aria-hidden="true" /></button>
          </span>
        </div>
      {/if}
    </fieldset>
    {#if busy}
      <div class="row status" role="status">
        <span class="spin"><LoaderCircle size={18} aria-hidden="true" /></span>
        <span class="grow">{t(store.making ? "Creando el servidor" : "Agregando")}</span>
        {#if way === "new"}<button type="button" class="quiet" onclick={() => api.cancel()}>{t("Cancelar")}</button>{/if}
      </div>
    {:else}
      {#if error || taken}<p class="bad selectable" role="alert">{error || t("Ya hay un servidor con ese nombre.")}</p>{/if}
      <div class="row end">
        <button type="button" onclick={() => (store.dialog = null)}>{t("Ahora no")}</button>
        <button class="primary" disabled={!ready}>{t("Agregar")}</button>
      </div>
    {/if}
  </form>
</Modal>

<style>
  .tabs { display: flex; gap: 4px; margin-top: 12px; padding: 3px; background: var(--field); border: 1px solid var(--line); border-radius: 8px; }
  .tabs button { flex: 1; border: 0; background: transparent; min-height: 30px; color: var(--soft); }
  .tabs button.on { background: var(--selected); color: var(--text); }
  fieldset { border: 0; margin: 10px 0 0; padding: 0; min-width: 0; }
  .label { display: block; }
  code { letter-spacing: 0.04em; }
  .eula { display: flex; gap: 10px; align-items: center; padding: 14px 0 4px; border-top: 1px solid var(--line); }
  .eula input { width: 18px; height: 18px; margin: 0; accent-color: var(--accent); }
  .end { justify-content: flex-end; margin-top: 16px; }
  .status { margin-top: 16px; min-height: 36px; }
  p { padding-top: 10px; overflow-wrap: anywhere; }
  button:disabled { opacity: 0.55; cursor: default; }
  .spin { display: flex; animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(1turn); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation-duration: 3s; } }
</style>
