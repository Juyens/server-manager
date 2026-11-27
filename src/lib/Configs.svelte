<script lang="ts">
  import { CircleDashed, FileCog, Rocket } from "@lucide/svelte";

  import ConfigEditor from "./ConfigEditor.svelte";
  import StartScript from "./StartScript.svelte";
  import { api, type ConfigRef } from "./api";
  import { t } from "./i18n.svelte";
  import { fileKey, store } from "./state.svelte";
  import { describe, failure } from "./words";

  const SCRIPT = "script";

  let files = $state.raw<ConfigRef[]>([]);
  let chosen = $state<string>("");
  const at = $derived(files.find((f) => fileKey(f) === chosen) ?? null);

  // The server's files, read again when another server opens or a change lands.
  $effect(() => {
    void store.pack;
    let stale = false;

    api.serverFiles().then(
      (found) => {
        if (stale) return;
        files = found;
        if (chosen !== SCRIPT && !found.some((f) => fileKey(f) === chosen)) chosen = found[0] ? fileKey(found[0]) : SCRIPT;
      },
      (e) => store.say(failure(e)),
    );

    return () => (stale = true);
  });
</script>

<section aria-label={t("Configs")}>
  <header>
    <h2 class="name">{store.proxy ? "Proxy" : (store.item?.name ?? store.pack?.info.name)}</h2>
    <span class="soft">{describe(store.pack?.info ?? null)}</span>
  </header>
  <div class="rows">
    {#each files as f (fileKey(f))}
      <button class="item" class:on={chosen === fileKey(f)} aria-pressed={chosen === fileKey(f)} onclick={() => (chosen = fileKey(f))}>
        <FileCog size={16} strokeWidth={1.75} aria-hidden="true" />
        <span class="name mono">{f.file}</span>
        {#if store.edits[fileKey(f)]}<span class="accent" title={t("Cambio sin aplicar")}><CircleDashed size={16} aria-hidden="true" /></span>{/if}
      </button>
    {/each}
    <button class="item" class:on={chosen === SCRIPT} aria-pressed={chosen === SCRIPT} onclick={() => (chosen = SCRIPT)}>
      <Rocket size={16} strokeWidth={1.75} aria-hidden="true" />
      <span class="name">{t("Script de inicio")}</span>
    </button>
  </div>
</section>

<main>
  {#if chosen === SCRIPT}
    {#key store.path}<StartScript />{/key}
  {:else if at}
    <div class="sheet">
      <h1 class="mono">{at.file}</h1>
      {#key fileKey(at)}<ConfigEditor configs={[at]} />{/key}
    </div>
  {/if}
</main>

<style>
  section { background: var(--list); border-right: 1px solid var(--line); min-height: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); }
  header { padding: 14px 16px 10px; display: grid; gap: 2px; }
  .rows { overflow-y: auto; min-height: 0; padding: 0 8px 16px; }
  .item { width: 100%; min-height: 40px; padding: 6px 8px; gap: 10px; border: 0; background: transparent; justify-content: flex-start; text-align: left; white-space: normal; color: var(--text); }
  .item:hover { background: var(--hover); }
  .item.on { background: var(--selected); }
  .item .name { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .mono.name { font-size: 13px; }
  main { min-height: 0; overflow-y: auto; }
  .sheet { padding: 20px 26px 32px; max-width: 860px; }
  h1.mono { font-size: 17px; padding-bottom: 12px; }
</style>
