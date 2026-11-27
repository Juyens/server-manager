<script lang="ts">
  import { LoaderCircle, X } from "@lucide/svelte";
  import { onMount } from "svelte";

  import Modal from "./Modal.svelte";
  import { api, type Platform } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { failure, PLATFORMS } from "./words";

  let { network }: { network: boolean } = $props();

  const KINDS: [Platform, string][] = [
    ["paper", "plugins"],
    ["purpur", "plugins"],
    ["folia", "plugins, muchos núcleos"],
    ["fabric", "mods"],
    ["neo_forge", "mods"],
    ["forge", "mods"],
  ];
  const STEPS: Record<string, string> = {
    download: "Descargando",
    install: "Instalando",
    first_start: "Arrancando una vez para crear sus archivos",
  };
  const NAME = /^[A-Za-z0-9_-]{1,32}$/;

  // svelte-ignore state_referenced_locally
  const title = t(network ? "Nueva network" : "Nuevo servidor");
  let platform = $state<Platform>("paper");
  let versions = $state.raw<string[]>([]);
  let minecraft = $state("");
  // svelte-ignore state_referenced_locally
  let name = $state(network ? "network" : "survival");
  let parent = $state(around());
  let port = $state(25565);
  let servers = $state("lobby, survival");
  let online = $state(true);
  let eula = $state(false);
  let busy = $state(false);
  let error = $state("");

  const names = $derived(servers.split(/[\s,]+/).filter(Boolean));
  const wrong = $derived(
    !NAME.test(name)
      ? t("El nombre solo puede tener letras, números, - y _.")
      : network && (names.length === 0 || !names.every((n) => NAME.test(n)) || new Set(names).size !== names.length)
        ? t("Los servidores necesitan nombres distintos, con letras, números, - y _.")
        : "",
  );
  const ready = $derived(!wrong && parent !== "" && minecraft !== "" && eula && port > 0 && port < 65536);

  /** Next to the servers the app already knows, which is where people keep them. */
  function around() {
    const known = store.path ?? store.library[0]?.path;
    if (!known) return "";
    const up = known.replace(/[\\/][^\\/]+[\\/]?$/, "");

    // A server in a network sits one folder deeper.
    return store.library.find((i) => i.path === known)?.proxy || known.endsWith("proxy") ? up.replace(/[\\/][^\\/]+$/, "") : up;
  }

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
    parent = (await api.pickFolder()) ?? parent;
  }

  async function go(e: SubmitEvent) {
    e.preventDefault();
    if (!ready) return;
    busy = true;
    error = "";
    store.making = null;

    try {
      const settings = network
        ? await api.createNetwork({ parent, name, minecraft, port, servers: names, online_mode: online, eula })
        : await api.createServer({ platform, minecraft, folder: `${parent}\\${name}`, port, online_mode: online, eula });
      // Closing takes this dialog away, and its props with it.
      const made = network;
      store.dialog = null;
      await store.settled(settings, made ? "network" : "mods");
      store.say(t(made ? "Network creada." : "Servidor creado."));
    } catch (err) {
      error = failure(err);
    } finally {
      busy = false;
      store.making = null;
    }
  }

  onMount(() => {
    void load("paper");
    void api.freePort(25565).then((p) => (port = p));
  });
</script>

<Modal label={title} locked={busy}>
  <form onsubmit={go}>
    <header class="row">
      <h2 class="grow">{title}</h2>
      {#if !busy}<button type="button" class="icon quiet" aria-label={t("Cerrar")} title={t("Cerrar")} onclick={() => (store.dialog = null)}><X size={16} aria-hidden="true" /></button>{/if}
    </header>
    <fieldset disabled={busy}>
      {#if !network}
        <div class="field">
          <label for="kind">{t("Tipo")}</label>
          <select id="kind" bind:value={platform} onchange={() => load(platform)}>
            {#each KINDS as [kind, hint] (kind)}<option value={kind}>{PLATFORMS[kind]} ({t(hint)})</option>{/each}
          </select>
        </div>
      {/if}
      <div class="field">
        <label for="version">{t(network ? "Versión de los servidores" : "Versión")}</label>
        <select id="version" bind:value={minecraft} disabled={versions.length === 0}>
          {#each versions as v (v)}<option value={v}>{v}</option>{/each}
          {#if versions.length === 0}<option value="">{t("Buscando…")}</option>{/if}
        </select>
      </div>
      <div class="field">
        <label for="name">{t("Nombre")}</label>
        <input id="name" bind:value={name} spellcheck="false" autocomplete="off" />
      </div>
      <div class="field">
        <span><span class="label">{t("Dentro de")}</span><span class="soft mono">{parent || t("Elige una carpeta")}</span></span>
        <button type="button" onclick={pick}>{t("Elegir carpeta")}</button>
      </div>
      {#if network}
        <div class="field">
          <label for="servers">{t("Servidores")} <span class="soft">({t("separados por coma")})</span></label>
          <input id="servers" bind:value={servers} spellcheck="false" autocomplete="off" />
        </div>
      {/if}
      <div class="field">
        <label for="port">{t(network ? "Puerto para entrar" : "Puerto")}</label>
        <input id="port" type="number" min="1" max="65535" bind:value={port} />
      </div>
      <div class="field">
        <label for="online">{t("Solo cuentas premium")}</label>
        <input id="online" class="switch" type="checkbox" role="switch" bind:checked={online} />
      </div>
      <label class="eula">
        <input type="checkbox" bind:checked={eula} />
        <span>{t("Acepto el EULA de Minecraft")} <span class="soft">(aka.ms/MinecraftEULA)</span></span>
      </label>
    </fieldset>
    {#if busy}
      <div class="row status" role="status">
        <span class="spin"><LoaderCircle size={18} aria-hidden="true" /></span>
        <span class="grow">{store.making ? `${t(STEPS[store.making.step] ?? store.making.step)}: ${store.making.name}` : t("Empezando")}</span>
        <button type="button" class="quiet" onclick={() => api.cancel()}>{t("Cancelar")}</button>
      </div>
    {:else}
      {#if error || (wrong && name)}<p class="bad selectable" role="alert">{error || wrong}</p>{/if}
      <div class="row end">
        <button type="button" onclick={() => (store.dialog = null)}>{t("Ahora no")}</button>
        <button class="primary" disabled={!ready}>{t("Crear")}</button>
      </div>
    {/if}
  </form>
</Modal>

<style>
  fieldset { border: 0; margin: 12px 0 0; padding: 0; min-width: 0; }
  .label { display: block; }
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
