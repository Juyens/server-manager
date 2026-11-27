<script lang="ts">
  import { Copy, Plus, RefreshCw, Star, Trash2 } from "@lucide/svelte";

  import Phase from "./Phase.svelte";
  import { api, type Phase as State } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { failure, last } from "./words";

  const net = $derived(store.net);
  const port = $derived(Number(net?.network.bind.split(":").at(-1)) || 25565);
  const live = (path: string | null, phase: State) => (path ? (store.statuses[path]?.phase ?? phase) : phase);
  const home = $derived(store.item?.proxy ?? null);

  let code = $state("");
  let premium = $state(true);
  let renewing = $state(false);

  async function copy(text: string) {
    await navigator.clipboard.writeText(text);
    store.say(t("Código copiado."));
  }

  async function bind(e: Event & { currentTarget: HTMLInputElement }) {
    const next = Number(e.currentTarget.value);
    if (next > 0 && next < 65536 && next !== port) await store.network((p) => api.networkBind(p, next));
  }

  async function move(name: string, e: Event & { currentTarget: HTMLInputElement }) {
    const next = Number(e.currentTarget.value);
    if (next > 0 && next < 65536) await store.network((p) => api.networkPort(p, name, next));
  }

  async function first(name: string) {
    if (!net) return;
    await store.network((p) => api.networkOrder(p, [name, ...net.network.order.filter((n) => n !== name)]));
  }

  async function remove(name: string, path: string | null) {
    const fabric = store.library.find((i) => i.path === path)?.info?.platform === "fabric";

    if (await store.network((p) => api.networkRemove(p, name))) {
      store.say(
        !path
          ? t("{n} salió de la network.", { n: name })
          : fabric
            ? t("{n} salió de la network. Para entrar directo, quítale FabricProxy-Lite.", { n: name })
            : t("{n} salió de la network y acepta jugadores directo otra vez.", { n: name }),
      );
    }
  }

  async function renew() {
    renewing = false;
    if (await store.network((p) => api.networkNewCode(p))) store.say(t("Código nuevo. Los servidores de esta PC ya lo tienen."));
  }

  async function join(e: SubmitEvent) {
    e.preventDefault();

    try {
      await api.joinWithCode(code, premium);
      code = "";
      await store.refreshLibrary();
      store.say(t("Listo. En la network, agrégalo con la IP de esta PC y el puerto {n}.", { n: store.item?.port ?? 25565 }));
    } catch (err) {
      store.say(failure(err));
    }
  }
</script>

<main>
  {#if store.proxy && net}
    <h1>{last(store.path?.replace(/[\\/]proxy[\\/]?$/, "") ?? "")}</h1>

    <div class="field">
      <label for="bind">{t("Puerto de conexión")}</label>
      <input id="bind" type="number" min="1" max="65535" value={port} disabled={store.live} onchange={bind} />
    </div>
    <div class="field">
      <span>
        <span class="label">{t("Código")}</span>
        <span class="soft">{t("Con él se unen servidores de otra PC.")}</span>
      </span>
      <span class="row">
        <code class="mono selectable">{net.network.code}</code>
        <button class="icon quiet" aria-label={t("Copiar código")} title={t("Copiar")} onclick={() => copy(net.network.code)}><Copy size={16} aria-hidden="true" /></button>
        <button class="icon quiet" aria-label={t("Cambiar código")} title={t("Cambiar código")} onclick={() => (renewing = true)}><RefreshCw size={16} aria-hidden="true" /></button>
      </span>
    </div>
    {#if renewing}
      <p class="note row wrap">
        <span class="grow">{t("Los servidores de otras PC dejarán de entrar hasta que les pongas el código nuevo.")}</span>
        <button onclick={() => (renewing = false)}>{t("Cancelar")}</button>
        <button class="stop" onclick={renew}>{t("Cambiar código")}</button>
      </p>
    {/if}
    <div class="field">
      <label for="online">{t("Solo cuentas premium")}</label>
      <input id="online" class="switch" type="checkbox" role="switch" checked={net.network.online_mode} disabled={store.live} onchange={(e) => store.network((p) => api.networkOnline(p, e.currentTarget.checked))} />
    </div>

    <div class="row head">
      <h2 class="grow">{t("Servidores")}</h2>
      <button onclick={() => (store.dialog = "member")}><Plus size={16} aria-hidden="true" />{t("Agregar")}</button>
    </div>
    <div class="members">
      {#each net.members as m (m.name)}
        {@const isFirst = net.network.order[0] === m.name}
        {@const phase = live(m.path, m.phase)}
        <div class="member">
          <Phase {phase} />
          <span class="grow">
            {#if m.path}<button class="link name" onclick={() => store.open(m.path!)}>{m.name}</button>{:else}<span class="name">{m.name}</span>{/if}
            {#if m.path}<span class="soft">{t("Esta PC")}</span>{:else}<span class="soft mono">{m.address.replace(/:\d+$/, "")}</span>{/if}
          </span>
          <button class="icon quiet" class:on={isFirst} aria-pressed={isFirst} aria-label={t("Establecer {n} como predeterminado", { n: m.name })} title={t(isFirst ? "Servidor predeterminado" : "Establecer como predeterminado")} onclick={() => first(m.name)}>
            <Star size={16} aria-hidden="true" />
          </button>
          <input class="port" type="number" min="1" max="65535" aria-label={t("Puerto de {n}", { n: m.name })} value={Number(m.address.split(":").at(-1))} disabled={phase !== "stopped" && phase !== "crashed"} onchange={(e) => move(m.name, e)} />
          <button class="icon quiet" aria-label={t("Quitar {n} de la network", { n: m.name })} title={t("Quitar de la network")} onclick={() => remove(m.name, m.path)}>
            <Trash2 size={16} aria-hidden="true" />
          </button>
        </div>
      {:else}
        <p class="soft">La network no tiene servidores. Agrega uno para que los jugadores tengan dónde entrar.</p>
      {/each}
    </div>
  {:else if !store.proxy}
    <h1>Network</h1>
    {#if home}
      <p class="lead">{t("Este servidor está detrás de la network")} <strong>{last(home.replace(/[\\/]proxy[\\/]?$/, ""))}</strong>.</p>
      <button onclick={() => store.open(home, "network")}>{t("Abrir la network")}</button>
    {:else}
      <form onsubmit={join}>
        <p class="lead soft">
          {t(
            store.item?.linked
              ? "Este servidor ya acepta una network de otra PC. Si esa network cambió su código, pega el nuevo."
              : "Para unir este servidor a una network de otra PC, pega el código que muestra esa network.",
          )}
        </p>
        <div class="field">
          <label for="code">{t("Código")}</label>
          <input id="code" class="mono" bind:value={code} spellcheck="false" autocomplete="off" />
        </div>
        <div class="field">
          <label for="premium">{t("La network pide cuenta premium")}</label>
          <input id="premium" class="switch" type="checkbox" role="switch" bind:checked={premium} />
        </div>
        {#if store.pack?.info.platform === "fabric"}
          <p class="soft">En Fabric hace falta el mod FabricProxy-Lite. <button type="button" class="link" onclick={() => store.findOnModrinth("FabricProxy-Lite")}>Agregarlo</button></p>
        {/if}
        <button class="primary" disabled={code.trim().length < 8 || store.live}>{t(store.item?.linked ? "Cambiar código" : "Unirse a la network")}</button>
      </form>
    {/if}
  {/if}
</main>

<style>
  main { min-height: 0; overflow-y: auto; padding: 18px 22px 28px; max-width: 760px; }
  h1 { padding-bottom: 12px; }
  .wrap { flex-wrap: wrap; }
  .label { display: block; }
  code { font-size: 14px; letter-spacing: 0.04em; }
  .note { padding: 10px 12px; margin: 4px 0 8px; background: var(--bad-bg); color: var(--bad-text); border-radius: 8px; }
  .note button:not(.stop) { background: transparent; border-color: currentColor; }
  .head { padding: 22px 0 6px; }
  .member { display: flex; gap: 12px; align-items: center; min-height: 50px; padding: 4px 6px; border-top: 1px solid var(--line); }
  .member .grow { display: grid; }
  .name { font-weight: 600; justify-self: start; }
  .port { width: 92px; }
  .on { color: var(--warn); }
  .lead { padding: 8px 0 14px; max-width: 60ch; }
  form .primary { margin-top: 14px; }
  form p.soft { padding: 6px 0; }
  button:disabled { opacity: 0.55; cursor: default; }
</style>
