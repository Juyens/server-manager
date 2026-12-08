# Server Manager

A Windows app to create and run Minecraft servers and manage their mods, plugins and Velocity networks.

## Features

- Servers: Paper, Purpur, Folia, Fabric, Forge, NeoForge and Velocity. Create one in a few clicks or open a folder you already have.
- Mods and plugins: add, update and remove them from Modrinth and Hangar, with their dependencies. Undo the last change.
- Configs: edit `server.properties`, Paper, Purpur, Velocity and mod configs as options, keeping their comments.
- Networks: a Velocity proxy with its servers already linked. Add servers from this PC or another one, and start or stop them all at once.
- Modrinth App: compare a modded server with your instance and match their versions.
- Sharing: keep a server in a git repository without its jars; whoever clones it installs everything in one step.
- Console, start scripts and `.mrpack` export for players.

The interface is in Spanish or English.

## Download

Get the installer from [Releases](https://github.com/Juyens/server-manager/releases/latest). The app updates itself when a new version is out.

## Sharing a server through git

Turn on "Prepare for GitHub" in a server's settings. The app writes `manager.manifest.json`, the list of every mod or plugin with its exact version and source, and adds the jars, worlds and logs to `.gitignore`. Someone who clones the repository opens the folder in the app, and it installs what is missing.

Keep that repository private if the server is behind a proxy: `config/paper-global.yml` holds the network's secret.

## Building

Needs Rust, Node.js and the Visual Studio C++ build tools.

```powershell
npm install
```

```powershell
npx tauri build
```

The installer ends up in `target\release\bundle\nsis`.

To publish a version, raise `version` in `src-tauri/tauri.conf.json` and push a tag like `v0.2.0`; GitHub Actions builds, signs and publishes it.
