<script lang="ts">
  import { api } from "./api";
  import { store } from "./state.svelte";
  import { last } from "./words";

  const MEMORY = [2, 3, 4, 6, 8, 10, 12, 16];
  const OTHER = "?";

  const instances = $derived(store.instance && !store.instances.includes(store.instance) ? [...store.instances, store.instance] : store.instances);

  async function instance(e: Event & { currentTarget: HTMLSelectElement }) {
    const chosen = e.currentTarget.value;
    const next = chosen === OTHER ? await api.pickFolder() : chosen || null;
    if (chosen !== OTHER || next) await store.setInstance(next);
    e.currentTarget.value = store.instance ?? "";
  }

  async function port(e: Event & { currentTarget: HTMLInputElement }) {
    const next = Number(e.currentTarget.value);
    const path = store.path;
    if (!path || !(next > 0 && next < 65536)) return;

    if (await store.run(() => api.setPort(path, next))) {
      await store.refreshLibrary();
      store.say(store.item?.proxy ? `Puerto ${next}, también en la network.` : `Puerto ${next}.`);
    }
  }

  async function java(e: Event & { currentTarget: HTMLSelectElement }) {
    const box = e.currentTarget;
    const next = box.value === OTHER ? await api.pickJava() : null;
    if (box.value !== OTHER || next) await store.save({ ...store.settings, java: next });
    box.value = store.settings.java ?? "";
  }
</script>

<main>
  {#if store.path}
    <h2>Este servidor</h2>
    <div class="field">
      <span><span class="label">Carpeta</span><span class="soft mono selectable">{store.path}</span></span>
      <button disabled={store.live} onclick={() => (store.dialog = "forget")}>Quitar de la lista</button>
    </div>
    {#if store.pack && !store.proxy}
      <div class="field">
        <label for="port">Puerto</label>
        <input id="port" type="number" min="1" max="65535" value={store.item?.port ?? 25565} disabled={store.live} onchange={port} />
      </div>
    {/if}
    {#if store.pack && !store.plugins}
      <div class="field">
        <label for="instance">Instancia de Modrinth App</label>
        <select id="instance" value={store.instance ?? ""} onchange={instance}>
          <option value="">Ninguna</option>
          {#each instances as path (path)}<option value={path}>{last(path)}</option>{/each}
          <option value={OTHER}>Elegir otra…</option>
        </select>
      </div>
    {/if}
  {/if}
  <h2>Todos los servidores</h2>
  <div class="field">
    <label for="memory">Memoria<span class="soft"> (un proxy usa 1 GB como mucho)</span></label>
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
  h2 { padding: 0 0 6px; }
  h2:not(:first-child) { padding-top: 26px; }
  .label { display: block; }
  button:disabled { opacity: 0.55; cursor: default; }
</style>
