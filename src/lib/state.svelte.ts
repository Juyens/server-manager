import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { tick } from "svelte";

import {
  api,
  type Cause,
  type Change,
  type ConfigRef,
  type Document,
  type Failure,
  type Hit,
  type Mod,
  type Online,
  type Pack,
  type Root,
  type Scalar,
  type Settings,
  type Side,
  type Status,
} from "./api";
import { failure, plural } from "./words";

export type View = "mods" | "console" | "settings";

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

export type Dialog = "add" | "stop" | "apply" | "close" | null;

const LOG_LIMIT = 2000;
const NOTHING: Online = { updates: {}, both: [], projects: {} };

export const fileKey = (at: ConfigRef) => `${at.root}:${at.file}`;
export const fieldKey = (f: { section: string; key: string }) => `${f.section}\n${f.key}`;

class Store {
  ready = $state(false);
  settings = $state<Settings>({ server: null, instance: null, memory_mb: 4096, java: null, beta: false });
  instances = $state<string[]>([]);
  pack = $state.raw<Pack | null>(null);
  online = $state.raw<Online>(NOTHING);
  icons = $state.raw<Record<string, string>>({});
  offline = $state(false);

  view = $state<View>("mods");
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
  failed = $state<Cause | null>(null);

  status = $state<Status>({ phase: "stopped", players: [], cause: null });
  log = $state<string[]>([]);

  toast = $state<{ text: string; undo: boolean } | null>(null);
  #toastTimer: ReturnType<typeof setTimeout> | undefined;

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
    await listen<string>("server-line", (e) => {
      this.log.push(e.payload);

      if (this.log.length > LOG_LIMIT) {
        this.log.splice(0, this.log.length - LOG_LIMIT);
      }
    });
    await listen<Status>("server-status", (e) => (this.status = e.payload));
    await listen<string>("apply-step", (e) => {
      if (this.step !== null) this.step = e.payload;
    });
    await listen("close-blocked", () => (this.dialog = "close"));

    const { settings, instances } = await api.settings();
    this.settings = settings;
    this.instances = instances;
    const { status, lines } = await api.serverLog();
    this.status = status;
    this.log = lines;

    if (settings.server) {
      await this.reload();
    }

    this.ready = true;

    // Jars change outside the app too: look again when it gets the focus back.
    await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused && this.pack && this.step === null) void this.refresh();
    });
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
    if (this.settings.instance && m.side !== "both" && this.online.both.includes(m.id)) {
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
    this.failed = null;
    this.pending[id] = change;
  }

  drop(id: string) {
    this.failed = null;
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
    this.failed = null;
    if (edit.text === null && Object.keys(edit.fields).length === 0) delete this.edits[file];
    else this.edits[file] = edit;
  }

  dropEdits(m: Mod) {
    for (const c of m.configs) delete this.edits[fileKey(c)];
  }

  dropAll() {
    this.pending = {};
    this.edits = {};
    this.failed = null;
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
      await this.run(() => api.stopServer());
      if (!(await this.#stopped())) return;
    }

    const n = this.count;
    this.failed = null;
    this.step = "download";

    try {
      const result = await api.apply($state.snapshot(this.changes()) as Change[]);

      if (result.kind === "failed") {
        this.failed = result.cause;
        return;
      }

      this.dropAll();
      await this.reload();
      this.say(`${result.tried ? "La copia arrancó bien. " : ""}${plural(n, "cambio aplicado", "cambios aplicados")}.`, true);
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
    if (await this.run(() => api.startServer())) {
      this.log = [];
      this.view = "console";
    }
  }

  async acceptEula() {
    if (await this.run(() => api.acceptEula())) this.failed = null;
  }

  async stopServer() {
    if (this.status.players.length > 0 && this.dialog !== "stop") {
      this.dialog = "stop";
      return;
    }

    this.dialog = null;
    await this.run(() => api.stopServer());
  }

  async export() {
    await this.run(async () => {
      const n = await api.export();
      if (n !== null) this.say(`Pack guardado con ${plural(n, "mod", "mods")}.`);
    });
  }

  async save(next: Settings) {
    return this.run(async () => {
      const moved = next.server !== this.settings.server || next.instance !== this.settings.instance;
      const online = moved || next.beta !== this.settings.beta;
      await api.saveSettings($state.snapshot(next) as Settings);
      this.settings = next;

      if (moved) {
        this.dropAll();
        this.selected = null;
        this.online = NOTHING;
        await this.reload();
      } else if (online) {
        await this.check();
      }
    });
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

  say(text: string, undo = false) {
    clearTimeout(this.#toastTimer);
    this.toast = { text, undo };
    this.#toastTimer = setTimeout(() => (this.toast = null), undo ? 15000 : 6000);
  }
}

export const store = new Store();
