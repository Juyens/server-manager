<script lang="ts">
  import { FolderOpen, Network, Plus } from "@lucide/svelte";

  import Phase from "./Phase.svelte";
  import { api, type Item } from "./api";
  import { store } from "./state.svelte";
  import { describe, last } from "./words";

  const proxies = $derived(store.library.filter((i) => i.info?.platform === "velocity"));
  const alone = $derived(store.library.filter((i) => i.info?.platform !== "velocity" && !i.proxy));
  const behind = (proxy: Item) => store.library.filter((i) => i.proxy === proxy.path);
  const parent = (path: string) => last(path.replace(/[\\/][^\\/]+[\\/]?$/, ""));

  async function addFolder() {
    const path = await api.pickFolder();
    if (path) await store.run(async () => store.settled(await api.addFolder(path, null)));
  }
</script>

{#snippet row(i: Item, inside = false)}
  {#if !i.info}
    <div class="item gone" class:inside>
      <span class="grow">
        <span class="name">{i.name}</span>
        <span class="soft" title={i.path}>{describe(i.info)}</span>
      </span>
      <button class="quiet" onclick={() => store.forget(i.path)}>Quitar de la lista</button>
    </div>
  {:else}
  <button class="item" class:inside class:on={i.path === store.path} onclick={() => store.open(i.path, i.info?.platform === "velocity" ? "network" : "mods")}>
    <Phase phase={i.phase} />
    <span class="grow">
      <span class="name">{i.info?.platform === "velocity" ? "Proxy" : i.name}</span>
      <span class="soft">{describe(i.info)}</span>
    </span>
    {#if i.port}<span class="soft num">:{i.port}</span>{/if}
  </button>
  {/if}
{/snippet}

{#snippet actions()}
  <button onclick={() => (store.dialog = "create-server")}><Plus size={16} aria-hidden="true" />Nuevo servidor</button>
  <button onclick={() => (store.dialog = "create-network")}><Network size={16} aria-hidden="true" />Nueva network</button>
  <button class="quiet" onclick={addFolder}><FolderOpen size={16} aria-hidden="true" />Agregar carpeta</button>
{/snippet}

<main>
  {#if store.library.length === 0}
    <div class="empty">
      <h1>Server Mod Manager</h1>
      <p class="soft">Crea un servidor o una network, o abre la carpeta de uno que ya tengas.</p>
      <div class="row wrap">{@render actions()}</div>
    </div>
  {:else}
    <header class="row wrap">
      <h1 class="grow">Servidores</h1>
      {@render actions()}
    </header>
    {#each proxies as p (p.path)}
      <section>
        <h3 class="soft"><Network size={15} aria-hidden="true" />{parent(p.path)}</h3>
        {@render row(p)}
        {#each behind(p) as i (i.path)}{@render row(i, true)}{/each}
      </section>
    {/each}
    {#if alone.length > 0}
      <section>
        {#if proxies.length > 0}<h3 class="soft">Sueltos</h3>{/if}
        {#each alone as i (i.path)}{@render row(i)}{/each}
      </section>
    {/if}
  {/if}
</main>

<style>
  main { min-height: 0; overflow-y: auto; padding: 18px 22px 28px; }
  header { padding-bottom: 8px; }
  .wrap { flex-wrap: wrap; }
  section { max-width: 760px; padding-top: 14px; }
  h3 { display: flex; gap: 6px; align-items: center; padding: 0 8px 4px; }
  .item { width: 100%; min-height: 48px; padding: 6px 10px; gap: 12px; border: 0; background: transparent; justify-content: flex-start; text-align: left; white-space: normal; }
  .item:hover { background: var(--hover); }
  .item.on { background: var(--selected); }
  .item.inside { padding-left: 30px; }
  .gone { display: flex; align-items: center; border-radius: 6px; }
  .gone .name { color: var(--soft); }
  .item .grow { display: grid; }
  .empty { height: 100%; display: grid; place-content: center; justify-items: center; gap: 10px; text-align: center; }
  .empty .row { margin-top: 14px; justify-content: center; }
</style>
