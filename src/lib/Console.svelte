<script lang="ts">
  import { tick } from "svelte";

  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import { store } from "./state.svelte";

  let out: HTMLDivElement;
  let command = $state("");
  let follow = true;
  const running = $derived(store.status.phase === "running");

  // Stay at the bottom, unless the reader scrolled up to look at something.
  $effect(() => {
    void store.log.length;
    if (follow) void tick().then(() => (out.scrollTop = out.scrollHeight));
  });

  function scrolled() {
    follow = out.scrollHeight - out.scrollTop - out.clientHeight < 24;
  }

  async function send(e: SubmitEvent) {
    e.preventDefault();
    const text = command.trim();
    if (!text) return;
    command = "";
    follow = true;
    store.log.push(`> ${text}`);
    await store.run(() => api.send(store.path!, text));
  }
</script>

<main>
  {#if running}
    <p class="soft">{store.status.players.length > 0 ? t("En línea: {names}", { names: store.status.players.join(", ") }) : t("No hay jugadores conectados")}</p>
  {/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="out selectable" bind:this={out} onscroll={scrolled} role="log" tabindex="0" aria-label={t("Consola")}>
    {#each store.log as line, i (i)}<div class:bad={line.includes("/ERROR]") || line.includes("/FATAL]")} class:warn={line.includes("/WARN]")}>{line}</div>{/each}
    {#if store.log.length === 0}<span class="soft">{t("La salida del servidor aparece aquí.")}</span>{/if}
  </div>
  {#if running}
    <form class="row" onsubmit={send}>
      <input class="grow" bind:value={command} aria-label={t("Comando")} placeholder={t("Escribe un comando")} autocomplete="off" spellcheck="false" />
      <button>{t("Enviar")}</button>
    </form>
  {/if}
</main>

<style>
  main { min-height: 0; display: flex; flex-direction: column; gap: 10px; padding: 16px 20px; }
  .out { flex: 1; min-height: 0; overflow-y: auto; background: var(--console); color: var(--console-text); border: 1px solid var(--line); border-radius: 8px; padding: 12px 14px; font: 13px/1.55 "Cascadia Mono", Consolas, monospace; overflow-wrap: anywhere; white-space: pre-wrap; }
</style>
