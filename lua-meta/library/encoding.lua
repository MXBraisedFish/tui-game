---@meta tui_game.encoding
-- Auto-generated from dev_docs/zh_cn/api/encoding.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`encoding` 用于在原始字符串与编码之间相互转换。
---@class tg.EncodingLib
encoding = {}

---将字符串编码为 Base64 字符串。
---@param text string 要编码的字符串
---@return string # 编码结果
function encoding.base64_encode(text) end

---将 Base64 字符串解码为原始字符串。
---@param data string 要解码的 Base64 字符串
---@return string # 解码结果
function encoding.base64_decode(data) end

---将字符串中的非 URL 安全字节转换为百分号编码。
---@param text string 要编码的字符串
---@return string # 编码结果
function encoding.url_encode(text) end

---将 URL 百分号编码字符串还原为原始字符串。
---@param data string 要解码的百分号编码字符串
---@return string # 解码结果
function encoding.url_decode(data) end

---将字符串的每个字节编码为两位十六进制数字。
---@param text string 要编码的字符串
---@return string # 编码结果
function encoding.hex_encode(text) end

---将偶数长度的十六进制字符串解码为原始字节。
---@param data string 要解码的十六进制字符串
---@return string # 解码结果
function encoding.hex_decode(data) end
