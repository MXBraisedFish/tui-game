---@meta tui_game.serialization
-- Auto-generated from dev_docs/zh_cn/api/serialization.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.SerializationBinaryUnpackOptions
---@field position? integer 从 1 开始的起始字节位置（默认: `1`）

---`serialization` 提供多种格式的数据编码和解码。
---@class tg.SerializationLib
---@field NULL any JSON / YAML 文件中的 `null`。
serialization = {}

---将 Lua 值编码为 JSON 字符串。
---@param value any 要编码的 Lua 值
---@return string # JSON 字符串
function serialization.json_encode(value) end

---将 JSON 字符串解码为 Lua 值。
---@param text string JSON 字符串
---@return any # 解码结果
function serialization.json_decode(text) end

---将二维数组表编码为 CSV 字符串。
---@param rows table 二维数组表
---@return string # CSV 字符串
function serialization.csv_encode(rows) end

---将 CSV 字符串解码为二维数组表。
---@param text string CSV 字符串
---@return table # 二维数组表
function serialization.csv_decode(text) end

---将 Lua 值编码为 YAML 字符串。
---@param value any 要编码的 Lua 值
---@return string # YAML 字符串
function serialization.yaml_encode(value) end

---将 YAML 字符串解码为 Lua 值。
---@param text string YAML 字符串
---@return any # 解码结果
function serialization.yaml_decode(text) end

---将 Lua 值编码为 TOML 字符串。
---@param value table 要编码的 Lua 表
---@return string # TOML 字符串
function serialization.toml_encode(value) end

---将 TOML 字符串解码为 Lua 值。
---@param text string TOML 字符串
---@return any # 解码结果
function serialization.toml_decode(text) end

---将 Lua 表编码为 INI 字符串。
---@param value table 要编码的 Lua 表
---@return string # INI 字符串
function serialization.ini_encode(value) end

---将 INI 字符串解码为 Lua 表。
---@param text string INI 字符串
---@return table # 解码结果对象表
function serialization.ini_decode(text) end

---将 Lua 值编码为 XML 字符串。
---@param value table 要编码的 Lua 表
---@return string # XML 字符串
function serialization.xml_encode(value) end

---将 XML 字符串解码为 Lua 值。
---@param text string XML 字符串
---@return table # 解码结果对象表
function serialization.xml_decode(text) end

---按格式串将数据打包为二进制字符串。
---@param format string 打包格式串
---@param ... any 打包的数据
---@return string # 打包后的二进制字符串
function serialization.binary_pack(format, ...) end

---按格式串从二进制字符串中解包数据。
---@param format string 解包格式串
---@param data string 二进制数据，可包含任意字节
---@param options? tg.SerializationBinaryUnpackOptions 可选配置表（可省略或传入空表 `{}`）
---@return table values 按格式顺序解出的数据数组表
---@return integer next_position 下一次解包的起始字节位置
function serialization.binary_unpack(format, data, options) end

---返回按格式串打包所需的总字节数。
---@param format string 打包格式串
---@return integer # 打包所需总字节数
function serialization.binary_packsize(format) end
