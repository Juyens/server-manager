<script lang="ts">
  import { LayoutList, Network, Play, Puzzle, Settings2, Square, Terminal } from "@lucide/svelte";

  import Logo from "./Logo.svelte";
  import { store, type View } from "./state.svelte";

  // Forge and NeoForge need a proxy mod of their own, which the app does not set up.
  const linkable = $derived(store.pack?.info.platform !== "forge" && store.pack?.info.platform !== "neo_forge");
  const items = $derived<[View, typeof Puzzle, string][]>(
    store.pack
      ? [
          ["servers", LayoutList, "Servidores"],
          ["mods", Puzzle, store.plugins ? "Plugins" : "Mods"],
          ...(linkable ? [["network", Network, "Network"] as [View, typeof Puzzle, string]] : []),
          ["console", Terminal, "Consola"],
          ["settings", Settings2, "Ajustes"],
        ]
      : [
          ["servers", LayoutList, "Servidores"],
          ["settings", Settings2, "Ajustes"],
        ],
  );
</script>

<nav aria-label="Secciones">
  <span class="mark accent" title="All Shall Align"><Logo /></span>
  {#each items as [view, Icon, label] (view)}
    <button aria-current={store.view === view ? "page" : undefined} onclick={() => (store.view = view)}>
      <Icon size={20} strokeWidth={1.75} aria-hidden="true" />{label}
    </button>
  {/each}
  {#if store.pack}
    {#if store.live}
      <button class="power stop" disabled={store.status.phase === "stopping"} onclick={() => store.stopServer()}>
        <Square size={20} strokeWidth={1.75} aria-hidden="true" />
        {store.status.phase === "starting" ? "Cancelar" : "Apagar"}
      </button>
    {:else}
      <button class="power" class:primary={store.count === 0 && store.step === null} title={store.proxy ? "Enciende la network entera" : undefined} onclick={() => store.startServer()}>
        <Play size={20} strokeWidth={1.75} aria-hidden="true" />Iniciar
      </button>
    {/if}
  {/if}
</nav>

<style>
  nav { grid-row: 1 / span 2; background: var(--rail); border-right: 1px solid var(--line); display: flex; flex-direction: column; gap: 4px; padding: 12px 8px; }
  button { border: 0; flex-direction: column; gap: 3px; font-size: 12px; padding: 8px 2px; min-height: 52px; }
  button:not(.primary, .stop) { background: transparent; color: var(--soft); }
  button:not(.primary, .stop):hover { background: var(--hover); color: var(--text); }
  button[aria-current] { background: var(--selected) !important; color: var(--text) !important; }
  button:disabled { cursor: progress; background: var(--bad-bg); }
  .power { margin-top: auto; }
  .mark { display: flex; justify-content: center; padding: 2px 0 10px; }
</style>
