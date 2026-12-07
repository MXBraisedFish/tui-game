---@meta tui_game.i18n
-- Auto-generated from dev_docs/zh_cn/api/i18n.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.I18nCreateOptions
---@field language_code? string 首选语言代码（默认: 程序当前语言代码）
---@field callback_language_code? string 回退语言代码（默认: `"en_us"`）
---@class (exact) tg.I18nGetValueOptions
---@field callback? string 查询失败后的回退文本（默认: 程序的缺失键提示）
---@class (exact) tg.I18nReloadOptions
---@field language_code? string 首选语言代码（默认: 程序当前语言代码）
---@field callback_language_code? string 回退语言代码（默认: `"en_us"`）

---`i18n` 用来异步加载语言资源，并按命名空间和键名读取翻译文本。
---@class tg.I18nLib
i18n = {}

---请求创建语言实例。
---@param options? tg.I18nCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"i18n_001"`
function i18n.create(options) end

---按命名空间和键名查询翻译文本。
---@param namespace string 语言资源命名空间
---@param key string 要查询的键名
---@param options? tg.I18nGetValueOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 查询到或回退的文本
function i18n.get_value(namespace, key, options) end

---获取程序当前使用的语言代码。
---@return string # 程序当前语言代码
function i18n.get_language_code() end

---请求重新加载现有语言实例。
---@param options? tg.I18nReloadOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"i18n_001"`
function i18n.reload(options) end
