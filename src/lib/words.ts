import type { Cause, Failure, Platform, ServerInfo, Side } from "./api";

export const SIDES: Record<Side, string> = {
  both: "Servidor e instancia",
  client: "Solo instancia",
  server: "Solo servidor",
};

export const PLATFORMS: Record<Platform, string> = {
  paper: "Paper",
  purpur: "Purpur",
  folia: "Folia",
  fabric: "Fabric",
  neo_forge: "NeoForge",
  forge: "Forge",
  velocity: "Velocity",
};

/** Servers that load plugins instead of mods. */
export const takesPlugins = (p: Platform | undefined) => p === "paper" || p === "purpur" || p === "folia" || p === "velocity";

/** "Paper 26.2", or the proxy's own version. */
export const describe = (info: ServerInfo | null) =>
  info ? `${PLATFORMS[info.platform]} ${info.minecraft || info.loader}`.trim() : "Ya no está en su carpeta";

export const last = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

export const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** Turn a key from a config file into something to read. */
export function human(key: string): string {
  const text = key
    .replace(/[_.-]+/g, " ")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .trim()
    .toLowerCase();

  return text ? text.charAt(0).toUpperCase() + text.slice(1) : key;
}

const FAILURES: Record<string, (detail: string) => string> = {
  io: (d) => `No se pudo acceder a un archivo. ${d}`,
  file_in_use: (d) => `${d} está en uso. Cierra Minecraft y el servidor, y vuelve a intentarlo.`,
  not_a_server: () => "En esa carpeta no hay un servidor de Paper, Purpur, Folia, Velocity, Fabric, Forge ni NeoForge.",
  not_an_instance: () => "Falta elegir una instancia de Modrinth App en Ajustes.",
  no_java: (d) => `Se necesita Java ${d} y no se encontró. Elígelo en Ajustes.`,
  offline: () => "No hay conexión a internet.",
  modrinth: (d) => `Un sitio de descargas no respondió bien. ${d}`,
  bad_download: (d) => `Se rechazó una descarga que no era la esperada: ${d}`,
  no_compatible_version: () => "No hay una versión para este servidor.",
  bad_link: () => "Ese enlace no es de Modrinth ni de Hangar.",
  server_running: () => "El servidor ya está encendido. Apágalo primero.",
  bad_config: (d) => `Ese valor no se puede guardar en el archivo. ${d}`,
  stale: () => "Los archivos cambiaron por fuera. Se volvieron a leer.",
  cancelled: () => "Cancelado. No se cambió nada.",
  not_started: (d) => `Ese servidor tiene que arrancar una vez antes (falta ${d}).`,
  unsupported: () => "Ese tipo de servidor no se puede unir a una network.",
  folder_not_empty: (d) => `La carpeta ${d} ya tiene archivos. Elige otro nombre.`,
  first_start: (d) => `El servidor se creó pero no terminó de arrancar. ${d}`,
  install: (d) => `El instalador falló. ${d}`,
};

export function failure(e: unknown): string {
  const f = e as Failure;

  return FAILURES[f?.code]?.(f.detail ?? "") ?? String(e);
}

export function explain(cause: Cause, name: (id: string) => string): string {
  switch (cause.kind) {
    case "needs":
      return cause.wrong_version
        ? `${name(cause.id)} necesita otra versión de ${name(cause.needs)}.`
        : `${name(cause.id)} necesita ${name(cause.needs)}, que no está.`;
    case "conflict":
      return `${name(cause.id)} no funciona junto a ${name(cause.with)}.`;
    case "broken":
      return `${name(cause.id)} falló al cargar.`;
    case "eula":
      return "Falta aceptar el EULA de Minecraft (aka.ms/MinecraftEULA).";
    case "timeout":
      return "Pasaron 5 minutos y no terminó de arrancar.";
    case "unknown":
      return cause.line;
  }
}
