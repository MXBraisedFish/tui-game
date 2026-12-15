# TUI GAME for Visual Studio Code

**TUI GAME** 的官方 VS Code 胶水扩展，基于 **Lua Language Server (`sumneko.lua`)** 提供贴合 TUI GAME Lua 5.4 沙箱规范的 API 补全、Markdown 文档弹窗、语义高亮修正、npm 冲突屏蔽以及模组包配置文件校验。

---

## 一、核心功能

1. **模组包自动识别与 npm 扫描屏蔽**
   - 自动扫描工作区根目录 `package.json`，检测到顶层 JSON 对象包含 `"package": "tui game"` 即激活 TUI GAME 模式（非 TUI GAME 项目完全不受影响）。
   - 自动关闭工作区内的 `npm.autoDetect`、`npm.exclude`、`npm.scriptExplorerExclude`、`npm.fetchOnlinePackageInfo`、`npm.scriptHover` 与 `typescript.disableAutomaticTypeAcquisition`。
   - 将根目录 `package.json` 动态关联至 `tui-game-package` 语言模式（继承完整 JSON 语法高亮与格式化），阻断内置 npm Schema 误报。
2. **配置文件字段、补全悬停、资源路径与 i18n Key 校验（游戏包 / 屏保包）**
   - 根据 `package.json` 的 `"type"` 字段区分 `"game"` 与 `"screensaver"`：
     - 游戏包支持：`package.json`、`display.json`、`game.json`、`actions.json`。
     - 屏保包支持：`package.json`、`display.json`、`screensaver.json`。
   - **配置智能补全与悬停文档**：支持全部 5 类配置文件的字段名补全、默认值片段、枚举值（`package`、`type`、`target_fps`、`icon.type`/`block` 等）、语言配置表（`i18n`/`text`）模板、动态扫描 `scripts/*.lua` / `assets/` 图片与文本路径 / `assets/language/` 语言目录与翻译键，以及 `actions.json` 的 `KEY.md` 物理键码补全与悬停说明。
   - 严格分级诊断：**缺少必填字段**、**字段值/类型/格式不合法**、**资源文件或入口脚本路径缺失/越界**、**入口脚本缺少必需生命周期方法（`Init`、`HandleEvent`、`Update`、`UpdateFrame`、`Render`）或启用 `save_game`/`best_score.enable` 后缺少对应 `SaveGame`/`SaveBest`**报**错误（Error）**；**未知字段**、**语言目录或 i18n 翻译键缺失**、**未启用存档/最佳记录却定义了 `SaveGame`/`SaveBest`** 或 **屏保脚本定义了 `SaveGame`/`SaveBest`** 报**警告（Warning）**；支持语言配置表（`text` / `i18n`）、`api_version` 完整版本区间语法与 `KEY.md` 物理按键代码校验。
   - **必需文件缺失弹窗**：当游戏包缺少 `display.json` / `game.json` / `scripts/`，或屏保包缺少 `display.json` / `screensaver.json` / `scripts/` 时，自动在右下角弹出红色错误通知提醒（带去重，避免重复打扰）。
3. **Lua 5.4 沙箱补全、结构化返回表推导、跨文件模块推导与语义高亮**
   - 自动配置 `sumneko.lua`：禁用不兼容的原生 Lua 标准库（保留 `builtin` 基础类型）、挂载打包的 `lua-meta/<locale>/library/` 与 `lua-meta/plugin/tui_game_loader.lua` 插件，支持 `loader.require` / `loader.dofile` 的跨文件返回值类型推导与跳转（原生兼容带/不带 `.lua` 后缀、`./`、子目录与 `\` 路径写法）。
   - **结构化返回表字段补全**：`generate_lua_meta.py` 自动从 API 文档解析全部 `get_info()`、`list()`、`date.now()`、`date.timestamp_to_date()`、`effect.cells()`、正则/模式捕获表等返回对象/混合表的字段定义，生成精确的 `---@class` 返回类型（如 `tg.SliceInfo`、`tg.DateTime`、`tg.TimerInfo`、`tg.EffectCellsList` 等），原生支持返回表字段点号补全与类型推导。
   - 强制契合「位置必填参数 + 末尾严格选填选项表（可省略或传 `{}`）」调用约定。
   - 每个方法与常量的补全/悬停弹窗保留左上角类型标识（如 `function` / 常量类型），正文采用适配窄弹窗的紧凑 Markdown 排版与 `▌` 提示块。
   - 输入末尾选填参数表 `{ ... }` 时，Signature Help 与补全会自动展开所有可写字段、默认值与合法可写值（布尔值、文档 `可用于` 映射的常量集合如 `color.*`、`align.*`、`animation.*` 等），并在键入 `=` 后立即提示对应可写值。
   - 仅在 TUI GAME 工作区内启用语义高亮修正，区分 TUI GAME 库/常量/生命周期回调与被移除的原生 API。
4. **Lua API 路径校验、路径自动补全与 Ctrl+Click 跳转**
   - 覆盖全部接收路径/链接参数的 Lua API：`loader.require/dofile/loadfile`（`scripts/` 根）、`image.load`（`assets/` 根，`.png`/`.jpg`/`.jpeg` 扩展名可选）、`file.read/write/list_dir/create_dir/remove/exists`（`assets/` 根）以及 `widget.link.create/set`（`assets/` 根或 `http(s)://` URL）。
   - 1:1 复刻引擎 `SafeRelativePath` 沙箱规则校验路径合法性（非空、`<= 8192` 字节、禁止绝对路径/`..`/非法字符/保留设备名/符号链接逃逸），检查扩展名/目标类型/Lua 模块字节码与 UTF-8 限制，并按 API 语义分级提示文件存在性（静态模块与图片报 Error，可能运行时写入的 `file.*` / 链接路径报 Warning）。
   - 在上述 API 路径字符串内提供自动补全（文件显式带扩展名如 `helper.lua`，目录带 `/` 以便区分）与 `Ctrl+Click` 文件/URL 跳转。
5. **Lua 生命周期回调规范与绘制/阶段安全检查（`format/LIFECYCLE.md`）**
   - 入口脚本检查 `Init(ctx)`、`HandleEvent(event)`、`Update(dt)`、`UpdateFrame(dt, alpha)`、`Render()`、`SaveGame()`、`SaveBest()` 的参数数量（少写/多写/可变参数均报 Warning 并提供一键 QuickFix 与回调签名补全）及返回值规范（忽略返回值的回调带值 `return` 报 Warning，`SaveGame` / `SaveBest` 缺失或非法返回值报 Error）。
   - 手动直接调用官方生命周期回调（如 `Init()`、`Render()`）报 Warning（自动排除成员方法调用与局部变量遮蔽）。
   - 在非 `Render` 回调或顶层作用域中调用绘制提交接口（`draw.*`、`slice.draw`、`effect.effect`、`effect.apply`、`widget.*.draw`）报 Warning，建议统一在 `Render()` 中管理绘制（不误报 `view.lua` 等独立渲染模块与 `Render` 辅助函数）。
   - 阶段与会话禁用检查：`Init` 中调用 `game.exit_game()`、`SaveGame` / `SaveBest` 中调用 `game.exit_game()` / `game.save_*()` / `frame.set_target_fps()` / `frame.reset_target_fps()`、`effect` 着色器 `process` 回调中调用 `frame.set_target_fps()` / `frame.reset_target_fps()`、脚本顶层加载阶段调用 `debug.get_callback_*()` 或 `frame.*()`，以及屏保包中调用全部 22 个仅游戏可用接口（`game.*`、`events.*`、`keyboard.*`、`mouse.*`、`ime.*`、`file.write/create_dir/remove/list_dir`）均报 Error。
   - **回调参数自动类型提示与 `event.data` 分支推断（按游戏/屏保会话筛选）**：内置 LuaLS 插件（`tui_game_loader.lua` 的 `OnSetText`）按 `package.json` 的 `type` 自动为 `Init(ctx)`、`HandleEvent(event)`、`Update(dt)`、`UpdateFrame(dt, alpha)` 注入游戏或屏保专属参数类型（屏保包自动收窄为 `tg.ScreensaverInitContext` 与仅含 7 类事件的 `tg.ScreensaverEvent`）；在 `if event.type == "..."`、`elseif`、同条件 `and`、`if event.type ~= "..." then return end` 提前返回守卫及 `local d = event.data` 别名作用域内，自动按会话补全与悬停 `event.data.*` 字段、枚举值、`actions.json` 动作 ID 与 `KEY.md` 物理按键码，并在屏保包中过滤写文件枚举值、对 10 类仅游戏事件发出 Warning 提示。
6. **Lua `i18n.get_value(namespace, key)` 补全、校验、预览与跳转**
   - 自动索引 `assets/language/<lang>/<namespace>.json`，为 `i18n.get_value` 提供命名空间与翻译键自动补全、缺失命名空间/缺失键警告、悬浮多语言译文预览，以及 `Ctrl+Click` 直接跳转到目标翻译 JSON 对应行。
7. **原生色块预览与交互式取色器**
   - 为 Lua 样式选项/色板字符串与 Lua/JSON `f%` 富文本中的 `#RRGGBB`、`rgb(r, g, b)` 提供 VS Code 原生行内色块与交互式取色器（支持保持原格式或在十六进制与 `rgb(...)` 间一键切换）。
8. **二进制、正则、Lua 模式与格式字符串语法上色**
   - 自动识别 `serialization.binary_pack/unpack/packsize`、`string.regex_*`、`string.find/match/gmatch/gsub`（自动跳过 `{ plain = true }`）与 `string.format` 中的静态模式串（兼容 `""`、`''`、`[[]]`），按说明符、转义/字符类、字符集、分组、量词、锚点与非法序列分色高亮，颜色可在 `tuiGame.styles.pattern.*` 中独立配置。
9. **Lua & JSON 富文本字符串支持（`f%` 语法）**
   - 完整适配 Lua 的 `"..."`、`'...'`、`[[...]]` / `[=[...]=]` 以及模组配置文件/翻译文件中的 `"f%..."` 富文本字符串。
   - 提供声明头、样式标签、颜色色块、替换占位符、转义符与正文实时样式预览高亮；检查未知标签/大小写错误、非法颜色、非法替换标签、未闭合标签以及 `actions.json` 未定义动作引用；在 `<`、`</`、`<fg:`/`<bg:`、`{`、`{key:` 等位置提供上下文补全。
10. **独立可配置样式系统与多语言架构**
   - 所有插件可视化颜色与预览开关集中在 `src/theme/` 与 `tuiGame.styles.*` 设置项，便于用户定制与后续主题扩展。
   - 通过 `tuiGame.language`（`auto` / `zh_cn` / `en_us`）统一驱动界面文案、校验提示与 LuaLS 元数据目录；目标语言文档尚未翻译时自动回退至 `zh_cn`。

---

## 二、分层架构与目录说明

本插件严格遵循「**纯逻辑层（零 `vscode` 依赖，可独立单测）与 VS Code 适配层分离**」的设计原则，所有功能按领域分包：

```text
vscode/
├── package.json                       # 扩展清单（全部展示文本使用 %key% NLS 占位符）
├── package.nls.json                   # 默认界面语言包（当前为简体中文）
├── package.nls.zh-cn.json             # 简体中文界面语言包（未来英文翻译完成后切换默认包并新增 en）
├── language-configuration/
│   └── tui-game-package.json          # package.json 括号/折叠规则
├── syntaxes/
│   └── tui-game-package.tmLanguage.json # 继承 source.json 的语法定义
├── scripts/
│   ├── sync-meta.mjs                  # 编译前同步 ../lua-meta -> ./lua-meta
│   └── package-vsix.mjs               # 统一打包输出至 ../build/vscode/
└── src/
    ├── extension.ts                   # 轻量入口：组装各子系统、注册监听器/命令/状态栏
    ├── core/                          # 基础设施层
    │   ├── projectDetector.ts         # [纯逻辑] 扫描根目录 package.json（"package" 与 "type"）
    │   └── configUtils.ts             # [VS Code 适配] 作用域安全的配置读写与降级封装
    ├── i18n/                          # 多语言文案与 Lua i18n 支持层
    │   ├── index.ts                   # [纯逻辑] 语言解析与 {param} 模板格式化
    │   ├── luaI18nIndex.ts            # [纯逻辑] assets/language/<lang>/<ns>.json 索引、调用扫描、校验与行号定位
    │   ├── luaI18nProvider.ts         # [VS Code 适配] i18n.get_value 补全、诊断、译文预览与 Ctrl+Click 跳转
    │   └── locales/
    │       ├── zh_cn.ts               # 简体中文完整文案表（含 MessageKey 类型真源）
    │       └── en_us.ts               # 英文占位文案表（强类型约束，确保不漏键）
    ├── theme/                         # 独立样式配置与颜色工具层
    │   ├── styleSchema.ts             # [纯逻辑] 全部可视化样式默认值、校验与格式化规则
    │   ├── styleLoader.ts             # [VS Code 适配] 读取 `tuiGame.styles.*` 用户配置
    │   ├── colorLiteralScanner.ts     # [纯逻辑] Lua 与 JSON 富文本 `#RRGGBB`/`rgb()` 字面量扫描与格式化
    │   └── colorProvider.ts           # [VS Code 适配] 原生色块预览与交互式取色器（DocumentColorProvider）
    ├── npm/                           # npm 冲突屏蔽模块
    │   ├── npmConfig.ts               # [纯逻辑] 配置项无损合并与回退算法
    │   └── npmSuppressor.ts           # [VS Code 适配] 应用/还原 npm 屏蔽与语言模式切换
    ├── manifest/                      # 模组配置文件校验与补全模块
    │   ├── jsonAst.ts                 # [纯逻辑] 零依赖带精确行列偏移的 JSON AST 解析器
    │   ├── apiVersionParser.ts        # [纯逻辑] package.json 的 api_version 区间语法校验器
    │   ├── keyCodes.ts                # [纯逻辑] KEY.md 物理按键代码白名单与说明表
    │   ├── validator.ts               # [纯逻辑] 各配置文件字段/类型/范围/未知键校验引擎
    │   ├── entryScriptValidator.ts    # [纯逻辑] 入口 Lua 脚本生命周期与 SaveGame/SaveBest 回调校验
    │   ├── requiredFilesChecker.ts    # [纯逻辑] 必需配置文件与 scripts/ 目录缺失检查及入口路径解析
    │   ├── resourceValidator.ts       # [纯逻辑] 路径文件存在性、i18n 翻译键与 actions.json 校验
    │   ├── manifestIntellisense.ts    # [纯逻辑] 5 类配置文件 Schema 补全、动态路径/键码建议与悬停文档
    │   ├── manifestIntellisenseProvider.ts # [VS Code 适配] 配置文件 Completion/Hover 提供器
    │   └── diagnosticsProvider.ts     # [VS Code 适配] DiagnosticCollection 实时与落盘校验管理
    ├── richText/                      # 富文本字符串支持模块（format/RICH_TEXT.md）
    │   ├── richTextSpec.ts            # [纯逻辑] 终端色、#RRGGBB/rgb 颜色解析、样式标签与占位符规范
    │   ├── richTextParser.ts          # [纯逻辑] Lua("",'',[[]]) 与 JSON 字符串扫描、解析、校验与光标上下文
    │   └── richTextProvider.ts        # [VS Code 适配] 编辑器装饰高亮、诊断与上下文补全提供器
    ├── paths/                         # Lua API 路径校验、补全与跳转模块
    │   ├── sandboxPath.ts             # [纯逻辑] 1:1 复刻引擎 SafeRelativePath 与链接 URL 校验
    │   ├── luaPathSpec.ts             # [纯逻辑] 声明式 API 路径规则表（新增路径 API 仅需加一项）
    │   ├── luaPathScanner.ts          # [纯逻辑] Lua 静态路径参数与光标补全上下文扫描器
    │   ├── luaPathValidator.ts        # [纯逻辑] 路径合法性 / 格式 / 存在性三项校验与目标解析
    │   ├── luaPathCompletion.ts       # [纯逻辑] scripts/ 与 assets/ 路径补全候选生成器
    │   └── luaPathProvider.ts         # [VS Code 适配] 路径诊断、补全与 DocumentLink 跳转提供器
    ├── lua/                           # LuaLS 胶水与语义高亮模块
    │   ├── luaConfig.ts               # [纯逻辑] LuaLS 配置与插件路径合并及旧配置迁移
    │   ├── luaBridge.ts               # [VS Code 适配] 按语言解析并挂载 lua-meta 与 loader 插件
    │   ├── luaLexer.ts                # [纯逻辑] TUI GAME Lua 语义词法扫描器
    │   ├── luaSemanticTokens.ts       # [VS Code 适配] 仅限 TUI GAME 工作区的语义高亮提供器
    │   ├── luaCallContext.ts          # [纯逻辑] 函数调用与选填选项表上下文分析器
    │   ├── luaApiIndex.ts             # [纯逻辑] api-index.json 加载与可写值解析器
    │   ├── luaOptionsProvider.ts      # [VS Code 适配] 选填选项表参数提示与可写值补全提供器
    │   ├── luaLifecycleSpec.ts        # [纯逻辑] 生命周期回调签名、绘制接口与阶段/屏保禁用规则表
    │   ├── luaLifecycleAnalyzer.ts    # [纯逻辑] Lua 生命周期参数/返回值/手动调用/绘制与阶段分析器
    │   ├── luaLifecycleProvider.ts    # [VS Code 适配] 生命周期诊断、参数 QuickFix 与回调签名补全
    │   ├── luaPatternHighlighter.ts   # [纯逻辑] 二进制/正则/Lua 模式/格式字符串语法扫描与分色器
    │   ├── luaPatternProvider.ts      # [VS Code 适配] 模式字符串编辑器装饰上色提供器
    │   ├── luaEventDataSpec.ts        # [纯逻辑] 全部 17 种事件类型的 event.data 字段与枚举规范表
    │   ├── luaEventContext.ts         # [纯逻辑] event.type 条件分支窄化、字段/值补全上下文与悬停解析
    │   └── luaEventDataProvider.ts    # [VS Code 适配] event.data 上下文补全与悬停提供器
    └── test/
        └── unit.test.ts               # Node 原生单测（覆盖全部纯逻辑模块，无需启动 VS Code）
```

### 架构边界约定

| 层次 | 是否允许导入 `vscode` | 职责 |
| --- | --- | --- |
| 纯逻辑模块（`projectDetector`、`i18n`、`npmConfig`、`manifest/*`（除 `diagnosticsProvider`）、`luaConfig`、`luaLexer`） | **禁止** | 所有解析、规则判断、配置合并与文案格式化；必须可由 `node --test` 直接测试 |
| VS Code 适配模块（`configUtils`、`npmSuppressor`、`diagnosticsProvider`、`luaBridge`、`luaSemanticTokens`） | 允许 | 读取/写入 VS Code 配置、注册语言服务/诊断/高亮、监听文件系统事件 |
| 入口编排（`extension.ts`） | 允许 | 生命周期初始化、事件分发、命令与状态栏汇总；不承载业务校验或解析细节 |

---

## 三、未来扩展指南（规则与模式）

### 1. 新增或更新 Lua API 库 / 方法 / 常量

1. 在主仓库 `dev_docs/zh_cn/api/` 中新增或修改对应的 Markdown 文档（遵循 `api文档格式规范.md`）。
2. 执行生成器重新生成元数据：
   ```powershell
   python temp\ide-dev-worktree\tools\generate_lua_meta.py --locale zh_cn
   ```
3. 若新增了**顶级库**（如之前的 `mouse`），在 `src/lua/luaLexer.ts` 的 `TUI_GAME_LIBRARIES` 中添加库名；若新增了 **`widget.*` 子库**，添加到 `TUI_GAME_WIDGET_SUBLIBS`。
4. 若新增了需要 LuaLS 特殊识别的加载函数，在 `src/lua/luaConfig.ts` 的 `TUI_GAME_RUNTIME_SPECIAL` 与 `lua-meta/<locale>/config.json` 中同步补充；若新增了接收文件路径参数的 API，仅需在 `src/paths/luaPathSpec.ts` 的 `LUA_PATH_API_RULES` 中追加一条声明式规则即可自动获得路径校验、补全与跳转支持。
5. 运行 `npm test` 与 `npm run package` 验证。

### 2. 新增配置文件格式或新的模组包类型

1. **新增单文件校验规则**：在 `src/manifest/validator.ts` 中编写 `validate<File>Json(text, locale)`，复用 `parseRootObject`、`indexObjectProperties`、`validateLanguageConfigTable` 等通用校验器：
   - 缺必填字段 / 值或类型非法 → 调用 `ctx.error(...)`（`Error`）
   - 未知字段 → 调用 `ctx.warn(...)`（`Warning`）
2. **注册到分发映射**：
   - 将文件名加入 `ManifestFileKind` 与 `applicableConfigFiles(packageType)`；
   - 在 `src/manifest/diagnosticsProvider.ts` 的 `ALL_MANIFEST_FILES` 与 `src/extension.ts` 的 `WATCHED_MANIFEST_FILES` / `FileSystemWatcher` glob 中加入该文件名。
3. **新增包类型**（例如未来除 `"game"`、`"screensaver"` 外的其他类型）：
   - 扩展 `TuiGamePackageType`（`src/core/projectDetector.ts`）与 `package.json` 的 `type` 枚举校验；
   - 在 `applicableConfigFiles` 中声明该类型对应的配置文件清单即可自动接入校验与状态栏提示。
4. **后续扩展目录存在性校验 / 补全**：可在 `src/manifest/` 下新增独立模块（如 `structureValidator.ts` 或 `completionProvider.ts`），复用现有 `jsonAst.ts` 与 `ActiveFolderState`，无需改动字段校验逻辑。

### 3. 接入新语言（如后续补齐英文翻译）

1. **API 文档元数据**：英文版 `dev_docs/en_us/api/*.md` 完成后，运行 `generate_lua_meta.py --locale en_us` 生成 `lua-meta/en_us/library/`，并补充 `lua-meta/en_us/config.json`。`luaBridge.ts` 会按 `tuiGame.language` 自动切换挂载目录，无需改动桥接代码。
2. **扩展清单与设置项文本**：将 `vscode/package.nls.json` 更新为英文，保持 `vscode/package.nls.zh-cn.json` 为简体中文（VS Code 按界面语言自动匹配）。
3. **运行期文案与报错信息**：在 `src/i18n/locales/en_us.ts` 中逐项翻译 `MessageCatalog` 的键值。TypeScript 编译器会强制检查键名完整性，确保不会遗漏任何一条校验消息。
4. 若扩展至第三语言（如 `ja_jp`）：在 `SupportedLocale`（`src/i18n/index.ts`）注册语言码并新增 `locales/<locale>.ts` 与 `package.nls.<vscode-tag>.json` 即可。

### 4. 新增独立功能模块（如代码片段、调试器、快捷命令等）

1. 在 `src/` 下按功能域新建子目录（如 `src/snippets/`、`src/runner/`）。
2. 将核心数据/算法放进不依赖 `vscode` 的纯模块，并在 `src/test/unit.test.ts`（或独立 `src/test/*.test.ts`）中补充单元测试。
3. 将 VS Code 注册与事件接入放进适配文件，在 `src/extension.ts` 的 `activate` 中统一挂载并加入 `context.subscriptions`。
### 5. 扩展自定义样式配置项

1. 在 `src/theme/styleSchema.ts` 的 `TuiGameStyleConfig` 与 `DEFAULT_STYLE_CONFIG` 中新增样式字段，并使用 `sanitizeCssColor` 保证颜色安全。
2. 在 `src/theme/styleLoader.ts` 中映射读取对应的 `tuiGame.styles.*` 设置项。
3. 在 `package.json` 的 `contributes.configuration.properties` 与 `package.nls*.json` 中声明配置项描述，修改配置时 `extension.ts` 会自动触发刷新并重建装饰器。

---

## 四、开发、测试与打包命令

```powershell
# 安装依赖
npm install

# 同步共享元数据并编译 TypeScript
npm run compile

# 运行单元测试
npm test

# 构建 VSIX 安装包（输出到 ../build/vscode/tui-game-vscode-<version>.vsix）
npm run package
```
