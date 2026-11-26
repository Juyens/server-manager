<script lang="ts">
  import { api } from "./api";
  import { store } from "./state.svelte";

  const MEMORY = [2, 3, 4, 6, 8, 10, 12, 16];
  const OTHER = "?";

  const last = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  const instances = $derived(
    store.settings.instance && !store.instances.includes(store.settings.instance) ? [...store.instances, store.settings.instance] : store.instances,
  );

  async function pickServer() {
    const server = await api.pickFolder();
    if (server) await store.save({ ...store.settings, server });
  }

  async function instance(e: Event & { currentTarget: HTMLSelectElement }) {
    const chosen = e.currentTarget.value;
    const next = chosen === OTHER ? await api.pickFolder() : chosen || null;
    if (chosen !== OTHER || next) await store.save({ ...store.settings, instance: next });
    e.currentTarget.value = store.settings.instance ?? "";
  }

  async function java(e: Event & { currentTarget: HTMLSelectElement }) {
    const box = e.currentTarget;
    const next = box.value === OTHER ? await api.pickJava() : null;
    if (box.value !== OTHER || next) await store.save({ ...store.settings, java: next });
    box.value = store.settings.java ?? "";
  }
</script>

<main>
  <div class="field">
    <span><span class="label">Servidor</span><span class="soft mono selectable">{store.settings.server}</span></span>
    <button onclick={pickServer}>Cambiar carpeta</button>
  </div>
  <div class="field">
    <label for="instance">Instancia de Modrinth App</label>
    <select id="instance" value={store.settings.instance ?? ""} onchange={instance}>
      <option value="">Ninguna</option>
      {#each instances as path (path)}<option value={path}>{last(path)}</option>{/each}
      <option value={OTHER}>Elegir otra…</option>
    </select>
  </div>
  <div class="field">
    <label for="memory">Memoria</label>
    <select id="memory" value={store.settings.memory_mb} onchange={(e) => store.save({ ...store.settings, memory_mb: Number(e.currentTarget.value) })}>
      {#each MEMORY as gb (gb)}<option value={gb * 1024}>{gb} GB</option>{/each}
    </select>
  </div>
  <div class="field">
    <label for="java">Java</label>
    <select id="java" value={store.settings.java ?? ""} onchange={java}>
      <option value="">Automático</option>
      {#if store.settings.java}<option value={store.settings.java}>{store.settings.java}</option>{/if}
      <option value={OTHER}>Elegir otro…</option>
    </select>
  </div>
  <div class="field">
    <label for="beta">Ofrecer versiones beta</label>
    <input id="beta" class="switch" type="checkbox" role="switch" checked={store.settings.beta} onchange={(e) => store.save({ ...store.settings, beta: e.currentTarget.checked })} />
  </div>
</main>

<style>
  main { padding: 18px 22px 28px; max-width: 720px; overflow-y: auto; }
  .field:first-child { border-top: 0; }
  .label { display: block; }
</style>
