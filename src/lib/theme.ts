import { getCurrentWindow } from "@tauri-apps/api/window";

/** Light or dark, or whatever Windows uses. */
export type Theme = "auto" | "light" | "dark";

const KEY = "theme";
const light = matchMedia("(prefers-color-scheme: light)");

export function savedTheme(): Theme {
  try {
    const theme = localStorage.getItem(KEY);
    return theme === "light" || theme === "dark" ? theme : "auto";
  } catch {
    return "auto";
  }
}

export function applyTheme(theme: Theme) {
  try {
    if (theme === "auto") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, theme);
  } catch {
    // Without storage the choice lasts until the window closes.
  }

  paint(theme);
  // The title bar follows too; null hands it back to Windows.
  void getCurrentWindow()
    .setTheme(theme === "auto" ? null : theme)
    .catch(() => {});
}

function paint(theme: Theme) {
  const isLight = theme === "light" || (theme === "auto" && light.matches);
  document.documentElement.dataset.theme = isLight ? "light" : "dark";
}

light.addEventListener("change", () => paint(savedTheme()));
