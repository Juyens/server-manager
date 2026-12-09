<script lang="ts">
  import { ArrowUp, CircleDashed, Monitor, Plus, Server, Trash2, TriangleAlert, X } from "@lucide/svelte";

  import ConfigEditor from "./ConfigEditor.svelte";
  import Pic from "./Pic.svelte";
  import type { Mod, Root, Side } from "./api";
  import { fileKey, store, type Pending } from "./state.svelte";
  import { t } from "./i18n.svelte";
  import { SIDES, side as sideName } from "./words";

  const m = $derived(store.current);
  const issue = $derived(m ? (store.issues.get(m.id) ?? null) : null);
  const pending = $derived(m ? store.pending[m.id] : undefined);
  const edited = $derived(m?.configs.some((c) => store.edits[fileKey(c)]) ?? false);
  const update = $derived(m ? store.online.updates[m.id] : undefined);
  const usedBy = $derived(m ? store.mods.filter((x) => x.needs.includes(m.id)) : []);
  const needs = $derived(m ? m.needs.flatMap((id) => store.mods.find((x) => x.id === id) ?? []) : []);
  const side = $derived<Side>(pending?.kind === "side" ? pending.side : (m?.side ?? "both"));

  function text(p: Pending): string {
    switch (p.kind) {
      case "update":
        return t("Actualizar a {n}", { n: p.number });
      case "match":
        return t("Dejar {n}", { n: p.number });
      case "side":
        return t("Mover a: {side}", { side: sideName(p.side).toLowerCase() });
      case "remove":
        return t("Quitar");
      case "add":
        return t("Agregar");
    }
  }

  function move(m: Mod, to: Side) {
    if (to === m.side) store.drop(m.id);
    else store.set(m.id, { kind: "side", side: to });
  }
</script>

{#snippet version(m: Mod, root: Root, label: string)}
  {@const Icon = root === "server" ? Server : Monitor}
  {@const placed = m[root]}
  <div class="version">
    <Icon size={16} strokeWidth={1.75} aria-hidden="true" />
    <span class="soft">{label}</span>
    {#if placed && issue?.kind === "differs" && !pending}
      <button class="num" title={t("Dejar esta versión en los dos lados")} onclick={() => store.set(m.id, { kind: "match", keep: root, number: placed.version })}>{t("Usar {n}", { n: placed.version })}</button>
    {:else}
      <span class="num selectable">{placed ? placed.version || placed.file : t("No instalado")}</span>
    {/if}
  </div>
{/snippet}

<main>
  {#if m}
    {#key m.id}
      <div class="sheet">
        <header>
          <Pic src={store.icons[m.id] ?? store.online.icons[m.id]} size={48} />
          <h1 class="grow">{m.name}</h1>
          <div class="acts">
            {#if pending}
              <span class="will accent"><CircleDashed size={16} aria-hidden="true" />{text(pending)}</span>
              <button class="icon quiet" aria-label={t("Descartar este cambio")} title={t("Descartar")} onclick={() => store.drop(m.id)}><X size={16} aria-hidden="true" /></button>
            {:else if issue?.kind === "missing"}
              <button onclick={() => store.findOnModrinth(issue.dep, m.side)}><Plus size={16} aria-hidden="true" />{t("Agregar {n}", { n: issue.dep })}</button>
            {:else if issue?.kind === "half"}
              <button onclick={() => move(m, "both")}><Plus size={16} aria-hidden="true" />{t(issue.lacks === "server" ? "Agregar al servidor" : "Agregar a la instancia")}</button>
            {:else if issue?.kind === "update" && update}
              <button class="num" onclick={() => store.update(m)}><ArrowUp size={16} aria-hidden="true" />{t("Actualizar a {n}", { n: update.number })}{#if update.beta}<span class="warn">beta</span>{/if}</button>
            {/if}
            {#if edited}
              <span class="will accent"><CircleDashed size={16} aria-hidden="true" />{t("Configs editadas")}</span>
              <button class="icon quiet" aria-label={t("Descartar las configs editadas")} title={t("Descartar")} onclick={() => store.dropEdits(m)}><X size={16} aria-hidden="true" /></button>
            {/if}
            {#if !pending && usedBy.length === 0}
              <button class="icon quiet" aria-label={t("Quitar {n}", { n: m.name })} title={t("Quitar")} onclick={() => store.set(m.id, { kind: "remove" })}><Trash2 size={16} aria-hidden="true" /></button>
            {/if}
          </div>
        </header>

        {#if issue && issue.kind !== "update" && !pending}
          <p class="note" class:bad={issue.kind === "missing"} class:warn={issue.kind !== "missing"}>
            <TriangleAlert size={16} aria-hidden="true" />
            {#if issue.kind === "missing"}{t("Necesita {n} y no está.", { n: m.missing.join(", ") })}
            {:else if issue.kind === "differs"}{t("Servidor e instancia tienen versiones distintas. Elige cuál queda.")}
            {:else}{t(issue.lacks === "server" ? "Debe estar en los dos lados y falta en el servidor." : "Debe estar en los dos lados y falta en la instancia.")}{/if}
          </p>
        {/if}

        <div class="facts" class:single={store.plugins}>
          <dl>
            {#if store.plugins}
              <dt>{t("Versión")}</dt>
              <dd class="num selectable">{m.server?.version || m.server?.file}</dd>
            {:else}
              <dt><label for="side">{t("Instalar en")}</label></dt>
              <dd>
                <select id="side" value={side} disabled={!store.instance || (pending && pending.kind !== "side")} onchange={(e) => move(m, e.currentTarget.value as Side)}>
                  {#each Object.keys(SIDES) as value (value)}<option {value}>{sideName(value as Side)}</option>{/each}
                </select>
              </dd>
            {/if}
            {#if needs.length > 0}
              <dt>{t("Dependencias")}</dt>
              <dd>{#each needs as x, i (x.id)}<button class="link" onclick={() => store.select(x.id)}>{x.name}</button>{i < needs.length - 1 ? ", " : ""}{/each}</dd>
            {/if}
            {#if usedBy.length > 0}
              <dt>{t(usedBy.length > 1 ? "Requerido por" : "Requerido por")}</dt>
              <dd>{#each usedBy as x, i (x.id)}<button class="link" onclick={() => store.select(x.id)}>{x.name}</button>{i < usedBy.length - 1 ? ", " : ""}{/each}</dd>
            {/if}
          </dl>
          {#if !store.plugins}
            <div>
              {@render version(m, "server", t("Servidor"))}
              {#if store.instance}{@render version(m, "instance", t("Instancia"))}{/if}
            </div>
          {/if}
        </div>

        {#if m.configs.length > 0}
          <ConfigEditor configs={m.configs} />
        {:else}
          <p class="soft">{t(store.plugins ? "Este plugin no tiene configs o aún no las creó: arranca el servidor una vez." : "Este mod no tiene configs.")}</p>
        {/if}
      </div>
    {/key}
  {/if}
</main>

<style>
  main { min-height: 0; overflow-y: auto; }
  .sheet { padding: 20px 26px 32px; max-width: 860px; }
  header { display: flex; gap: 14px; align-items: center; flex-wrap: wrap; }
  .acts { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; justify-content: flex-end; }
  .will { display: inline-flex; gap: 6px; align-items: center; }
  .note { display: flex; gap: 8px; align-items: center; padding-top: 14px; }
  .facts { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 270px); gap: 10px 36px; padding: 16px 0 18px; }
  dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 8px 12px; align-items: baseline; }
  dt { color: var(--soft); }
  dl select { width: 100%; }
  select:disabled { color: var(--soft); }
  .version { display: flex; gap: 8px; align-items: center; min-height: 34px; overflow-wrap: anywhere; }
  .version .soft { width: 66px; flex: none; }
  .facts.single { grid-template-columns: minmax(0, 1fr); }
  @media (max-width: 900px) { .facts { grid-template-columns: minmax(0, 1fr); } }
</style>
