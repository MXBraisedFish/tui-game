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

  // 富文本语法校验（format/RICH_TEXT.md）
  richTextUnclosedTag: "富文本样式标签 \"<\" 未闭合。",
  richTextUnclosedPlaceholder: "富文本替换标签 \"{\" 未闭合。",
  richTextUnknownTag: "未知或大小写不合法的富文本样式标签 \"<{tag}>\"（语法区分大小写）。",
  richTextInvalidColor: "富文本颜色值 \"{color}\" 不合法（支持终端色、reverse、6 位 #RRGGBB 或 rgb(r,g,b)）。",
  richTextInvalidPlaceholder: "富文本替换标签 \"{{content}}\" 不合法，仅支持 value:<键>、key:<动作ID> 或 key_default:<动作ID>。",
  richTextEmptyPlaceholderKey: "富文本替换标签 \"{kind}:\" 缺少键名或动作 ID。",
  richTextUnknownAction: "富文本按键替换引用的动作 ID \"{action}\" 未在 actions.json 中定义。",
  richTextUnclosedStyle: "富文本样式标签 \"<{tag}>\" 未显式关闭（缺少 \"</{closeTag}>\" 或 \"<reset>\"）。",
} as const;

export type MessageKey = keyof typeof zhCnMessages;
export type MessageCatalog = Record<MessageKey, string>;
