import { invoke } from "@tauri-apps/api/core";

export type Root = "server" | "instance";
export type Side = "both" | "client" | "server";
export type Scalar = boolean | number | string;

export interface Placed {
  file: string;
  version: string;
  sha512: string;
}

export interface ConfigRef {
  root: Root;
  file: string;
  /** Under the server's own folder, like server.properties, not its config folder. */
  top?: boolean;
}

/** Garbage collector flags for a start script, as PaperMC's generator offers them. */
export type Tuning = "none" | "aikar" | "velocity";

export interface Mod {
  id: string;
  name: string;
  side: Side;
  server: Placed | null;
  instance: Placed | null;
  needs: string[];
  missing: string[];
  configs: ConfigRef[];
}

export type Platform = "fabric" | "forge" | "neo_forge" | "paper" | "purpur" | "folia" | "velocity";

export interface ServerInfo {
  name: string;
  platform: Platform;
  /** Empty for a proxy. */
  minecraft: string;
  loader: string;
}

export interface Pack {
  info: ServerInfo;
  mods: Mod[];
}

export interface Update {
  version: string;
  number: string;
  beta: boolean;
}

export interface Online {
  updates: Record<string, Update>;
  both: string[];
  projects: Record<string, string>;
  /** Pictures from the project pages, for jars without their own. */
  icons: Record<string, string>;
}

export interface Field {
  section: string;
  key: string;
  value: Scalar;
  hint: string;
}

export interface Document {
  text: string;
  fields: Field[];
}

export interface FieldValue {
  section: string;
  key: string;
  value: Scalar;
}

export type Edit = { kind: "fields"; values: FieldValue[] } | { kind: "text"; text: string };

export type Change =
  | { kind: "update"; id: string; version: string }
  | { kind: "match"; id: string; keep: Root }
  | { kind: "add"; project: string; side: Side }
  | { kind: "remove"; id: string }
  | { kind: "side"; id: string; side: Side }
  | { kind: "config"; at: ConfigRef; edit: Edit };

export interface Hit {
  project: string;
  title: string;
  icon: string | null;
  side: Side;
}

export type Cause =
  | { kind: "needs"; id: string; name: string; needs: string; wrong_version: boolean }
  | { kind: "conflict"; id: string; name: string; with: string }
  | { kind: "broken"; id: string }
  | { kind: "eula" }
  | { kind: "timeout" }
  | { kind: "unknown"; line: string };

export interface Entry {
  path: string;
  instance: string | null;
  /** Its own memory, or none to take the one for all. */
  memory_mb: number | null;
}

export interface Settings {
  servers: Entry[];
  current: string | null;
  memory_mb: number;
  java: string | null;
  beta: boolean;
}

/** One server in the app's list. */
export interface Item {
  path: string;
  name: string;
  /** Missing when the folder holds no server any more. */
  info: ServerInfo | null;
  port: number | null;
  phase: Phase;
  /** The proxy it is behind, when the app knows both. */
  proxy: string | null;
  /** Whether it lets a proxy in, this one or one elsewhere. */
  linked: boolean;
  /** Its manifest, when the folder keeps one. */
  shared: { platform: Platform; minecraft: string; missing: number } | null;
}

export type Phase = "stopped" | "starting" | "running" | "stopping" | "crashed";

export interface Status {
  phase: Phase;
  players: string[];
  cause: Cause | null;
}

export interface Member {
  name: string;
  address: string;
}

export interface Network {
  bind: string;
  online_mode: boolean;
  code: string;
  servers: Member[];
  order: string[];
}

export interface NetworkView {
  network: Network;
  members: (Member & { path: string | null; phase: Phase })[];
}

export interface Blueprint {
  platform: Platform;
  minecraft: string;
  folder: string;
  port: number;
  online_mode: boolean;
  eula: boolean;
}

export interface NewNetwork {
  parent: string;
  name: string;
  minecraft: string;
  port: number;
  servers: string[];
  online_mode: boolean;
  eula: boolean;
}

export type Join =
  | { kind: "new"; platform: Platform; minecraft: string; port: number; eula: boolean }
  | { kind: "existing"; path: string }
  | { kind: "remote"; address: string };

export interface Failure {
  code: string;
  detail: string;
}

/** A version of the app newer than the one running. */
export interface Newer {
  version: string;
  notes: string | null;
}

export const api = {
  settings: () => invoke<{ settings: Settings; instances: string[]; library: Item[] }>("settings"),
  library: () => invoke<Item[]>("library_list"),
  saveSettings: (s: { memoryMb: number; java: string | null; beta: boolean }) => invoke<Settings>("save_settings", s),
  setInstance: (instance: string | null) => invoke<Settings>("set_instance", { instance }),
  setMemory: (path: string, memoryMb: number | null) => invoke<Settings>("set_memory", { path, memoryMb }),
  select: (path: string) => invoke<Settings>("select", { path }),
  addFolder: (path: string, instance: string | null) => invoke<Settings>("add_folder", { path, instance }),
  forget: (path: string) => invoke<Settings>("forget", { path }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  share: (path: string) => invoke<{ listed: number; unknown: string[] }>("share", { path }),
  unshare: (path: string, confirm: string) => invoke<void>("unshare", { path, confirm }),
  installShared: (path: string) => invoke<void>("install_shared", { path }),
  deleteServer: (path: string, confirm: string) => invoke<Settings>("delete_server", { path, confirm }),
  reinstallServer: (path: string, plan: { platform: Platform; minecraft: string; keep_world: boolean }, confirm: string) =>
    invoke<Settings>("reinstall_server", { path, plan, confirm }),
  pickFolder: () => invoke<string | null>("pick_folder"),
  pickJava: () => invoke<string | null>("pick_java"),
  load: () => invoke<Pack>("load"),
  online: () => invoke<Online>("online"),
  icons: () => invoke<Record<string, string>>("icons"),
  serverFiles: () => invoke<ConfigRef[]>("server_files"),
  startScript: () => invoke<{ name: string | null; content: string | null; tuning: Tuning }>("start_script"),
  makeStartScript: (name: string, tuning: Tuning, restart: boolean) => invoke<string>("make_start_script", { name, tuning, restart }),
  saveStartScript: (old: string | null, name: string, content: string) => invoke<void>("save_start_script", { old, name, content }),
  openConfig: (at: ConfigRef) => invoke<Document>("open_config", { at }),
  search: (text: string) => invoke<Hit[]>("search", { text }),
  apply: (changes: Change[]) => invoke<void>("apply", { changes }),
  cancel: () => invoke<void>("cancel"),
  undo: () => invoke<void>("undo"),
  export: () => invoke<number | null>("export"),
  startServer: (path: string) => invoke<void>("start_server", { path }),
  stopServer: (path: string) => invoke<void>("stop_server", { path }),
  startNetwork: (proxy: string) => invoke<void>("start_network", { proxy }),
  stopNetwork: (proxy: string) => invoke<void>("stop_network", { proxy }),
  acceptEula: (path: string) => invoke<void>("accept_eula", { path }),
  send: (path: string, command: string) => invoke<void>("send_command", { path, command }),
  serverLog: (path: string) => invoke<{ status: Status; lines: string[] }>("server_log", { path }),
  versions: (platform: Platform) => invoke<string[]>("versions", { platform }),
  freePort: (from: number) => invoke<number>("free_port", { from }),
  createServer: (plan: Blueprint) => invoke<Settings>("create_server", { plan }),
  createNetwork: (plan: NewNetwork) => invoke<Settings>("create_network", { plan }),
  network: (proxy: string) => invoke<NetworkView>("network_view", { proxy }),
  networkAdd: (proxy: string, name: string, how: Join) => invoke<NetworkView>("network_add", { proxy, name, how }),
  networkRemove: (proxy: string, name: string) => invoke<NetworkView>("network_remove", { proxy, name }),
  networkPort: (proxy: string, name: string, port: number) => invoke<NetworkView>("network_port", { proxy, name, port }),
  setPort: (path: string, port: number) => invoke<void>("set_port", { path, port }),
  networkBind: (proxy: string, port: number) => invoke<NetworkView>("network_bind", { proxy, port }),
  networkOrder: (proxy: string, order: string[]) => invoke<NetworkView>("network_order", { proxy, order }),
  networkNewCode: (proxy: string) => invoke<NetworkView>("network_new_code", { proxy }),
  networkOnline: (proxy: string, onlineMode: boolean) => invoke<NetworkView>("network_online", { proxy, onlineMode }),
  joinWithCode: (code: string, onlineMode: boolean) => invoke<void>("join_with_code", { code, onlineMode }),
  quit: () => invoke<void>("quit"),
  version: () => invoke<string>("version"),
  checkUpdate: () => invoke<Newer | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
};
