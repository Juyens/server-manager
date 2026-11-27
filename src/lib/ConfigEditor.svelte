<script lang="ts">
  import { api, type ConfigRef, type Document, type Field, type Scalar } from "./api";
  import { fieldKey, fileKey, store } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { failure, human } from "./words";

  let { configs }: { configs: ConfigRef[] } = $props();

  // Files with hundreds of options are easier as text than as a wall of fields.
  const MAX_FIELDS = 200;

  let index = $state(0);
  let wantsText = $state(false);
  let doc = $state.raw<Document | null>(null);
  let error = $state("");

  const at = $derived(configs[Math.min(index, configs.length - 1)]);
  const edit = $derived(at ? store.edits[fileKey(at)] : undefined);
  const simple = $derived(doc !== null && doc.fields.length > 0 && doc.fields.length <= MAX_FIELDS);
  const asText = $derived(!simple || wantsText || edit?.text != null);

  // Read again when the file changes, and after an apply replaced the pack.
  $effect(() => {
    const target = at;
    void store.pack;
    let stale = false;

    if (target) {
      api.openConfig(target).then(
        (d) => {
          if (!stale) [doc, error] = [d, ""];
        },
        (e) => {
          if (!stale) [doc, error] = [null, failure(e)];
        },
      );
    }

    return () => (stale = true);
  });

  const value = (f: Field): Scalar => edit?.fields[fieldKey(f)]?.value ?? f.value;

  function change(i: number, f: Field, raw: string | boolean) {
    if (!at || !doc) return;
    const next = typeof f.value === "number" && typeof raw === "string" ? Number(raw) : raw;
    if (typeof next === "number" && (raw === "" || Number.isNaN(next))) return;
    store.edit(at, doc, i, next);
  }

  function toggle() {
    if (edit && at) {
      store.say(t("Aplica o descarta lo editado antes de cambiar de vista."));
      return;
    }

    wantsText = !wantsText;
  }
</script>

<div class="bar">
  {#if configs.length > 1}
    <select aria-label={t("Archivo")} bind:value={index}>
      {#each configs as c, i (fileKey(c))}<option value={i}>{c.file}{c.root === "instance" ? ` (${t("instancia")})` : ""}</option>{/each}
    </select>
  {:else if at}
    <span class="soft mono selectable">{at.file}</span>
  {/if}
  {#if simple}<button class="quiet" onclick={toggle}>{t(asText ? "Editar con opciones" : "Editar como texto")}</button>{/if}
</div>

{#if error}
  <p class="bad">{error}</p>
{:else if doc && at && asText}
  <textarea spellcheck="false" aria-label={at.file} value={edit?.text ?? doc.text} oninput={(e) => doc && at && store.editText(at, doc, e.currentTarget.value)}></textarea>
{:else if doc}
  {#each doc.fields as f, i (i)}
    {#if f.section && f.section !== doc.fields[i - 1]?.section}<h3>{human(f.section)}</h3>{/if}
    <div class="field" class:dirty={edit?.fields[fieldKey(f)]}>
      <label for="f{i}">{human(f.key)}</label>
      {#if typeof f.value === "boolean"}
        <input id="f{i}" class="switch" type="checkbox" role="switch" checked={value(f) === true} onchange={(e) => change(i, f, e.currentTarget.checked)} />
      {:else if typeof f.value === "number"}
        <input id="f{i}" type="number" step="any" value={value(f)} oninput={(e) => change(i, f, e.currentTarget.value)} />
      {:else}
        <input id="f{i}" type="text" spellcheck="false" value={value(f)} oninput={(e) => change(i, f, e.currentTarget.value)} />
      {/if}
      {#if f.hint}<p class="hint soft">{f.hint}</p>{/if}
    </div>
  {/each}
{/if}

<style>
  .bar { display: flex; justify-content: space-between; align-items: center; gap: 10px; min-height: 42px; flex-wrap: wrap; border-top: 1px solid var(--line); }
  .bar select { max-width: 100%; }
  h3 { padding: 18px 0 6px; }
  .dirty label { color: var(--accent-text); font-weight: 600; }
  .hint { grid-column: 1 / -1; font-size: 13px; padding-bottom: 6px; max-width: 66ch; display: none; }
  .field:focus-within .hint { display: block; }
  textarea { width: 100%; min-height: 380px; resize: vertical; white-space: pre; padding: 10px; font: 13px/1.5 "Cascadia Mono", Consolas, monospace; }
</style>
