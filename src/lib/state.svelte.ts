import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { tick } from "svelte";

import {
  api,
  type Change,
  type ConfigRef,
  type Document,
  type Failure,
  type Hit,
  type Item,
  type Mod,
  type NetworkView,
  type Newer,
  type Online,
  type Pack,
  type Root,
  type Scalar,
  type Settings,
  type Side,
  type Status,
} from "./api";
import { t } from "./i18n.svelte";
import { failure, plural, takesPlugins } from "./words";

export type View = "servers" | "mods" | "configs" | "network" | "console" | "settings";

/** What one mod is waiting to have done to it. */
export type Pending =
  | { kind: "update"; version: string; number: string }
  | { kind: "match"; keep: Root; number: string }
  | { kind: "add"; project: string; side: Side; title: string; icon: string | null }
  | { kind: "remove" }
  | { kind: "side"; side: Side };

export type Issue =
  | { kind: "missing"; dep: string }
  | { kind: "differs" }
  | { kind: "half"; lacks: Root }
  | { kind: "update" };

export interface FileEdit {
  at: ConfigRef;
  /** Fields by section and key, or the whole text. */
  fields: Record<string, { section: string; key: string; value: Scalar }>;
  text: string | null;
}

export type Dialog =
  | "add"
  | "stop"
  | "apply"
  | "close"
  | "create-server"
  | "create-network"
  | "member"
  | "forget"
  | "unshare"
  | "delete"
  | "reinstall"
  | "unknown"
  | "update"
  | null;

const LOG_LIMIT = 2000;
const NOTHING: Online = { updates: {}, both: [], projects: {}, icons: {} };
const STOPPED: Status = { phase: "stopped", players: [], cause: null };

export const fileKey = (at: ConfigRef) => `${at.root}:${at.top ? "/" : ""}${at.file}`;
export const fieldKey = (f: { section: string; key: string }) => `${f.section}\n${f.key}`;

class Store {
  ready = $state(false);
  settings = $state<Settings>({ servers: [], current: null, memory_mb: 4096, java: null, beta: false });
  instances = $state<string[]>([]);
  library = $state.raw<Item[]>([]);
  /** How each server the app started is doing, by folder. */
  statuses = $state<Record<string, Status>>({});
  /** What a server being created is doing. */
  making = $state<{ name: string; step: string } | null>(null);
  /** The open proxy's network, while it is open. */
  net = $state.raw<NetworkView | null>(null);
  /** The server a confirmation is about, when it is not the open one. */
  target = $state<string | null>(null);
  /** The server getting what its manifest lists. */
  installing = $state<string | null>(null);
  /** Jars no source knows, after making a manifest. */
  unknown = $state<string[]>([]);
  loading = $state(false);
  pack = $state.raw<Pack | null>(null);
  online = $state.raw<Online>(NOTHING);
  icons = $state.raw<Record<string, string>>({});
  offline = $state(false);

  view = $state<View>("servers");
  selected = $state<string | null>(null);
  query = $state("");
  dialog = $state<Dialog>(null);
  addQuery = $state("");
  /** Where an addition goes when a mod that needs it decides. */
  addSide = $state<Side | null>(null);

  pending = $state<Record<string, Pending>>({});
  edits = $state<Record<string, FileEdit>>({});
  /** The step being applied, while it is. */
  step = $state<string | null>(null);

  /** This version of the app, and a newer one if there is. */
  version = $state("");
  newer = $state<Newer | null>(null);
  updating = $state(false);

  log = $state<string[]>([]);

  toast = $state<{ text: string; undo: boolean } | null>(null);
  #toastTimer: ReturnType<typeof setTimeout> | undefined;

  path = $derived(this.settings.current);
  item = $derived(this.library.find((i) => i.path === this.path) ?? null);
  status = $derived((this.path && this.statuses[this.path]) || STOPPED);
  instance = $derived(this.settings.servers.find((e) => e.path === this.path)?.instance ?? null);
  plugins = $derived(takesPlugins(this.pack?.info.platform ?? this.item?.info?.platform));
  proxy = $derived(this.pack?.info.platform === "velocity");
  mods = $derived(this.pack?.mods ?? []);
  live = $derived(["starting", "running", "stopping"].includes(this.status.phase));
  count = $derived(Object.keys(this.pending).length + Object.keys(this.edits).length);
  current = $derived(this.mods.find((m) => m.id === this.selected) ?? null);
  issues = $derived(new Map(this.mods.map((m) => [m.id, this.#issue(m)])));
  updatable = $derived(this.mods.filter((m) => this.issues.get(m.id)?.kind === "update" && !this.pending[m.id]));

  /** Mods that need attention first, then the rest, each in name order. */
  groups = $derived.by(() => {
    const text = this.query.trim().toLowerCase();
    const found = this.mods.filter((m) => m.name.toLowerCase().includes(text) || m.id.includes(text));
    const wanting = (m: Mod) => this.issues.get(m.id) != null || this.touched(m);

    return { attention: found.filter(wanting), fine: found.filter((m) => !wanting(m)) };
  });

  additions = $derived(
    Object.entries(this.pending).flatMap(([id, p]) => (p.kind === "add" ? [{ id, ...p }] : [])),
  );

  async start() {
    await listen<{ server: string; line: string }>("server-line", (e) => {
      if (e.payload.server !== this.path) return;
      this.log.push(e.payload.line);

      if (this.log.length > LOG_LIMIT) {
        this.log.splice(0, this.log.length - LOG_LIMIT);
      }
    });
    await listen<{ server: string; status: Status }>("server-status", (e) => {
      const { server, status } = e.payload;
      const was = this.statuses[server]?.phase;
      this.statuses[server] = status;
      if (was !== status.phase) this.library = this.library.map((i) => (i.path === server ? { ...i, phase: status.phase } : i));
    });
    await listen<{ name: string; step: string }>("create-step", (e) => (this.making = e.payload));
    await listen<string>("apply-step", (e) => {
      if (this.step !== null) this.step = e.payload;
    });
    await listen("close-blocked", () => (this.dialog = "close"));

    const { settings, instances, library } = await api.settings();
    this.settings = settings;
    this.instances = instances;
    this.library = library;
    this.ready = true;
    void api.version().then((v) => (this.version = v));
    void this.checkUpdate(false);

    if (settings.current && this.item?.info) {
      this.view = this.item.info.platform === "velocity" ? "network" : "mods";
      await this.#enter();
    }

    // Jars change outside the app too: look again when it gets the focus back.
    await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused && this.pack && this.step === null) void this.refresh();
    });
  }

  /** Open another server in the window. */
  async open(path: string, view: View = "mods", again = false) {
    if (this.step !== null) return;

    // Unapplied changes stay when it is the same server.
    if (path === this.path && this.pack && !again) {
      this.view = view;
      return;
    }

    if (path !== this.path && this.count > 0) {
      this.say(t("Aplica o descarta los cambios de este servidor antes de abrir otro."));
      return;
    }

    if (path !== this.path) {
      try {
        this.settings = await api.select(path);
      } catch (e) {
        this.say(failure(e));
        return;
      }
    }

    this.view = view;
    await this.#enter();
  }

  /** Start over with the server the settings point at. */
  async #enter() {
    this.dropAll();
    this.selected = null;
    this.query = "";
    this.pack = null;
    this.online = NOTHING;
    this.icons = {};
    this.offline = false;
    this.net = null;
    this.log = [];
    const path = this.path;
    if (!path) return;
    this.loading = true;

    try {
      const { status, lines } = await api.serverLog(path);
      this.statuses[path] = status;
      this.log = lines;
      await this.reload();
      if (this.proxy) await this.loadNetwork();
    } finally {
      this.loading = false;
    }
  }

  async loadNetwork() {
    if (!this.path || !this.proxy) return;

    try {
      this.net = await api.network(this.path);
    } catch (e) {
      this.say(failure(e));
    }
  }

  /** Change the network and show how it is after. */
  async network(change: (proxy: string) => Promise<NetworkView>) {
    const proxy = this.path;
    if (!proxy) return false;

    return this.run(async () => {
      this.net = await change(proxy);
      await this.refreshLibrary();
    });
  }

  async refreshLibrary() {
    this.library = await api.library();
  }

  /** Read everything again, from disk and then from Modrinth. */
  async reload() {
    try {
      this.pack = await api.load();
    } catch (e) {
      this.pack = null;
      this.say(failure(e));
      return;
    }

    this.#settle();
    void api.icons().then((icons) => (this.icons = icons));
    await this.check();
  }

  async check() {
    try {
      this.online = await api.online();
      this.offline = false;
    } catch (e) {
      this.offline = (e as Failure).code === "offline";
      if (!this.offline) this.say(failure(e));
    }
  }

  /** Cheaper than a reload: only look online when the jars are different. */
  async refresh() {
    const before = this.#jars();

    try {
      this.pack = await api.load();
    } catch {
      return;
    }

    this.#settle();

    if (this.#jars() !== before || this.offline) {
      void api.icons().then((icons) => (this.icons = icons));
      await this.check();
    }
  }

  #jars() {
    return this.mods.map((m) => `${m.id}${m.server?.sha512}${m.instance?.sha512}`).join();
  }

  /** Forget changes to mods that are not there any more, and keep one selected. */
  #settle() {
    for (const [id, p] of Object.entries(this.pending)) {
      if (p.kind !== "add" && !this.mods.some((m) => m.id === id)) delete this.pending[id];
    }

    if (!this.mods.some((m) => m.id === this.selected)) {
      this.selected = (this.groups.attention[0] ?? this.groups.fine[0])?.id ?? null;
    }
  }

  #issue(m: Mod): Issue | null {
    const dep = m.missing[0];

    if (dep) return { kind: "missing", dep };
    if (m.server && m.instance && m.server.sha512 !== m.instance.sha512 && m.server.version !== m.instance.version) {
      return { kind: "differs" };
    }
    if (this.instance && m.side !== "both" && this.online.both.includes(m.id)) {
      return { kind: "half", lacks: m.side === "server" ? "instance" : "server" };
    }
    if (this.online.updates[m.id]) return { kind: "update" };

    return null;
  }

  touched(m: Mod) {
    return this.pending[m.id] != null || m.configs.some((c) => this.edits[fileKey(c)]);
  }

  nameOf = (id: string) => this.mods.find((m) => m.id === id)?.name ?? id;

  async select(id: string) {
    this.selected = id;
    this.view = "mods";
    await tick();
    const row = document.querySelector<HTMLElement>(`[data-mod="${CSS.escape(id)}"]`);
    row?.focus({ preventScroll: true });
    row?.scrollIntoView({ block: "nearest" });
  }

  set(id: string, change: Pending) {
    if (this.step !== null) return;
    this.pending[id] = change;
  }

  drop(id: string) {
    delete this.pending[id];
  }

  update(m: Mod) {
    const u = this.online.updates[m.id];
    if (u) this.set(m.id, { kind: "update", version: u.version, number: u.number });
  }

  updateAll() {
    for (const m of this.updatable) this.update(m);
  }

  add(hit: Hit) {
    this.set(`+${hit.project}`, { kind: "add", project: hit.project, side: this.addSide ?? hit.side, title: hit.title, icon: hit.icon });
    this.dialog = null;
  }

  installed(project: string) {
    return project in this.online.projects || `+${project}` in this.pending;
  }

  findOnModrinth(text: string, side: Side | null = null) {
    this.addQuery = text;
    this.addSide = side;
    this.dialog = "add";
  }

  edit(at: ConfigRef, doc: Document, index: number, value: Scalar) {
    const field = doc.fields[index];
    if (!field || this.step !== null) return;
    const file = fileKey(at);
    const next = this.edits[file] ?? { at, fields: {}, text: null };
    const { section, key } = field;

    if (value === field.value) delete next.fields[fieldKey(field)];
    else next.fields[fieldKey(field)] = { section, key, value };

    this.#keep(file, next);
  }

  editText(at: ConfigRef, doc: Document, text: string) {
    if (this.step !== null) return;
    this.#keep(fileKey(at), { at, fields: {}, text: text === doc.text ? null : text });
  }

  #keep(file: string, edit: FileEdit) {
    if (edit.text === null && Object.keys(edit.fields).length === 0) delete this.edits[file];
    else this.edits[file] = edit;
  }

  dropEdits(m: Mod) {
    for (const c of m.configs) delete this.edits[fileKey(c)];
  }

  dropAll() {
    this.pending = {};
    this.edits = {};
  }

  changes(): Change[] {
    const list: Change[] = [];

    for (const [id, p] of Object.entries(this.pending)) {
      if (p.kind === "update") list.push({ kind: "update", id, version: p.version });
      else if (p.kind === "match") list.push({ kind: "match", id, keep: p.keep });
      else if (p.kind === "add") list.push({ kind: "add", project: p.project, side: p.side });
      else if (p.kind === "side") list.push({ kind: "side", id, side: p.side });
      else list.push({ kind: "remove", id });
    }

    for (const e of Object.values(this.edits)) {
      list.push({
        kind: "config",
        at: e.at,
        edit: e.text === null ? { kind: "fields", values: Object.values(e.fields) } : { kind: "text", text: e.text },
      });
    }

    return list;
  }

  async apply() {
    if (this.live) {
      if (this.status.players.length > 0 && this.dialog !== "apply") {
        this.dialog = "apply";
        return;
      }

      this.dialog = null;
      await this.run(() => api.stopServer(this.path!));
      if (!(await this.#stopped())) return;
    }

    const n = this.count;
    this.step = "download";

    try {
      await api.apply($state.snapshot(this.changes()) as Change[]);

      this.dropAll();
      await this.reload();
      // Its manifest may have changed with it.
      await this.refreshLibrary();
      this.say(`${plural(n, "cambio aplicado", "cambios aplicados")}.`, true);
    } catch (e) {
      this.say(failure(e));
      if ((e as Failure).code === "stale") await this.reload();
    } finally {
      this.step = null;
    }
  }

  async #stopped() {
    while (this.live) await new Promise((done) => setTimeout(done, 200));

    return this.status.phase === "stopped";
  }

  async undo() {
    this.toast = null;
    await this.run(async () => {
      await api.undo();
      await this.reload();
    });
  }

  async startServer() {
    const path = this.path;
    if (!path) return;

    // A proxy alone lets nobody play: start the servers behind it too.
    if (await this.run(() => (this.proxy ? api.startNetwork(path) : api.startServer(path)))) {
      this.log = [];
      if (this.view !== "network") this.view = "console";
    }
  }

  async acceptEula() {
    await this.run(() => api.acceptEula(this.path!));
  }

  async stopServer() {
    if (this.status.players.length > 0 && this.dialog !== "stop") {
      this.dialog = "stop";
      return;
    }

    this.dialog = null;
    const path = this.path!;
    await this.run(() => (this.proxy ? api.stopNetwork(path) : api.stopServer(path)));
  }

  async export() {
    await this.run(async () => {
      const n = await api.export();
      if (n !== null) this.say(t("Pack guardado con {n}.", { n: plural(n, "mod", "mods") }));
    });
  }

  async save(next: { memory_mb: number; java: string | null; beta: boolean }) {
    return this.run(async () => {
      const online = next.beta !== this.settings.beta;
      this.settings = await api.saveSettings({ memoryMb: next.memory_mb, java: next.java, beta: next.beta });
      if (online) await this.check();
    });
  }

  async setInstance(instance: string | null) {
    return this.run(async () => {
      this.settings = await api.setInstance(instance);
      await this.#enter();
    });
  }

  askForget(path: string) {
    this.target = path;
    this.dialog = "forget";
  }

  async forget(path = this.target ?? this.path) {
    this.dialog = null;
    this.target = null;
    if (path) await this.run(async () => this.settled(await api.forget(path), "servers"));
  }

  /** Keep this server's list in manager.manifest.json, and its jars out of git. */
  async share() {
    const path = this.path;
    if (!path) return;

    await this.run(async () => {
      const { listed, unknown } = await api.share(path);
      await this.refreshLibrary();

      if (unknown.length > 0) {
        this.unknown = unknown;
        this.dialog = "unknown";
      } else {
        this.say(t("{n} en manager.manifest.json.", { n: plural(listed, "queda anotado", "quedan anotados") }));
      }
    });
  }

  async unshare(confirm: string) {
    const path = this.path;
    this.dialog = null;
    if (!path) return;

    if (await this.run(() => api.unshare(path, confirm))) {
      await this.refreshLibrary();
      this.say(t("manager.manifest.json se borró. Este servidor ya no se prepara para GitHub."));
    }
  }

  /** Get what a server's manifest lists and its folder lacks. */
  async installShared(path: string) {
    if (this.installing) return;
    this.installing = path;
    this.making = null;

    try {
      await api.installShared(path);
      await this.refreshLibrary();
      await this.open(path, "mods", true);
      this.say(t("Se instaló todo lo de manager.manifest.json."));
    } catch (e) {
      this.say(failure(e));
    } finally {
      this.installing = null;
      this.making = null;
    }
  }

  async deleteServer(confirm: string) {
    const path = this.path;
    this.dialog = null;
    if (!path) return;

    if (await this.run(async () => this.settled(await api.deleteServer(path, confirm), "servers"))) {
      this.say(t("La carpeta del servidor se fue a la Papelera."));
    }
  }

  /** The settings changed on the other side: show where they point now. */
  async settled(settings: Settings, view: View = "mods") {
    this.settings = settings;
    await this.refreshLibrary();

    if (settings.current) {
      await this.open(settings.current, view, true);
    } else {
      // Nothing is open any more: nothing of the last server stays on screen.
      this.view = "servers";
      await this.#enter();
    }
  }

  /** Do something that may fail, saying why when it does. */
  async run(task: () => Promise<void>): Promise<boolean> {
    try {
      await task();
      return true;
    } catch (e) {
      this.say(failure(e));
      return false;
    }
  }

  /** Look for a newer version; only a check the user asked for says when there is none. */
  async checkUpdate(asked: boolean) {
    try {
      this.newer = await api.checkUpdate();
    } catch (e) {
      // Without a network the app works as it is; the next start looks again.
      if (asked) this.say(failure(e));
      return;
    }

    if (this.newer && this.dialog === null) this.dialog = "update";
    else if (!this.newer && asked) this.say(t("Ya tienes la última versión."));
  }

  async installUpdate() {
    this.dialog = null;
    this.updating = true;
    // When it works the app closes and opens again in the new version.
    await this.run(() => api.installUpdate());
    this.updating = false;
  }

  say(text: string, undo = false) {
    clearTimeout(this.#toastTimer);
    this.toast = { text, undo };
    this.#toastTimer = setTimeout(() => (this.toast = null), undo ? 15000 : 6000);
  }
}

export const store = new Store();
