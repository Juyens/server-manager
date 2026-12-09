<script lang="ts">
  import { api } from "./api";
  import { store } from "./state.svelte";
  import { applyTheme, savedTheme, type Theme } from "./theme";
  import { i18n, setLang, t, type Lang } from "./i18n.svelte";
  import { last } from "./words";

  let theme = $state<Theme>(savedTheme());
  let checking = $state(false);

  async function check() {
    checking = true;
    await store.checkUpdate(true);
    checking = false;
  }

  const MEMORY = [2, 3, 4, 6, 8, 10, 12, 16];
  const OTHER = "?";

  const own = $derived(store.settings.servers.find((e) => e.path === store.path)?.memory_mb ?? null);
  // A proxy holds no world, so it takes little unless told otherwise.
  const shared = $derived(store.proxy ? Math.min(store.settings.memory_mb, 1024) : store.settings.memory_mb);
  const gb = (mb: number) => `${mb / 1024} GB`.replace(".", ",");

  async function memory(e: Event & { currentTarget: HTMLSelectElement }) {
    const path = store.path;
    const value = e.currentTarget.value;
    if (path) await store.run(async () => void (store.settings = await api.setMemory(path, value ? Number(value) : null)));
  }

  const isShared = $derived(store.item?.shared != null);

  // Turning it off throws work away, so that goes through a confirmation.
  async function share(e: Event & { currentTarget: HTMLInputElement }) {
    const box = e.currentTarget;
    box.checked = isShared;

    if (!isShared) await store.share();
    else store.dialog = "unshare";
  }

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
      store.say(t(store.item?.proxy ? "Puerto {n}, también en la network." : "Puerto {n}.", { n: next }));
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
    <h2>{t("Este servidor")}</h2>
    <div class="field folder">
      <span class="label">{t("Carpeta")}</span>
      <span class="soft mono selectable">{store.path}</span>
    </div>
    {#if store.pack}
      <div class="field">
        <label for="own-memory">{t("Memoria")}</label>
        <select id="own-memory" value={own ?? ""} onchange={memory}>
          <option value="">{t("Predeterminado")} ({gb(shared)})</option>
          {#each [1, ...MEMORY] as n (n)}<option value={n * 1024}>{n} GB</option>{/each}
        </select>
      </div>
    {/if}
    {#if store.pack && !store.proxy}
      <div class="field">
        <label for="port">{t("Puerto")}</label>
        <input id="port" type="number" min="1" max="65535" value={store.item?.port ?? 25565} disabled={store.live} onchange={port} />
      </div>
    {/if}
    {#if store.pack && !store.plugins}
      <div class="field">
        <label for="instance">{t("Instancia de Modrinth App")}</label>
        <select id="instance" value={store.instance ?? ""} onchange={instance}>
          <option value="">{t("Ninguna")}</option>
          {#each instances as path (path)}<option value={path}>{last(path)}</option>{/each}
          <option value={OTHER}>{t("Examinar…")}</option>
        </select>
      </div>
    {/if}
    {#if store.pack}
      <div class="field">
        <label for="share">
          <span class="label">{t("Preparar para GitHub")}</span>
          <span class="soft">{t(store.plugins ? "Guarda la lista de plugins en manager.manifest.json y deja los .jar fuera del repositorio." : "Guarda la lista de mods en manager.manifest.json y deja los .jar fuera del repositorio.")}</span>
        </label>
        <input id="share" class="switch" type="checkbox" role="switch" checked={isShared} onchange={share} />
      </div>
    {/if}
    {#if store.item?.info && !store.proxy}
      <div class="field">
        <span>
          <span class="label">{t("Reinstalar servidor")}</span>
          <span class="soft">{t("Cambia el tipo o la versión. El mundo se puede conservar.")}</span>
        </span>
        <button disabled={store.live} onclick={() => (store.dialog = "reinstall")}>{t("Reinstalar")}</button>
      </div>
    {/if}
    <div class="field">
      <span>
        <span class="label">{t("Eliminar servidor")}</span>
        <span class="soft">{t("La carpeta entera se va a la Papelera.")}</span>
      </span>
      <button class="stop" disabled={store.live} onclick={() => (store.dialog = "delete")}>{t("Eliminar")}</button>
    </div>
  {/if}
  <h2>{t("Todos los servidores")}</h2>
  <div class="field">
    <label for="memory">{t("Memoria")}</label>
    <select id="memory" value={store.settings.memory_mb} onchange={(e) => store.save({ ...store.settings, memory_mb: Number(e.currentTarget.value) })}>
      {#each MEMORY as gb (gb)}<option value={gb * 1024}>{gb} GB</option>{/each}
    </select>
  </div>
  <div class="field">
    <label for="java">Java</label>
    <select id="java" value={store.settings.java ?? ""} onchange={java}>
      <option value="">{t("Automático")}</option>
      {#if store.settings.java}<option value={store.settings.java}>{store.settings.java}</option>{/if}
      <option value={OTHER}>{t("Examinar…")}</option>
    </select>
  </div>
  <div class="field">
    <label for="theme">{t("Tema")}</label>
    <select id="theme" bind:value={theme} onchange={() => applyTheme(theme)}>
      <option value="auto">{t("Usar la configuración del sistema")}</option>
      <option value="light">{t("Claro")}</option>
      <option value="dark">{t("Oscuro")}</option>
    </select>
  </div>
  <div class="field">
    <label for="lang">{t("Idioma")}</label>
    <select id="lang" value={i18n.lang} onchange={(e) => setLang(e.currentTarget.value as Lang)}>
      <option value="es">Español</option>
      <option value="en">English</option>
    </select>
  </div>
  <div class="field">
    <label for="beta">{t("Incluir versiones beta")}</label>
    <input id="beta" class="switch" type="checkbox" role="switch" checked={store.settings.beta} onchange={(e) => store.save({ ...store.settings, beta: e.currentTarget.checked })} />
  </div>
  <h2>{t("Aplicación")}</h2>
  <div class="field">
    <span>
      <span class="label">{t("Versión {v}", { v: store.version })}</span>
      <span class="soft">{t("Se buscan versiones nuevas cada vez que se abre.")}</span>
    </span>
    {#if store.newer}
      <button class="primary" disabled={store.updating} onclick={() => (store.dialog = "update")}>{t("Actualizar a {n}", { n: store.newer.version })}</button>
    {:else}
      <button disabled={checking} onclick={check}>{t("Buscar actualizaciones")}</button>
    {/if}
  </div>
</main>

<style>
  main { padding: 18px 22px 28px; max-width: 720px; overflow-y: auto; }
  /* Section titles read apart from the fields under them. */
  h2 { padding: 0 0 8px; font-size: 12px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--accent-text); }
  h2:not(:first-child) { padding-top: 32px; }
  .label { display: block; }
  .folder { grid-template-columns: minmax(0, 1fr); padding: 8px 0; }
  .folder > :nth-child(2) { justify-self: start; }
  button:disabled { opacity: 0.55; cursor: default; }
</style>
