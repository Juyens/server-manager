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
}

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

export interface Pack {
  info: { name: string; launcher: string; minecraft: string; loader: string };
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

export type Applied = { kind: "done"; tried: boolean } | { kind: "failed"; cause: Cause };

export interface Settings {
  server: string | null;
  instance: string | null;
  memory_mb: number;
  java: string | null;
  beta: boolean;
}

export type Phase = "stopped" | "starting" | "running" | "stopping" | "crashed";

export interface Status {
  phase: Phase;
  players: string[];
  cause: Cause | null;
}

export interface Failure {
  code: string;
  detail: string;
}

export const api = {
  settings: () => invoke<{ settings: Settings; instances: string[] }>("settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  pickFolder: () => invoke<string | null>("pick_folder"),
  pickJava: () => invoke<string | null>("pick_java"),
  load: () => invoke<Pack>("load"),
  online: () => invoke<Online>("online"),
  icons: () => invoke<Record<string, string>>("icons"),
  openConfig: (at: ConfigRef) => invoke<Document>("open_config", { at }),
  search: (text: string) => invoke<Hit[]>("search", { text }),
  apply: (changes: Change[]) => invoke<Applied>("apply", { changes }),
  cancel: () => invoke<void>("cancel"),
  undo: () => invoke<void>("undo"),
  export: () => invoke<number | null>("export"),
  startServer: () => invoke<void>("start_server"),
  acceptEula: () => invoke<void>("accept_eula"),
  stopServer: () => invoke<void>("stop_server"),
  send: (command: string) => invoke<void>("send_command", { command }),
  serverLog: () => invoke<{ status: Status; lines: string[] }>("server_log"),
  quit: () => invoke<void>("quit"),
};
