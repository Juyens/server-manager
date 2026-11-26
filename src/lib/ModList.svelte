<script lang="ts">
  import { ArrowUp, CircleDashed, PackageOpen, Plus, TriangleAlert } from "@lucide/svelte";

  import Pic from "./Pic.svelte";
  import type { Mod } from "./api";
  import { store } from "./state.svelte";

  const order = $derived([...store.groups.attention, ...store.groups.fine]);

  function mark(m: Mod): { Icon: typeof ArrowUp; tone: string; text: string } | null {
    if (store.touched(m)) return { Icon: CircleDashed, tone: "accent", text: "Cambio sin aplicar" };

    switch (store.issues.get(m.id)?.kind) {
      case "missing":
        return { Icon: TriangleAlert, tone: "bad", text: "Falta una dependencia" };
      case "differs":
        return { Icon: TriangleAlert, tone: "warn", text: "Servidor e instancia no coinciden" };
      case "half":
        return { Icon: TriangleAlert, tone: "warn", text: "Falta en un lado" };
      case "update":
        return { Icon: ArrowUp, tone: "accent", text: "Hay una versión nueva" };
      default:
        return null;
    }
  }

  function move(e: KeyboardEvent, m: Mod) {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    const next = step && order[order.indexOf(m) + step];

    if (next) {
      e.preventDefault();
      void store.select(next.id);
    }
  }
</script>

{#snippet item(m: Mod)}
  {@const s = mark(m)}
  <button class="item" class:on={store.selected === m.id} data-mod={m.id} aria-pressed={store.selected === m.id} onclick={() => store.select(m.id)} onkeydown={(e) => move(e, m)}>
    <Pic src={store.icons[m.id]} />
    <span class="name">{m.name}</span>
    {#if s}
      <span class="mark {s.tone}" title={s.text}><s.Icon size={16} strokeWidth={1.75} aria-hidden="true" /><span class="hidden">{s.text}</span></span>
    {/if}
  </button>
{/snippet}

<section aria-label="Mods">
  <div class="tools">
    <input class="grow" type="search" aria-label="Buscar" placeholder="Buscar" bind:value={store.query} />
    <button class="icon" aria-label="Agregar mod" title="Agregar mod" onclick={() => store.findOnModrinth("")}><Plus size={16} aria-hidden="true" /></button>
    <button class="icon" aria-label="Exportar pack para jugadores" title="Exportar pack para jugadores" onclick={() => store.export()}><PackageOpen size={16} aria-hidden="true" /></button>
  </div>
  <div class="rows">
    {#if store.groups.attention.length > 0 || store.additions.length > 0}
      <div class="head">
        <h3 class="soft">Por atender</h3>
        {#if store.updatable.length > 1 && !store.query}
          <button class="quiet" onclick={() => store.updateAll()}><ArrowUp size={15} aria-hidden="true" />Actualizar {store.updatable.length}</button>
        {/if}
      </div>
      {#each store.additions as a (a.id)}
        <div class="item ghost">
          <Pic src={a.icon} />
          <span class="name">{a.title}</span>
          <button class="quiet" onclick={() => store.drop(a.id)}>No agregar</button>
        </div>
      {/each}
      {#each store.groups.attention as m (m.id)}{@render item(m)}{/each}
    {/if}
    {#if store.groups.fine.length > 0}
      {#if store.groups.attention.length > 0 || store.additions.length > 0}<div class="head"><h3 class="soft">Al día</h3></div>{/if}
      {#each store.groups.fine as m (m.id)}{@render item(m)}{/each}
    {/if}
    {#if order.length === 0 && store.additions.length === 0}
      <p class="soft none">{store.query ? "Ningún mod tuyo se llama así." : "Este servidor no tiene mods."}</p>
    {/if}
    {#if store.offline}
      <p class="soft none">Sin conexión: no se buscaron actualizaciones. <button class="link" onclick={() => store.check()}>Reintentar</button></p>
    {/if}
  </div>
</section>

<style>
  section { background: var(--list); border-right: 1px solid var(--line); min-height: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); }
  .tools { display: flex; gap: 8px; padding: 12px; }
  .rows { overflow-y: auto; min-height: 0; padding: 0 8px 16px; }
  .head { display: flex; justify-content: space-between; align-items: center; min-height: 34px; padding: 4px 0 0 8px; }
  .head button { min-height: 28px; font-size: 13px; }
  .item { width: 100%; min-height: 42px; padding: 6px 8px; gap: 10px; border: 0; background: transparent; justify-content: flex-start; text-align: left; white-space: normal; }
  .item.on { background: var(--selected); }
  .ghost { display: flex; align-items: center; color: var(--accent-text); }
  .ghost button { min-height: 28px; font-size: 13px; padding: 2px 8px; }
  .name { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .mark { display: flex; }
  .none { padding: 8px; }
</style>
