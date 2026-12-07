# TUI GAME for Visual Studio Code

VS Code glue extension for developing **TUI GAME** Lua games and screensavers on top of **Lua Language Server (`sumneko.lua`)**.

## Features

1. **TUI GAME Package Detection & npm Suppression**
   - Scans workspace root `package.json` for `"package": "tui game"`.
   - When matched, automatically suppresses VS Code's built-in npm script scanning (`npm.autoDetect`, `npm.exclude`, `npm.scriptExplorerExclude`, `npm.fetchOnlinePackageInfo`, `npm.scriptHover`), disables TypeScript ATA, and assigns the root `package.json` to `tui-game-package` (preserving JSON syntax highlighting and formatting without npm schema noise).
   - Non-TUI-GAME workspaces remain untouched.

2. **TUI GAME Lua 5.4 API Completion & Highlighting**
   - Automatically configures `sumneko.lua` for TUI GAME workspaces:
     - Disables standard Lua built-in stdlibs (`basic`, `io`, `os`, `package`, `coroutine`, `string`, `table`, `math`, `utf8`, `debug`, etc.) that are removed or redirected in TUI GAME.
     - Mounts TUI GAME's LuaCATS meta definitions covering all registered libraries (`base`, `draw`, `color`, `align`, `char`, `date`, `debug`, `effect`, `animation`, `slice`, `timer`, `widget.*`, `loader`, `file`, `i18n`, `image`, `keyboard`, `mouse`, `ime`, `events`, `game`, `math`, `string`, `table`, `utf8`, `random`, `measurement`, `serialization`, `encoding`, and `lifecycle` callbacks).
     - Enforces TUI GAME's calling convention: required positional arguments followed by an optional trailing strict options table (`options?`, allowing `{}` or omission).
     - Maps `loader.require`, `loader.dofile`, and `loader.loadfile` so LuaLS module navigation and auto-require work seamlessly.
   - Adds workspace-scoped Lua semantic highlighting to override hardcoded native Lua TextMate scopes for removed APIs while highlighting TUI GAME libraries, constants, and lifecycle callbacks.
