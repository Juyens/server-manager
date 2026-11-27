<script lang="ts">
  import { onMount } from "svelte";

  import AddDialog from "./lib/AddDialog.svelte";
  import ApplyBar from "./lib/ApplyBar.svelte";
  import Confirm from "./lib/Confirm.svelte";
  import Console from "./lib/Console.svelte";
  import CreateDialog from "./lib/CreateDialog.svelte";
  import Library from "./lib/Library.svelte";
  import MemberDialog from "./lib/MemberDialog.svelte";
  import ModList from "./lib/ModList.svelte";
  import ModSheet from "./lib/ModSheet.svelte";
  import Network from "./lib/Network.svelte";
  import Rail from "./lib/Rail.svelte";
  import SettingsView from "./lib/Settings.svelte";
  import TypedConfirm from "./lib/TypedConfirm.svelte";
  import { api } from "./lib/api";
  import { store } from "./lib/state.svelte";
  import { last, plural } from "./lib/words";

  // Forgetting can be about any server of the list; the rest, about the open one.
  const forgetting = $derived(last(store.target ?? store.path ?? ""));
  const named = $derived(last(store.path ?? ""));

  onMount(() => void store.start());

  const players = $derived(plural(store.status.players.length, "jugador conectado", "jugadores conectados"));
</script>

{#if store.ready}
  <div class="app">
    <Rail />
    <div class="body" class:mail={store.view === "mods" && store.pack}>
      {#if store.view === "settings"}
        <SettingsView />
      {:else if store.view === "servers" || (!store.pack && !store.loading)}
        <Library />
      {:else if !store.pack}
        <div></div>
      {:else if store.view === "mods"}
        <ModList />
        <ModSheet />
      {:else if store.view === "network"}
        <Network />
      {:else}
        <Console />
      {/if}
    </div>
    <ApplyBar />
  </div>
{/if}

{#if store.dialog === "add"}
  <AddDialog />
{:else if store.dialog === "create-server" || store.dialog === "create-network"}
  <CreateDialog network={store.dialog === "create-network"} />
{:else if store.dialog === "member"}
  <MemberDialog />
{:else if store.dialog === "forget"}
  <Confirm
    title={`¿Quitar ${forgetting} de la lista?`}
    text="La carpeta y el mundo se quedan como están. Puedes volver a agregarla cuando quieras."
    no="Dejarlo"
    yes="Quitar de la lista"
    onyes={() => void store.forget()}
  />
{:else if store.dialog === "unshare"}
  <TypedConfirm
    title="¿Dejar de preparar para GitHub?"
    text="Se borra align.json y las reglas del .gitignore que puso la app. Quien clone el repositorio ya no podrá instalar los mods y plugins en un paso, y los .jar dejan de quedar fuera del repositorio."
    name={named}
    yes="Dejar de preparar"
    onyes={(typed) => void store.unshare(typed)}
  />
{:else if store.dialog === "delete"}
  <TypedConfirm
    title={`¿Eliminar ${named}?`}
    text="La carpeta entera, con el mundo, las configs y los mods o plugins, se va a la Papelera de Windows y el servidor sale de la lista."
    name={named}
    yes="Eliminar servidor"
    onyes={(typed) => void store.deleteServer(typed)}
  />
{:else if store.dialog === "unknown"}
  <Confirm
    title="Algunos no están en Modrinth ni en Hangar"
    text={`No quedan en align.json, así que se suben al repositorio tal cual: ${store.unknown.join(", ")}.`}
    no="Entendido"
    yes=""
    onyes={() => (store.dialog = null)}
  />
{:else if store.dialog === "stop"}
  <Confirm title={`Hay ${players}`} text="El mundo se guarda antes de apagar." no="Dejarlo encendido" yes="Apagar y desconectar" onyes={() => store.stopServer()} />
{:else if store.dialog === "apply"}
  <Confirm title={`Hay ${players}`} text="Para cambiar mods hay que apagar el servidor." no="Ahora no" yes="Apagar y aplicar" onyes={() => store.apply()} />
{:else if store.dialog === "close"}
  <Confirm
    title={store.step !== null ? "Se están aplicando cambios" : "El servidor está encendido"}
    text={store.step !== null ? "Si cierras ahora se cancelan y no se cambia nada." : "El mundo se guarda antes de cerrar."}
    no="Seguir aquí"
    yes={store.step !== null ? "Cancelar y cerrar" : "Apagar y cerrar"}
    onyes={() => void store.run(() => api.quit())}
  />
{/if}

{#if store.toast}
  <div class="toast" role="status">
    <span>{store.toast.text}</span>
    {#if store.toast.undo}
      <button onclick={() => store.undo()}>Deshacer</button>
    {/if}
  </div>
{/if}

<style>
  .app { height: 100%; display: grid; grid-template-columns: 76px minmax(0, 1fr); grid-template-rows: minmax(0, 1fr) auto; }
  .body { min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr); }
  .body.mail { grid-template-columns: 300px minmax(0, 1fr); }
  .toast {
    position: fixed;
    left: 50%;
    bottom: 72px;
    transform: translateX(-50%);
    max-width: calc(100vw - 32px);
    min-height: 46px;
    padding: 6px 16px;
    display: flex;
    gap: 14px;
    align-items: center;
    background: var(--text);
    color: var(--bg);
    border-radius: 8px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.35);
    z-index: 9;
  }
  .toast button { background: transparent; color: inherit; border-color: currentColor; margin-right: -8px; }
  .toast button:hover { background: rgb(0 0 0 / 0.1); }
</style>
