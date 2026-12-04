# mccsjs Launcher

mccsjs Launcher (MCL) is a lightweight, open-source launcher for Minecraft: Java Edition on Windows. It is built with Tauri 2, Rust, and Svelte 5, and keeps all of its data on the local machine.

> Independent third-party project. Not affiliated with or endorsed by Mojang Studios or Microsoft. Microsoft sign-in requires a Microsoft account that owns Minecraft: Java Edition.

## Overview

- **Instance management** — create and switch between local instances. Each instance keeps its own directory, game version, and mod loader selection. Removing an instance record never deletes game files, mods, or saves.
- **Microsoft sign-in** — uses the standard OAuth 2.0 authorization code flow with PKCE, followed by the official Xbox Live, XSTS, and Minecraft Services authentication chain. An account is marked as ready only after the Minecraft profile endpoint confirms that it owns Minecraft: Java Edition.
- **Local credentials** — access tokens and refresh tokens are stored in the operating system credential store, never in plain configuration files.
- **Interface** — light theme by default, frameless window with a custom title bar, designed for small footprint and low memory use.

Game download and process launching are still under development. The current build focuses on accounts and local instance management.

Configuration is stored at `%APPDATA%\com.mccsjs.launcher\launcher.json`. Instances are created under `game\instances` alongside it.

## Code structure

```
src/                      Frontend
  routes/+page.svelte     UI and command bindings
  app.html                Page shell
src-tauri/                Backend
  src/lib.rs              Application setup
  src/model.rs            Data models
  src/store.rs            Configuration persistence
  src/vault.rs            OS credential store
  src/commands.rs         Tauri commands
  src/auth/               Authentication modules
  tauri.conf.json         Window and bundle settings
```

The frontend and backend communicate through Tauri commands. Every command returns a complete state snapshot, and the frontend replaces its state in one pass.

## Development

Requirements: Node 20+, Rust 1.85+, and WebView2 on Windows.

```powershell
npm install
npm run tauri dev
```

Build the frontend only:

```powershell
npm run build
```

Create a release bundle:

```powershell
npm run tauri build
```

## License

GPL-3.0-only. See [LICENSE](LICENSE).
