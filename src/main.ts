import { mount } from "svelte";

import App from "./App.svelte";
import "./app.css";
import { applyTheme, savedTheme } from "./lib/theme";

applyTheme(savedTheme());

// The webview's own menu (back, reload, print) has no place in an app. Text
// fields and selected text keep theirs, for copying and pasting.
addEventListener("contextmenu", (e) => {
  const inField = e.target instanceof Element && e.target.closest("input, textarea");
  if (!inField && !getSelection()?.toString()) e.preventDefault();
});

const target = document.getElementById("app");

if (target) {
  mount(App, { target });
}
