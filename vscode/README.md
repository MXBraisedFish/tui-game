# TUI GAME for Visual Studio Code

**TUI GAME** 的官方 VS Code 胶水扩展，基于 **Lua Language Server (`sumneko.lua`)** 提供贴合 TUI GAME Lua 5.4 沙箱规范的 API 补全、Markdown 文档弹窗、语义高亮修正、npm 冲突屏蔽以及模组包配置文件校验。

---

## 一、核心功能

1. **模组包自动识别与 npm 扫描屏蔽**
   - 自动扫描工作区根目录 `package.json`，检测到顶层 JSON 对象包含 `"package": "tui game"` 即激活 TUI GAME 模式（非 TUI GAME 项目完全不受影响）。
   - 自动关闭工作区内的 `npm.autoDetect`、`npm.exclude`、`npm.scriptExplorerExclude`、`npm.fetchOnlinePackageInfo`、`npm.scriptHover` 与 `typescript.disableAutomaticTypeAcquisition`。
   - 将根目录 `package.json` 动态关联至 `tui-game-package` 语言模式（继承完整 JSON 语法高亮与格式化），阻断内置 npm Schema 误报。
2. **配置文件字段、资源路径与 i18n Key 校验（游戏包 / 屏保包）**
   - 根据 `package.json` 的 `"type"` 字段区分 `"game"` 与 `"screensaver"`：
     - 游戏包校验：`package.json`、`display.json`、`game.json`、`actions.json`。
     - 屏保包校验：`package.json`、`display.json`、`screensaver.json`。
   - 严格分级诊断：**缺少必填字段**、**字段值/类型/格式不合法**、**资源文件或入口脚本路径缺失/越界**、**入口脚本缺少必需生命周期方法（`Init`、`HandleEvent`、`Update`、`UpdateFrame`、`Render`）或启用 `save_game`/`best_score.enable` 后缺少对应 `SaveGame`/`SaveBest`**报**错误（Error）**；**未知字段**、**语言目录或 i18n 翻译键缺失**、**未启用存档/最佳记录却定义了 `SaveGame`/`SaveBest`** 或 **屏保脚本定义了 `SaveGame`/`SaveBest`** 报**警告（Warning）**；支持语言配置表（`text` / `i18n`）、`api_version` 完整版本区间语法与 `KEY.md` 物理按键代码校验。
3. **Lua 5.4 沙箱补全、文档弹窗与语义高亮**
   - 自动配置 `sumneko.lua`：禁用不兼容的原生 Lua 标准库（保留 `builtin` 基础类型）、挂载打包的 `lua-meta/<locale>/library/`、将 `loader.require`/`dofile`/`loadfile` 映射为模块加载器。
   - 强制契合「位置必填参数 + 末尾严格选填选项表（可省略或传 `{}`）」调用约定。
   - 每个方法与常量的补全/悬停弹窗保留左上角类型标识（如 `function` / 常量类型），正文采用适配窄弹窗的紧凑 Markdown 排版与 `▌` 提示块。
   - 输入末尾选填参数表 `{ ... }` 时，Signature Help 与补全会自动展开所有可写字段、默认值与合法可写值（布尔值、文档 `可用于` 映射的常量集合如 `color.*`、`align.*`、`animation.*` 等），并在键入 `=` 后立即提示对应可写值。
   - 仅在 TUI GAME 工作区内启用语义高亮修正，区分 TUI GAME 库/常量/生命周期回调与被移除的原生 API。
4. **Lua & JSON 富文本字符串支持（`f%` 语法）**
   - 完整适配 Lua 的 `"..."`、`'...'`、`[[...]]` / `[=[...]=]` 以及模组配置文件/翻译文件中的 `"f%..."` 富文本字符串。
   - 提供声明头、样式标签、颜色色块、替换占位符、转义符与正文实时样式预览高亮；检查未知标签/大小写错误、非法颜色、非法替换标签、未闭合标签以及 `actions.json` 未定义动作引用；在 `<`、`</`、`<fg:`/`<bg:`、`{`、`{key:` 等位置提供上下文补全。
5. **独立可配置样式系统与多语言架构**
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
    ├── i18n/                          # 多语言文案层
    │   ├── index.ts                   # [纯逻辑] 语言解析与 {param} 模板格式化
    │   └── locales/
    │       ├── zh_cn.ts               # 简体中文完整文案表（含 MessageKey 类型真源）
    │       └── en_us.ts               # 英文占位文案表（强类型约束，确保不漏键）
    ├── theme/                         # 独立样式配置层
    │   ├── styleSchema.ts             # [纯逻辑] 全部可视化样式默认值、校验与格式化规则
    │   └── styleLoader.ts             # [VS Code 适配] 读取 `tuiGame.styles.*` 用户配置
    ├── npm/                           # npm 冲突屏蔽模块
    │   ├── npmConfig.ts               # [纯逻辑] 配置项无损合并与回退算法
    │   └── npmSuppressor.ts           # [VS Code 适配] 应用/还原 npm 屏蔽与语言模式切换
    ├── manifest/                      # 模组配置文件校验模块
    │   ├── jsonAst.ts                 # [纯逻辑] 零依赖带精确行列偏移的 JSON AST 解析器
    │   ├── apiVersionParser.ts        # [纯逻辑] package.json 的 api_version 区间语法校验器
    │   ├── keyCodes.ts                # [纯逻辑] KEY.md 物理按键代码白名单校验
    │   ├── validator.ts               # [纯逻辑] 各配置文件字段/类型/范围/未知键校验引擎
    │   ├── entryScriptValidator.ts    # [纯逻辑] 入口 Lua 脚本生命周期与 SaveGame/SaveBest 回调校验
    │   ├── resourceValidator.ts       # [纯逻辑] 路径文件存在性、i18n 翻译键与 actions.json 校验
    │   └── diagnosticsProvider.ts     # [VS Code 适配] DiagnosticCollection 实时与落盘校验管理
    ├── richText/                      # 富文本字符串支持模块（format/RICH_TEXT.md）
    │   ├── richTextSpec.ts            # [纯逻辑] 终端色、#RRGGBB/rgb 颜色解析、样式标签与占位符规范
    │   ├── richTextParser.ts          # [纯逻辑] Lua("",'',[[]]) 与 JSON 字符串扫描、解析、校验与光标上下文
    │   └── richTextProvider.ts        # [VS Code 适配] 编辑器装饰高亮、诊断与上下文补全提供器
    ├── lua/                           # LuaLS 胶水与语义高亮模块
    │   ├── luaConfig.ts               # [纯逻辑] LuaLS 配置合并与旧路径清理
    │   ├── luaBridge.ts               # [VS Code 适配] 按语言解析并挂载 lua-meta/<locale>/library
    │   ├── luaLexer.ts                # [纯逻辑] TUI GAME Lua 语义词法扫描器
    │   ├── luaSemanticTokens.ts       # [VS Code 适配] 仅限 TUI GAME 工作区的语义高亮提供器
    │   ├── luaCallContext.ts          # [纯逻辑] 函数调用与选填选项表上下文分析器
    │   ├── luaApiIndex.ts             # [纯逻辑] api-index.json 加载与可写值解析器
    │   └── luaOptionsProvider.ts      # [VS Code 适配] 选填选项表参数提示与可写值补全提供器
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
4. 若新增了需要 LuaLS 特殊识别的加载函数，在 `src/lua/luaConfig.ts` 的 `TUI_GAME_RUNTIME_SPECIAL` 与 `lua-meta/<locale>/config.json` 中同步补充。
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
