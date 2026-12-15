# TUI GAME IDE 配套插件仓库

本分支（`ide-dev`）存放 **TUI GAME** 的多编辑器配套插件源码与共享元数据，采用「**共享 LuaLS 元数据层 + 轻量编辑器胶水扩展**」架构，使 VS Code（`sumneko.lua`）与未来的 Neovim（`lua_ls`）共享同一套权威 API 定义与多语言结构。

---

## 目录总览

```text
.
├── lua-meta/                      # 共享 LuaLS 元数据层（按语言分目录，VS Code 与 Neovim 共用）
│   ├── plugin/
│   │   └── tui_game_loader.lua    # LuaLS ResolveRequire 插件（兼容可选 .lua、./ 与 \ 模块路径）
│   ├── zh_cn/
│   │   ├── config.json            # LuaLS 插件配置（Lua 5.4、禁用原生标准库、loader.require 映射）
│   │   └── library/               # 39 个自动生成的 LuaCATS 元数据文件（含完整 Markdown 文档与结构化返回表类型）
│   └── en_us/                     # 预留英文元数据目录（缺失时自动回退至 zh_cn）
├── tools/
│   └── generate_lua_meta.py       # 文档同步生成器：dev_docs/<locale>/api/*.md → lua-meta/<locale>/library/*.lua
├── vscode/                        # VS Code 胶水扩展（详见 vscode/README.md）
└── build/                         # 统一本地构建产物目录（已被 .gitignore 忽略，不入库；新版本构建成功后自动清理旧版本）
    ├── vscode/
    │   └── tui-game-vscode-<version>.vsix
    └── nvim/                      # 预留给后续 Neovim 插件产物
```

---

## 快速构建与测试（VS Code）

```powershell
cd vscode
npm install
npm test
npm run package
```

本地安装测试包：

```powershell
code --install-extension ..\build\vscode\tui-game-vscode-0.7.1.vsix --force
```

---

## 同步主仓库 API 文档到元数据

当主仓库 `dev_docs/zh_cn/api/`（或未来的 `dev_docs/en_us/api/`）新增或更新 API 文档时，在仓库根目录执行：

```powershell
# 更新简体中文元数据
python temp\ide-dev-worktree\tools\generate_lua_meta.py --locale zh_cn

# 未来英文文档就绪后生成英文元数据
python temp\ide-dev-worktree\tools\generate_lua_meta.py --locale en_us
```

关于 VS Code 插件内部的完整分层架构、多语言规范以及新功能/新配置格式的扩展模式，请参阅 [vscode/README.md](./vscode/README.md)。
