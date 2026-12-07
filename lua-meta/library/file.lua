---@meta tui_game.file
-- Auto-generated from dev_docs/zh_cn/api/file.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.FileReadOptions
---@field encoding? string|tg.const.file 文本编码（默认: `file.AUTO`）
---@field end_of_line? string|tg.const.file 换行符规范（默认: `file.AUTO`）
---@field binary_mode? boolean 二进制模式（默认: `false`）
---@class (exact) tg.FileWriteOptions
---@field encoding? string|tg.const.file 文本编码（默认: `file.AUTO`）
---@field end_of_line? string|tg.const.file 换行符规范（默认: `file.AUTO`）
---@field binary_mode? boolean 二进制模式（默认: `false`）
---@class (exact) tg.FileListDirOptions
---@field recursive? boolean 是否递归子目录枚举（默认: `false`）
---@field extension? string|tg.const.file 仅匹配指定扩展名（默认: `file.ANY`）
---@class (exact) tg.FileRemoveOptions
---@field recursive? boolean 是否删除非空目录（递归删除）（默认: `false`）

---`file` 提供 `assets/` 目录中的异步文件操作。
---@class tg.FileLib
---@field AUTO tg.const.file 自动检测模式。 等值: `"auto"`
---@field ANY tg.const.file 全部统一模式。 等值: `"any"`
---@field CR tg.const.file 回车符。 等值: `"cr"`
---@field LF tg.const.file 换行符。 等值: `"lf"`
---@field CRLF tg.const.file 回车换行符组合。 等值: `"crlf"`
---@field UTF_8 tg.const.file UTF-8 编码。 等值: `"utf-8"`
---@field UTF_16LE tg.const.file UTF-16 小端编码。 等值: `"utf-16le"`
---@field UTF_16BE tg.const.file UTF-16 大端编码。 等值: `"utf-16be"`
---@field GBK tg.const.file GBK 编码（简体中文）。 等值: `"gbk"`
---@field GB18030 tg.const.file GB18030 编码（简体中文）。 等值: `"gb18030"`
---@field BIG5 tg.const.file BIG5 编码（繁体中文）。 等值: `"big5"`
---@field SHIFT_JIS tg.const.file Shift JIS 编码（日文）。 等值: `"shift_jis"`
---@field EUC_JP tg.const.file EUC-JP 编码（日文）。 等值: `"euc-jp"`
---@field ISO_2022_JP tg.const.file ISO-2022-JP 编码（日文）。 等值: `"iso-2022-jp"`
---@field EUC_KR tg.const.file EUC-KR 编码（韩文）。 等值: `"euc-kr"`
---@field WINDOWS_874 tg.const.file Windows-874 编码（泰文）。 等值: `"windows-874"`
---@field WINDOWS_1250 tg.const.file Windows-1250 编码（中欧）。 等值: `"windows-1250"`
---@field WINDOWS_1251 tg.const.file Windows-1251 编码（西里尔）。 等值: `"windows-1251"`
---@field WINDOWS_1252 tg.const.file Windows-1252 编码（西欧）。 等值: `"windows-1252"`
---@field WINDOWS_1253 tg.const.file Windows-1253 编码（希腊）。 等值: `"windows-1253"`
---@field WINDOWS_1254 tg.const.file Windows-1254 编码（土耳其）。 等值: `"windows-1254"`
---@field WINDOWS_1255 tg.const.file Windows-1255 编码（希伯来）。 等值: `"windows-1255"`
---@field WINDOWS_1256 tg.const.file Windows-1256 编码（阿拉伯）。 等值: `"windows-1256"`
---@field WINDOWS_1257 tg.const.file Windows-1257 编码（波罗的海）。 等值: `"windows-1257"`
---@field WINDOWS_1258 tg.const.file Windows-1258 编码（越南）。 等值: `"windows-1258"`
---@field ISO_8859_2 tg.const.file ISO-8859-2 编码（中欧）。 等值: `"iso-8859-2"`
---@field ISO_8859_3 tg.const.file ISO-8859-3 编码（南欧）。 等值: `"iso-8859-3"`
---@field ISO_8859_4 tg.const.file ISO-8859-4 编码（北欧）。 等值: `"iso-8859-4"`
---@field ISO_8859_5 tg.const.file ISO-8859-5 编码（西里尔）。 等值: `"iso-8859-5"`
---@field ISO_8859_6 tg.const.file ISO-8859-6 编码（阿拉伯）。 等值: `"iso-8859-6"`
---@field ISO_8859_7 tg.const.file ISO-8859-7 编码（希腊）。 等值: `"iso-8859-7"`
---@field ISO_8859_8 tg.const.file ISO-8859-8 编码（希伯来）。 等值: `"iso-8859-8"`
---@field ISO_8859_8_I tg.const.file ISO-8859-8-I 编码（希伯来，逻辑顺序）。 等值: `"iso-8859-8-i"`
---@field ISO_8859_10 tg.const.file ISO-8859-10 编码（北欧）。 等值: `"iso-8859-10"`
---@field ISO_8859_13 tg.const.file ISO-8859-13 编码（波罗的海）。 等值: `"iso-8859-13"`
---@field ISO_8859_14 tg.const.file ISO-8859-14 编码（凯尔特）。 等值: `"iso-8859-14"`
---@field ISO_8859_15 tg.const.file ISO-8859-15 编码（西欧）。 等值: `"iso-8859-15"`
---@field ISO_8859_16 tg.const.file ISO-8859-16 编码（东南欧）。 等值: `"iso-8859-16"`
---@field KOI8_R tg.const.file KOI8-R 编码（俄文）。 等值: `"koi8-r"`
---@field KOI8_U tg.const.file KOI8-U 编码（乌克兰）。 等值: `"koi8-u"`
---@field IBM866 tg.const.file IBM866 编码（俄文）。 等值: `"ibm866"`
---@field MACINTOSH tg.const.file Macintosh 编码（西欧）。 等值: `"macintosh"`
---@field X_MAC_CYRILLIC tg.const.file x-mac-cyrillic 编码（西里尔）。 等值: `"x-mac-cyrillic"`
file = {}

---异步读取 `assets/` 目录下的文件。
---@param path string 相对 `assets/` 的文件路径
---@param options? tg.FileReadOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"file_001"`
function file.read(path, options) end

---异步写入文件到 `assets/` 目录。
---限制: 仅游戏脚本可用。
---@param path string 相对 `assets/` 的文件路径
---@param text string 要写入的内容
---@param options? tg.FileWriteOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"file_001"`
function file.write(path, text, options) end

---异步枚举 `assets/` 目录下的条目。
---限制: 仅游戏脚本可用。
---@param path string 相对 `assets/` 目录路径
---@param options? tg.FileListDirOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"file_001"`
function file.list_dir(path, options) end

---异步创建指定目录到 `assets/` 目录。
---限制: 仅游戏脚本可用。
---@param path string 相对 `assets/` 目录路径
---@return string # 事件 ID，格式如 `"file_001"`
function file.create_dir(path) end

---异步删除 `assets/` 目录下指定文件或目录。
---限制: 仅游戏脚本可用。
---@param path string 相对 `assets/` 的路径
---@param options? tg.FileRemoveOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"file_001"`
function file.remove(path, options) end

---判断 `assets/` 目录下的指定文件或目录是否存在。
---@param path string 相对 `assets/` 的路径
---@return boolean # 文件或目录是否存在
function file.exists(path) end
