<script lang="ts">
  import { onMount } from "svelte";

  import { api, type Tuning } from "./api";
  import { t } from "./i18n.svelte";
  import { store } from "./state.svelte";
  import { failure } from "./words";

  // The flags PaperMC's start script generator offers.
  const TUNINGS: [Tuning, string][] = [
    ["aikar", "Aikar (servidores)"],
    ["velocity", "Velocity (proxies)"],
    ["none", "Ninguno"],
  ];
  const NAME = /^[^\\/:*?"<>|.][^\\/:*?"<>|]{0,58}\.(bat|cmd|sh)$/i;

  let saved = $state<string | null>(null);
  let savedText = $state("");
  let name = $state("start.bat");
  let tuning = $state<Tuning>("aikar");
  let restart = $state(false);
  let text = $state("");
  let ready = $state(false);

  const valid = $derived(NAME.test(name.trim()));
  const kind = (n: string) => (n.trim().toLowerCase().endsWith(".sh") ? "sh" : "bat");
  let madeFor = $state("bat");

  // A .sh and a .bat are written differently, so a new kind of name starts over.
  function renamed() {
    if (valid && (saved === null || kind(name) !== madeFor)) void make();
  }
  const changed = $derived(name.trim() !== saved || text !== savedText);

  async function make() {
    if (!valid) return;

    try {
      text = await api.makeStartScript(name.trim(), tuning, restart);
      madeFor = kind(name);
    } catch (e) {
      store.say(failure(e));
    }
  }

  async function save() {
    const next = name.trim();

    if (await store.run(() => api.saveStartScript(saved, next, text))) {
      saved = next;
      savedText = text;
      store.say(t("Script guardado. La app también arranca con sus flags."));
    }
  }

  onMount(async () => {
    try {
      const found = await api.startScript();
      tuning = found.tuning;

      if (found.name && found.content !== null) {
        saved = found.name;
        name = found.name;
        // Shown with plain line ends, like the text area keeps them.
        savedText = found.content.replace(/\r\n/g, "\n");
        text = savedText;
        madeFor = kind(found.name);
        restart = /goto :start|while \[ true \]/.test(savedText);
      } else {
        await make();
      }
    } catch (e) {
      store.say(failure(e));
    }

    ready = true;
  });
</script>

<div class="sheet">
  <h1>{t("Script de inicio")}</h1>
  <p class="soft lead">{t("Para arrancar el servidor sin la app. Usa la memoria y el Java de este servidor en Ajustes.")}</p>

  <div class="field">
    <label for="script-name">{t("Nombre del archivo")}</label>
    <input id="script-name" class="mono" bind:value={name} spellcheck="false" autocomplete="off" onchange={renamed} />
  </div>
  {#if !valid}<p class="bad">{t("Usa un nombre que termine en .bat, .cmd o .sh, sin / ni \\.")}</p>{/if}
  <div class="field">
    <label for="script-flags">{t("Flags de Java")}</label>
    <select id="script-flags" bind:value={tuning} onchange={make}>
      {#each TUNINGS as [value, label] (value)}<option {value}>{t(label)}</option>{/each}
    </select>
  </div>
  <div class="field">
    <label for="script-restart">{t("Reinicio automático")}</label>
    <input id="script-restart" class="switch" type="checkbox" role="switch" bind:checked={restart} onchange={make} />
  </div>

  <textarea aria-label={t("Contenido del script")} spellcheck="false" bind:value={text} disabled={!ready}></textarea>

  <div class="row end">
    <button onclick={make} disabled={!valid}>{t("Generar de nuevo")}</button>
    <button class="primary" onclick={save} disabled={!valid || !changed || !ready}>{saved && saved !== name.trim() ? t("Guardar y renombrar") : t("Guardar")}</button>
  </div>
</div>

<style>
  .sheet { padding: 20px 26px 32px; max-width: 860px; }
  .lead { padding: 4px 0 14px; max-width: 70ch; }
  .bad { padding: 4px 0; }
  textarea { width: 100%; min-height: 220px; margin-top: 14px; resize: vertical; white-space: pre; padding: 10px; font: 13px/1.5 "Cascadia Mono", Consolas, monospace; }
  .end { justify-content: flex-end; margin-top: 12px; }
  button:disabled { opacity: 0.55; cursor: default; }
</style>
