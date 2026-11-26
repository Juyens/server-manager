# Server Mod Manager

Manage the mods of a Fabric server and of your Modrinth instance from one window, so both always match.

- Add, remove, and update mods from Modrinth, with their dependencies.
- See at a glance what differs between the server and your instance, and choose which version stays.
- Edit mod configs as options. Only the value you change is rewritten: comments and order stay.
- Try every change on a copy of the server before touching the real one. If the copy does not start, it says which mod is to blame.
- Start the server and use its console.
- Export a `.mrpack` with what players need.

The interface is in Spanish. Only Fabric and Modrinth are supported for now.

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

`cargo run --release -p smm-core --example probe -- <server> <instance> [trial]` looks at a real server without the window.
