import { EN } from "./en";

/** Languages of the interface. Spanish is the one it is written in. */
export type Lang = "es" | "en";

const KEY = "lang";

function saved(): Lang {
  try {
    return localStorage.getItem(KEY) === "en" ? "en" : "es";
  } catch {
    return "es";
  }
}

export const i18n = $state({ lang: saved() });

export function setLang(lang: Lang) {
  i18n.lang = lang;
  document.documentElement.lang = lang;

  try {
    localStorage.setItem(KEY, lang);
  } catch {
    // Without storage the choice lasts until the window closes.
  }
}

/**
 * The text in the chosen language. The Spanish text is the key, with `{name}`
 * for each value put into it, so the interface reads as itself in the code.
 */
export function t(text: string, values: Record<string, string | number> = {}): string {
  const template = i18n.lang === "en" ? (EN[text] ?? text) : text;

  return template.replace(/\{(\w+)\}/g, (whole, key: string) => (key in values ? String(values[key]) : whole));
}

document.documentElement.lang = i18n.lang;
