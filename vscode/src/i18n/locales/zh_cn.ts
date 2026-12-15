/**
 * 简体中文文案表（所有界面提示、日志与配置文件校验消息均集中在此，便于后续扩展多语言）。
 */
export const zhCnMessages = {
  statusBarText: "$(game) TUI GAME",
  statusBarTooltipGame: "已识别 TUI GAME 游戏包（已启用 Lua 5.4 补全与配置校验，已屏蔽 npm 扫描）",
  statusBarTooltipScreensaver: "已识别 TUI GAME 屏保包（已启用 Lua 5.4 补全与配置校验，已屏蔽 npm 扫描）",
  statusBarTooltipUnknown: "已识别 TUI GAME 模组包（请在 package.json 中将 type 设置为 \"game\" 或 \"screensaver\"）",
  refreshActiveNotice: "已为 {count} 个 TUI GAME 工作区目录刷新环境与配置校验。",
  refreshEmptyNotice: "当前工作区未检测到声明 \"package\": \"tui game\" 的根目录 package.json。",

  // JSON 语法与结构错误
  jsonSyntaxError: "JSON 语法错误：{detail}",
  jsonDuplicateKey: "存在重复字段 \"{key}\"。",
  jsonRootMustBeObject: "配置文件根节点必须为 JSON 对象（{{}}）。",

  // 通用字段校验消息
  missingRequiredField: "缺少必填字段 \"{field}\"。",
  unknownField: "存在未知字段 \"{field}\"。",
  expectedType: "字段 \"{field}\" 类型不合法，期望为 {expected}。",
  expectedNonEmptyString: "字段 \"{field}\" 必须为非空字符串。",
  expectedNonEmptyArray: "字段 \"{field}\" 必须为非空数组。",
  expectedAllowedValue: "字段 \"{field}\" 的值不合法，仅允许：{allowed}。",
  expectedNonNegativeInteger: "字段 \"{field}\" 必须为大于或等于 0 的整数。",
  expectedPositiveInteger: "字段 \"{field}\" 必须为正整数。",

  // 语言配置表
  langTableInvalidType: "字段 \"{field}\" 必须为字符串或语言配置表对象（type 为 \"text\" 或 \"i18n\"）。",
  langTableInvalidKind: "语言配置表 \"{field}.type\" 的值不合法，仅允许：\"text\"、\"i18n\"。",

  // package.json 专项校验
  invalidModId: "字段 \"mod_id\" 仅允许包含英文字母、数字和下划线（_），且不能为空。",
  invalidApiVersion: "字段 \"api_version\" 版本区间语法不合法：{reason}。",
  apiVersionEmpty: "表达式不能为空",
  apiVersionUnexpectedToken: "存在多余内容或缺少空格分隔",
  apiVersionMaxDepth: "括号嵌套层数超过 64 层上限",
  apiVersionMissingCloseParen: "缺少右括号 \")\"",
  apiVersionExpectedVersion: "缺少 major.minor 版本号或通配符",
  apiVersionExpectedMajorMinor: "版本号必须为 major.minor 两段格式",
  apiVersionInvalidOperator: "存在无效的比较运算符",
  apiVersionWildcardOperator: "通配符仅支持无运算符、\"=\" 或 \"!=\"",
  apiVersionInvalidComponent: "版本号分段必须为非负整数或 \"*\"",
  apiVersionOutOfRange: "版本号数值超出 32 位无符号整数范围",

  // display.json 专项校验
  invalidAssetExtension: "字段 \"{field}\" 的文件扩展名与类型 \"{assetType}\" 不匹配，仅接受：{extensions}。",

  // actions.json 专项校验
  actionIdEmpty: "动作 ID 不能为空字符串。",
  actionKeysTooManyBindings: "字段 \"{field}\" 最多包含 2 组按键绑定（最大 2×2）。",
  actionKeysBindingMustBeArray: "字段 \"{field}\" 中的每组按键绑定必须为字符串数组。",
  actionKeysBindingLength: "字段 \"{field}\" 中的每组按键绑定需包含 1～2 个按键代码。",
  actionKeyInvalidCode: "字段 \"{field}\" 包含无效的物理按键代码 \"{code}\"。",

  // 配置文件路径与资源存在性校验
  unsafeRelativePath: "字段 \"{field}\" 的路径 \"{path}\" 非法（不允许绝对路径或越界跳出 {rootDir}）。",
  assetFileNotFound: "字段 \"{field}\" 指向的资源文件不存在：{resolvedPath}。",
  assetPathNotFile: "字段 \"{field}\" 指向的路径不是普通文件：{resolvedPath}。",
  entryScriptNotFound: "字段 \"entry\" 指向的入口脚本不存在：{resolvedPath}。",
  entryMissingCallbacks: "入口脚本 {entry} 缺少必需的生命周期方法：{callbacks}。",
  entryLocalOnlyCallbacks: "入口脚本 {entry} 中的 {callbacks} 使用了 local 声明，必须定义为全局方法。",
  entryNonFunctionCallbacks: "入口脚本 {entry} 中的 {callbacks} 赋值不是函数，必须定义为方法。",
  entryMissingSaveGame: "game.json 已启用 save_game，但入口脚本 {entry} 缺少全局 SaveGame 方法。",
  entryMissingSaveBest: "game.json 已启用 best_score.enable，但入口脚本 {entry} 缺少全局 SaveBest 方法。",
  entryUnusedSaveGame: "game.json 未启用 save_game，入口脚本 {entry} 中的 SaveGame 方法不会被调用。",
  entryUnusedSaveBest: "game.json 未启用 best_score.enable，入口脚本 {entry} 中的 SaveBest 方法不会被调用。",
  entryScreensaverDisallowedSave: "屏保入口脚本 {entry} 中定义了仅游戏可用的方法：{callbacks}。",
  languageDirNotFound: "声明的语言目录不存在：assets/language/{lang}/。",

  // 配置文件 i18n Key 存在性校验
  i18nKeyMissingInLanguages: "i18n 键 \"{key}\" 在以下语言的 {file} 中未定义：{languages}。",
  i18nFileMissingInLanguages: "i18n 翻译文件 {file} 在以下语言目录中不存在：{languages}。",
  i18nFileInvalidInLanguages: "i18n 翻译文件 {file} 在以下语言中格式无效（需为单层字符串键值 JSON 对象）：{languages}。",

  // Lua i18n.get_value 校验
  luaI18nEmptyNamespace: "i18n.get_value 的命名空间参数不能为空。",
  luaI18nEmptyKey: "i18n.get_value 的翻译键参数不能为空。",
  luaI18nUnknownNamespace: "i18n 命名空间 \"{namespace}\" 在当前语言目录中不存在（未找到 assets/language/<lang>/{namespace}.json）。",
  luaI18nMissingKey: "i18n 键 \"{namespace}.{key}\" 在以下语言中未定义：{languages}。",

  // 富文本语法校验（format/RICH_TEXT.md）
  richTextUnclosedTag: "富文本样式标签 \"<\" 未闭合。",
  richTextUnclosedPlaceholder: "富文本替换标签 \"{\" 未闭合。",
  richTextUnknownTag: "未知或大小写不合法的富文本样式标签 \"<{tag}>\"（语法区分大小写）。",
  richTextInvalidColor: "富文本颜色值 \"{color}\" 不合法（支持终端色、reverse、6 位 #RRGGBB 或 rgb(r,g,b)）。",
  richTextInvalidPlaceholder: "富文本替换标签 \"{{content}}\" 不合法，仅支持 value:<键>、key:<动作ID> 或 key_default:<动作ID>。",
  richTextEmptyPlaceholderKey: "富文本替换标签 \"{kind}:\" 缺少键名或动作 ID。",
  richTextUnknownAction: "富文本按键替换引用的动作 ID \"{action}\" 未在 actions.json 中定义。",
  richTextUnclosedStyle: "富文本样式标签 \"<{tag}>\" 未显式关闭（缺少 \"</{closeTag}>\" 或 \"<reset>\"）。",

  // Lua API 路径与模块导入校验
  luaPathEmpty: "{api} 的路径参数不能为空。",
  luaPathTooLong: "{api} 的路径长度超过 8192 字节上限。",
  luaPathContainsNul: "{api} 的路径不允许包含 NUL 空字符。",
  luaPathAbsoluteNotAllowed: "{api} 不允许绝对路径 \"{path}\"，必须使用相对 {rootDir} 的路径。",
  luaPathParentTraversal: "{api} 的路径 \"{path}\" 包含 \"..\"，不允许越界跳出 {rootDir}。",
  luaPathInvalidSegment: "{api} 的路径 \"{path}\" 包含非法字符、尾部空格/点号或系统保留文件名。",
  luaPathEscapesRoot: "{api} 的路径 \"{path}\" 解析后超出 {rootDir} 沙箱范围。",
  luaPathRootDisallowed: "{api} 的路径不能直接指向 {rootDir} 根目录本身。",
  luaPathMaxDepthExceeded: "{api} 的目录嵌套深度超过 {maxDepth} 层上限。",
  luaPathInvalidLinkScheme: "{api} 不支持协议 \"{scheme}://\"，仅允许 http://、https:// 或相对 assets/ 的路径。",
  luaPathInvalidLinkUrl: "{api} 的链接 URL \"{path}\" 格式不合法。",
  luaPathInvalidExtension: "{api} 不支持扩展名 \"{ext}\"，仅允许：{allowed}。",
  luaPathRootDirMissing: "{api} 所需的根目录 {rootDir} 当前不存在。",
  luaPathNotFile: "{api} 期望文件路径，但 {resolvedPath} 不是普通文件。",
  luaPathNotDirectory: "{api} 期望目录路径，但 {resolvedPath} 不是目录。",
  luaModuleNotFound: "{api} 指向的 Lua 模块不存在：{resolvedPath}。",
  luaModuleTooLarge: "Lua 模块文件超过 1 MiB 大小限制：{resolvedPath}。",
  luaModuleBytecodeNotAllowed: "Lua 模块不允许使用编译字节码文件：{resolvedPath}。",
  luaModuleInvalidUtf8: "Lua 模块文件必须是合法的 UTF-8 文本：{resolvedPath}。",
  luaImageAutoExtNotFound: "{api} 指向的图片文件不存在（已尝试 {candidates}）。",
  luaDirNotFound: "{api} 指向的目录不存在：{resolvedPath}。",
  luaAssetNotFound: "{api} 指向的资源路径不存在：{resolvedPath}。",
  luaPathParentDirMissing: "{api} 写入目标的父目录不存在：{parentPath}（引擎不会自动创建缺失父目录）。",
  luaPathParentNotDirectory: "{api} 写入目标的父路径不是目录：{parentPath}。",

  // 生命周期回调与阶段规范检查（format/LIFECYCLE.md）
  lifecycleParamMissing: "生命周期回调 \"{name}\" 缺少回调参数（当前 {actual} 个，期望 {expected} 个：{signature}），建议补全参数声明。",
  lifecycleParamExtra: "生命周期回调 \"{name}\" 参数过多（当前 {actual} 个，期望 {expected} 个：{signature}），多余参数恒为 nil。",
  lifecycleParamExtraZero: "生命周期回调 \"{name}\" 不接收任何参数，当前声明了 {actual} 个多余参数（建议改为 {name}()）。",
  lifecycleParamVararg: "生命周期回调 \"{name}\" 使用了可变参数 \"...\"，建议按规范显式声明为 {signature}。",
  lifecycleReturnIgnored: "引擎会忽略 \"{name}\" 的返回值，建议移除返回值或仅使用裸 return 提前返回。",
  lifecycleReturnExtraValues: "\"{name}\" 返回了多个值，引擎仅读取第一个返回值，其余值会被忽略。",
  lifecycleSaveGameMissingReturn: "SaveGame 必须返回一个非 nil 且可 JSON 序列化的值或表，当前缺少 return 语句。",
  lifecycleSaveGameInvalidReturn: "SaveGame 的返回值不能为 nil 或函数，必须返回可 JSON 序列化的非 nil 单值或表。",
  lifecycleSaveBestMissingReturn: "SaveBest 必须返回包含 best_string 字段的对象表，当前缺少 return 语句。",
  lifecycleSaveBestMustReturnTable: "SaveBest 必须返回可序列化的对象表（不能返回 nil、基本类型或函数）。",
  lifecycleSaveBestMissingBestString: "SaveBest 返回的对象表缺少必填字段 \"best_string\"（字符串或语言配置表）。",
  lifecycleSaveBestInvalidBestString: "SaveBest 返回表中的 \"best_string\" 字段不合法，必须为字符串或语言配置表（type 为 \"text\" 或 \"i18n\"）。",
  lifecycleSaveBestInvalidValue: "SaveBest 返回表中的 \"value\" 字段不合法，必须为键值对对象表且每项为字符串或语言配置表（数值需先用 tostring 转换）。",
  lifecycleManualCallbackCall: "不建议手动调用官方生命周期回调 \"{name}()\"，该回调应由引擎按生命周期自动调度。",
  lifecycleDrawOutsideRender: "不建议在 \"{phase}\" 回调中调用绘制接口 \"{api}\"，建议统一在 Render() 中管理所有绘制调用。",
  lifecycleDrawTopLevel: "不建议在脚本顶层作用域调用绘制接口 \"{api}\"，建议统一在 Render() 中管理所有绘制调用。",
  lifecycleForbiddenCallInPhase: "禁止在 \"{phase}\" 回调中调用 \"{api}()\"，运行时会直接触发阶段错误。",
  lifecycleRequiresActiveCallback: "\"{api}()\" 仅允许在活动回调期间调用，不可在脚本顶层加载阶段调用（运行时会触发 E_PHASE 错误）。",
  lifecycleForbiddenCallInEffect: "禁止在 effect 着色器回调中调用 \"{api}()\"，运行时会直接触发 E_PHASE 错误。",
  lifecycleGameApiInScreensaver: "屏保脚本中禁止调用仅游戏可用的接口 \"{api}()\"（运行时会触发 E_PERMISSION 错误）。",
  lifecycleQuickFixParams: "将 {name} 参数修正为 {signature}",

  // 必需配置文件与目录缺失通知
  missingRequiredPackageItemsGame: "TUI GAME 游戏包 \"{folder}\" 缺少必需文件/目录：{items}。",
  missingRequiredPackageItemsScreensaver: "TUI GAME 屏保包 \"{folder}\" 缺少必需文件/目录：{items}。",

  // 屏保事件筛选提示
  eventGameOnlyInScreensaver: "屏保会话不会收到 \"{eventType}\" 事件（仅游戏会话可用），该事件判断分支不会触发。",
} as const;

export type MessageKey = keyof typeof zhCnMessages;
export type MessageCatalog = Record<MessageKey, string>;
