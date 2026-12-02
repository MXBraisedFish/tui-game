# TUI GAME IDE Plugins

IDE companion extensions for **TUI GAME** Lua game & screensaver packages.

This branch (`ide-dev`) follows a glue-extension architecture built on top of **Lua Language Server (LuaLS)** so that both VS Code (`sumneko.lua`) and future Neovim (`lua_ls`) share one authoritative Lua API definition set.

## Directory Layout

- `lua-meta/` — Shared LuaLS addon (`config.json` + `library/*.lua`) covering all registered TUI GAME Lua 5.4 sandbox APIs (required positional arguments + strict trailing options table, redirected stdlibs, and lifecycle callbacks).
- `tools/generate_lua_meta.py` — Generator syncing `dev_docs/zh_cn/api/*.md` from the engine repository into `lua-meta/library/`.
- `vscode/` — VS Code glue extension:
  1. Scans workspace root `package.json` for `"package": "tui game"` and suppresses VS Code's built-in npm/Node scanning & npm schema with TUI GAME priority.
  2. Configures `sumneko.lua` (LuaLS) for TUI GAME workspaces (disables native Lua stdlibs, mounts `lua-meta/library`, maps `loader.require`/`dofile`/`loadfile`).
  3. Enhances Lua semantic highlighting inside TUI GAME workspaces for redirected native APIs, TUI GAME libraries, constants, and lifecycle callbacks.
- `build/` — **Unified local build output directory** (gitignored, never committed):
  - `build/vscode/tui-game-vscode-<version>.vsix` — Packaged VS Code VSIX installers.
  - `build/nvim/` — Reserved for future Neovim plugin build artifacts.

## Build & Local Test (VS Code)

```powershell
cd vscode
npm install
npm test
npm run package
```

Install the generated VSIX locally in VS Code:

```powershell
code --install-extension ..\build\vscode\tui-game-vscode-0.1.1.vsix --force
```
