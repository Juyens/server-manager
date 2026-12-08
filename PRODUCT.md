# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Tauri 2 with Rust for the logic; Svelte 5 and TypeScript for the window. Chosen by the user for a very small executable. Windows 11 first.

## Users

People who run Minecraft servers with friends: modded (Fabric, Forge, NeoForge) or with plugins (Paper, Purpur, Folia), sometimes several joined by a Velocity proxy. Usually one person hosts on their own PC, changes mods or plugins often, and also plays. They know Minecraft, mods and plugins, not servers, proxies or Java. Not only Drimtim: the app is for any such server.

## Product Purpose

Create servers and networks and keep them working: add, remove, update and configure mods or plugins, match a modded server with the player's instance, link servers into a network, and start them to try the result. Success means changing things without ending up with a server that does not start or players who cannot join.

## Positioning

It treats the server folder and the player's instance as one pack with two sides, and it knows which mod belongs to which side.

## Operating Context

Real cases from this user's own server: updating in Modrinth App left 9 mods newer than the server; a new JEI needed a library the server lacked; four jars had been edited by hand; Java disappeared from the PATH after reinstalling Windows; a server folder and an instance were lost without backup. Updates were proven safe by starting a copy of the server first. Sharing changes happens outside the app (GitHub Desktop).

## Capabilities and Constraints

- Confirmed: list, add, remove, and update mods; adjust their configs; match with the Modrinth instance; start the server and read its console.
- Server folder is a normal Fabric server; mods come from Modrinth; jars are locked by Windows while the server runs.
- Confirmed: changes wait in one place and are tried on a copy of the server before applying; undo right after applying; export a .mrpack for players.
- Rejected: a history screen, an on/off status message.
- Confirmed: several servers in one list; Paper, Purpur, Folia, Velocity, Fabric, Forge and NeoForge; plugins from Hangar and Modrinth.
- Confirmed: create a server or a network (Velocity plus Paper servers); manage the network (add, remove, ports, default server, start and stop all); join a server on another PC with the network's code.
- Undecided: Quilt; linking Forge and NeoForge servers to a proxy.
- No accounts, teams, or GitHub inside the app.

## Brand Commitments

Name: Server Manager, a plain name that says what it does (it was Server Mod Manager while it only handled mods, then All Shall Align). The mark is a stack of three server units. The name shows only in the logo, the title and the empty screen; the interface stays a calm tool, with no metal styling. Drimtim's logo and colors belong to that server, not to the app. Interface text in Spanish, with English as an option. Accent is a cold violet; light and dark follow Windows unless fixed in Ajustes.

## Evidence on Hand

34 real mods with versions, sides, dependencies, 27 icons and 18 config files in `../v3/data.js` and `../v3/icons`.

## Product Principles

- Every control earns its place; nothing is shown or offered twice.
- Say what is wrong and offer the fix in the same place.
- Never change the real server without a way back.
- Little text, no decoration standing in for information.
- One icon family, used only where it speeds up recognition.

## Accessibility & Inclusion

Keyboard operation, visible focus, and status never by color alone.
