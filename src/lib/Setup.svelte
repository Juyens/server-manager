<script lang="ts">
  import { api } from "./api";
  import { store } from "./state.svelte";

  let server = $state(store.settings.server ?? "");
  let instance = $state(store.settings.instance ?? store.instances[0] ?? "");

  const last = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

  async function pick() {
    server = (await api.pickFolder()) ?? server;
  }

  async function go(e: SubmitEvent) {
    e.preventDefault();
    if (!server) return store.say("Elige la carpeta de tu servidor.");
    await store.save({ ...store.settings, server, instance: instance || null });
  }
</script>

<main>
  <form onsubmit={go}>
    <h1>¿Dónde está tu servidor?</h1>
    <label for="server">Carpeta del servidor de Fabric</label>
    <div class="row">
      <input id="server" class="grow" bind:value={server} spellcheck="false" />
      <button type="button" onclick={pick}>Buscar</button>
    </div>
    <label for="instance">Tu instancia de Modrinth App</label>
    <select id="instance" bind:value={instance}>
      {#each store.instances as path (path)}<option value={path}>{last(path)}</option>{/each}
      <option value="">Ninguna por ahora</option>
    </select>
    <button class="primary">Empezar</button>
  </form>
</main>

<style>
  main { height: 100%; display: grid; place-items: center; padding: 24px; overflow-y: auto; }
  form { width: min(460px, 100%); display: grid; gap: 8px; }
  h1 { font-size: 22px; padding-bottom: 6px; }
  label { margin-top: 10px; font-weight: 600; }
  .primary { margin-top: 20px; min-height: 38px; }
</style>
