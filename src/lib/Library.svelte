<script lang="ts">
  import { Download, FolderOpen, FolderSearch, ListX, Network, Plus } from "@lucide/svelte";

  import Logo from "./Logo.svelte";
  import Phase from "./Phase.svelte";
  import { api, type Item } from "./api";
  import { store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { describe, last, PLATFORMS } from "./words";

  const proxies = $derived(store.library.filter((i) => i.info?.platform === "velocity"));
  const alone = $derived(store.library.filter((i) => i.info?.platform !== "velocity" && !i.proxy));
  const behind = (proxy: Item) => store.library.filter((i) => i.proxy === proxy.path);
  const STEPS: Record<string, string> = { download: "Descargando", install: "Instalando", item: "Instalando" };
  const parent = (path: string) => last(path.replace(/[\\/][^\\/]+[\\/]?$/, ""));

  let menu = $state<{ x: number; y: number; path: string } | null>(null);

  function openMenu(e: MouseEvent, path: string) {
    e.preventDefault();
    // Kept inside the window, whatever corner it was asked from.
    menu = { x: Math.min(e.clientX, innerWidth - 220), y: Math.min(e.clientY, innerHeight - 100), path };
  }

  async function addFolder() {
    const path = await api.pickFolder();
    if (path) await store.run(async () => store.settled(await api.addFolder(path, null)));
  }
</script>

{#snippet row(i: Item, inside = false)}
  {#if !i.info && i.shared}
    <div class="line gone" role="row" tabindex="-1" oncontextmenu={(e) => openMenu(e, i.path)}>
      <Download size={14} aria-hidden="true" />
      <span class="name" class:inside>{i.name}</span>
      {#if store.installing === i.path}
        <span class="soft wide busy" role="status">{store.making ? `${t(STEPS[store.making.step] ?? "Instalando")} ${store.making.name}` : t("Preparando…")}</span>
      {:else}
        <span class="soft wide">{t("{server}, sin instalar", { server: `${PLATFORMS[i.shared.platform]} ${i.shared.minecraft}`.trim() })}</span>
        <button class="primary" disabled={store.installing !== null} onclick={() => store.installShared(i.path)}>{t("Instalar")}</button>
      {/if}
    </div>
  {:else if !i.info}
    <div class="line gone" role="row" tabindex="-1" oncontextmenu={(e) => openMenu(e, i.path)}>
      <span></span>
      <span class="name" class:inside>{i.name}</span>
      <span class="soft wide" title={i.path}>{describe(null)}</span>
      <button class="quiet" onclick={() => store.askForget(i.path)}>{t("Quitar de la lista")}</button>
    </div>
  {:else}
    <button class="line" class:on={i.path === store.path} oncontextmenu={(e) => openMenu(e, i.path)} onclick={() => store.open(i.path, i.info?.platform === "velocity" ? "network" : "mods")}>
      <Phase phase={i.phase} />
      <span class="name" class:inside>{i.info.platform === "velocity" ? "Proxy" : i.name}</span>
      <span class="soft">{PLATFORMS[i.info.platform]}</span>
      <span class="soft num">{i.info.minecraft || i.info.loader}</span>
      <span class="port">{i.port ?? ""}</span>
    </button>
  {/if}
{/snippet}

{#snippet actions(first = false)}
  <button class:primary={first} onclick={() => (store.dialog = "create-server")}><Plus size={16} aria-hidden="true" />{t("Nuevo servidor")}</button>
  <button onclick={() => (store.dialog = "create-network")}><Network size={16} aria-hidden="true" />{t("Nueva network")}</button>
  <button class:quiet={!first} onclick={addFolder}><FolderOpen size={16} aria-hidden="true" />{t("Agregar existente")}</button>
{/snippet}

<svelte:window onclick={() => (menu = null)} onkeydown={(e) => e.key === "Escape" && (menu = null)} onblur={() => (menu = null)} />

{#if menu}
  {@const path = menu.path}
  <div class="menu" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
    <button role="menuitem" onclick={() => store.run(() => api.openFolder(path))}><FolderSearch size={16} aria-hidden="true" />{t("Abrir en el Explorador de archivos")}</button>
    <button role="menuitem" onclick={() => store.askForget(path)}><ListX size={16} aria-hidden="true" />{t("Quitar de la lista")}</button>
  </div>
{/if}

<main onscroll={() => (menu = null)}>
  {#if store.library.length === 0}
    <div class="empty">
      <span class="accent"><Logo size={72} /></span>
      <h1>All Shall Align</h1>
      <p class="soft">{t("Crea un servidor o una network, o abre la carpeta de uno que ya tengas.")}</p>
      <div class="row wrap">{@render actions(true)}</div>
    </div>
  {:else}
    <header class="row wrap">
      <h1 class="grow">{t("Servidores")}</h1>
      {@render actions()}
    </header>
    <div class="table">
      <div class="line head soft" aria-hidden="true">
        <span></span><span>{t("Nombre")}</span><span>{t("Tipo")}</span><span>{t("Versión")}</span><span class="port">{t("Puerto")}</span>
      </div>
      {#each proxies as p (p.path)}
        <h3 class="soft"><Network size={14} aria-hidden="true" />{parent(p.path)}</h3>
        {@render row(p)}
        {#each behind(p) as i (i.path)}{@render row(i, true)}{/each}
      {/each}
      {#if alone.length > 0}
        {#if proxies.length > 0}<h3 class="soft">{t("Independientes")}</h3>{/if}
        {#each alone as i (i.path)}{@render row(i)}{/each}
      {/if}
    </div>
  {/if}
</main>

<style>
  main { min-height: 0; overflow-y: auto; padding: 18px 22px 28px; }
  header { padding-bottom: 10px; }
  .wrap { flex-wrap: wrap; }
  .table { max-width: 820px; }
  /* Every row shares these columns, so names, kinds, versions and ports line up. */
  .line { width: 100%; display: grid; grid-template-columns: 14px minmax(0, 1fr) 92px 84px 64px; gap: 12px; align-items: center; min-height: 40px; padding: 4px 10px; border: 0; border-radius: 6px; background: transparent; text-align: left; white-space: normal; }
  button.line:hover { background: var(--hover); }
  .line.on { background: var(--selected); }
  .head { min-height: 28px; font-size: 12px; border-bottom: 1px solid var(--line); border-radius: 0; margin-bottom: 4px; }
  .name { overflow-wrap: anywhere; }
  .inside { padding-left: 12px; border-left: 1px solid var(--line-strong); }
  .port { text-align: right; font: 13px/1.4 "Cascadia Mono", Consolas, monospace; }
  .head .port { font: inherit; }
  .gone .name { color: var(--soft); }
  .gone .wide { grid-column: 3 / span 2; }
  h3 { display: flex; gap: 6px; align-items: center; padding: 12px 10px 4px; font-weight: 500; }
  .busy { grid-column: 3 / span 3; }
  .menu { position: fixed; z-index: 8; min-width: 210px; padding: 4px; display: grid; background: var(--pop); border: 1px solid var(--line-strong); border-radius: 8px; box-shadow: 0 8px 24px rgb(0 0 0 / 0.3); }
  .menu button { justify-content: flex-start; border: 0; background: transparent; min-height: 34px; }
  .menu button:hover, .menu button:focus-visible { background: var(--hover); }
  .empty { height: 100%; display: grid; place-content: center; justify-items: center; gap: 10px; text-align: center; }
  .empty h1 { font-size: 26px; letter-spacing: 0.02em; }
  .empty .row { margin-top: 14px; justify-content: center; }
</style>
