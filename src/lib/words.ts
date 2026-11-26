import type { Cause, Failure, Side } from "./api";

export const SIDES: Record<Side, string> = {
  both: "Servidor e instancia",
  client: "Solo instancia",
  server: "Solo servidor",
};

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
  not_a_server: () => "Esa carpeta no es un servidor de Fabric.",
  not_an_instance: () => "Falta elegir una instancia de Modrinth App en Ajustes.",
  no_java: (d) => `Se necesita Java ${d} y no se encontró. Elígelo en Ajustes.`,
  offline: () => "No hay conexión con Modrinth.",
  modrinth: (d) => `Modrinth no respondió bien. ${d}`,
  bad_download: (d) => `Se rechazó una descarga que no era la esperada: ${d}`,
  no_compatible_version: () => "No hay una versión para este servidor.",
  bad_link: () => "Ese enlace no es de un mod de Modrinth.",
  server_running: () => "El servidor ya está encendido. Apágalo primero.",
  bad_config: (d) => `Ese valor no se puede guardar en el archivo. ${d}`,
  stale: () => "Los archivos cambiaron por fuera. Se volvieron a leer.",
  cancelled: () => "Cancelado. No se cambió nada.",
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
