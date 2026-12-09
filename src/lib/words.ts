import type { Cause, Failure, Platform, ServerInfo, Side } from "./api";
import { t } from "./i18n.svelte";

export const SIDES: Record<Side, string> = {
  both: "Servidor e instancia",
  client: "Solo instancia",
  server: "Solo servidor",
};

/** Where a mod goes, in the chosen language. */
export const side = (s: Side) => t(SIDES[s]);

export const PLATFORMS: Record<Platform, string> = {
  paper: "Paper",
  purpur: "Purpur",
  folia: "Folia",
  fabric: "Fabric",
  neo_forge: "NeoForge",
  forge: "Forge",
  velocity: "Velocity",
};

/** Game servers the app can make, with what each takes. */
export const KINDS: [Platform, string][] = [
  ["paper", "plugins"],
  ["purpur", "plugins"],
  ["folia", "plugins, muchos núcleos"],
  ["fabric", "mods"],
  ["neo_forge", "mods"],
  ["forge", "mods"],
];

/** What making a server is doing, by the step the app reports. */
export const STEPS: Record<string, string> = {
  download: "Descargando",
  install: "Instalando",
  first_start: "Arrancando una vez para crear sus archivos",
};

/** Servers that load plugins instead of mods. */
export const takesPlugins = (p: Platform | undefined) => p === "paper" || p === "purpur" || p === "folia" || p === "velocity";

/** "Paper 26.2", or the proxy's own version. */
export const describe = (info: ServerInfo | null) =>
  info ? `${PLATFORMS[info.platform]} ${info.minecraft || info.loader}`.trim() : t("Ya no está en su carpeta");

export const last = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** "3 cambios aplicados": the count, then the words for one or many, translated. */
export const plural = (n: number, one: string, many: string) => `${n} ${t(n === 1 ? one : many)}`;

/** Turn a key from a config file into something to read. */
export function human(key: string): string {
  const text = key
    .replace(/[_.-]+/g, " ")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .trim()
    .toLowerCase();

  return text ? text.charAt(0).toUpperCase() + text.slice(1) : key;
}

const FAILURES: Record<string, string> = {
  io: "No se pudo acceder a un archivo. {d}",
  file_in_use: "{d} está en uso. Cierra Minecraft y el servidor, y vuelve a intentarlo.",
  not_a_server: "En esa carpeta no hay un servidor de Paper, Purpur, Folia, Velocity, Fabric, Forge ni NeoForge.",
  not_an_instance: "Falta elegir una instancia de Modrinth App en Ajustes.",
  no_java: "Se necesita Java {d} y no se encontró. Elígelo en Ajustes.",
  offline: "No hay conexión a internet.",
  modrinth: "Un sitio de descargas no respondió bien. {d}",
  bad_download: "Se rechazó una descarga que no era la esperada: {d}",
  no_compatible_version: "No hay una versión para este servidor.",
  bad_link: "Ese enlace no es de Modrinth ni de Hangar.",
  server_running: "El servidor ya está encendido. Apágalo primero.",
  bad_config: "Ese valor no se puede guardar en el archivo. {d}",
  stale: "Los archivos cambiaron por fuera. Se volvieron a leer.",
  cancelled: "Cancelado. No se cambió nada.",
  not_started: "Ese servidor tiene que arrancar una vez antes (falta {d}).",
  unsupported: "Ese tipo de servidor no se puede unir a una network.",
  folder_not_empty: "La carpeta {d} ya tiene archivos. Elige otro nombre.",
  first_start: "El servidor se creó pero no terminó de arrancar. {d}",
  install: "El instalador falló. {d}",
  update: "No se pudo actualizar la app. {d}",
};

export function failure(e: unknown): string {
  const f = e as Failure;
  const text = FAILURES[f?.code];

  return text ? t(text, { d: f.detail ?? "" }).trim() : String(e);
}

export function explain(cause: Cause, name: (id: string) => string): string {
  switch (cause.kind) {
    case "needs":
      return cause.wrong_version
        ? t("{a} necesita otra versión de {b}.", { a: name(cause.id), b: name(cause.needs) })
        : t("{a} necesita {b}, que no está.", { a: name(cause.id), b: name(cause.needs) });
    case "conflict":
      return t("{a} no funciona junto a {b}.", { a: name(cause.id), b: name(cause.with) });
    case "broken":
      return t("{a} falló al cargar.", { a: name(cause.id) });
    case "eula":
      return t("Falta aceptar el EULA de Minecraft (aka.ms/MinecraftEULA).");
    case "timeout":
      return t("Pasaron 5 minutos y no terminó de arrancar.");
    case "unknown":
      return cause.line;
  }
}
