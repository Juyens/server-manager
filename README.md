# All Shall Align

Manage Minecraft servers, their mods or plugins, and Velocity networks from one window.

- Paper, Purpur and Folia with plugins; Fabric, Forge and NeoForge with mods; Velocity as a proxy. The kind is read from the folder, nothing to set.
- Add, remove, and update plugins from Hangar and Modrinth, and mods from Modrinth, with their dependencies.
- For mods, keep a Modrinth App instance in step with the server: see what differs and choose which version stays.
- Edit configs as options, the server's own too (`server.properties`, `bukkit.yml`, `spigot.yml`, Paper's and Purpur's, `velocity.toml`). Only the value you change is rewritten: comments and order stay.
- Write a start script to run the server without the app, with the flags PaperMC's generator offers (Aikar's, Velocity's or none), auto-restart, and any name ending in `.bat`, `.cmd` or `.sh`. The app starts the server with the script's flags too.
- Try every change on a copy of the server before touching the real one. If the copy does not start, it says which mod or plugin is to blame.
- Create a server of any of those kinds, downloaded from its official source and checked against its hash.
- Create a network: a Velocity proxy with Paper servers behind it, already linked with modern forwarding.
- Manage a network: add servers (new, from a folder, or on another PC), take them out, change ports, choose where players land, start and stop everything at once.
- Join a server on another PC to a network with the network's code.
- Start any server and use its console, with memory of its own when several run at once. Export a `.mrpack` with what players need.

The interface is in Spanish or English, chosen in the settings. Every text is written in Spanish in the code and looked up in `src/lib/en.ts`; a text missing there shows in Spanish.

## Sharing a server through git

"Preparar para GitHub" in a server's settings writes `align.manifest.json` next to it: the server and its exact build, and every mod or plugin with the exact version and the source it comes from, Modrinth or Hangar. Hangar has no lookup by hash, so a jar is found there by its name and checked by its SHA-256. The app also keeps a block in `.gitignore` that leaves jars, worlds, logs and libraries out, and lets back in the jars no source knows, so the repository still holds them.

Someone who clones the repository adds the folder; the app sees `align.manifest.json` and installs the server and everything it lists in one step. The list follows every change applied in the app. Turning the option off, which asks for the server's name, deletes `align.manifest.json` and the app's block.

`config/paper-global.yml` holds the network code of a server behind a proxy; keep that repository private.

## Networks

The code a network shows is Velocity's forwarding secret. Servers on the same PC get it on their own and listen only on `127.0.0.1`, so nobody can skip the proxy. A server on another PC takes the code in its Network view; then the network adds it by `IP:port`. Fabric servers need the FabricProxy-Lite mod; Forge and NeoForge are not linked by the app.

## How a change is applied

1. New jars are downloaded and checked against their hash.
2. A copy of the server starts with the changes on, on a free local port and a fresh world with your datapacks. The world itself is neither copied nor touched.
3. If the copy starts, the files are replaced. If anything fails halfway, everything goes back.
4. The last change can be undone.

Mods that contact other services, like a Discord bridge, will also do it from the copy.

## Building

Needs Rust, Node.js, and the MSVC build tools.

```powershell
npm install
```

```powershell
npx tauri build --no-bundle
```

The result is `target\release\server-mod-manager.exe`. It uses the WebView2 that comes with Windows 11.

## Layout

- `core/`: the logic, with no window attached. `cargo test` covers it.
- `src-tauri/`: what the window can ask for, and the running server.
- `src/`: the window, in Svelte.

`cargo run --release -p smm-core --example probe -- <server> <instance> [trial]` looks at a real server without the window, and `--example create` makes servers and networks without it.
