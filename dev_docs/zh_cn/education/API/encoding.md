# `encoding` 库使用教程

## 前言

本文档介绍 `encoding` 库提供的 Base64、Hex（十六进制）与 URL 百分号编解码能力，通过三个示例说明如何生成关卡分享码、查看二进制字节以及安全拼接网页链接参数。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 三种编码对比               | Base64、Hex 与 URL 编码的特点与适用场景      | [三种编码对比](#三种编码对比)                     |
| 示例一：制作与还原关卡分享码 | 逐步骤用 Base64 导出并安全解析分享码         | [示例一：制作与还原关卡分享码](#示例一制作与还原关卡分享码) |
| 示例二：查看二进制数据的十六进制 | 使用 `hex_encode` / `hex_decode` 处理原始字节 | [示例二：查看二进制数据的十六进制](#示例二查看二进制数据的十六进制) |
| 示例三：编码与解析 URL 查询参数 | 使用 `url_encode` / `url_decode` 构造外链    | [示例三：编码与解析-url-查询参数](#示例三编码与解析-url-查询参数) |
| 常见注意点                 | 解码异常兜底与输入体积上限                   | [常见注意点](#常见注意点)                         |

## 链接

| 说明                       | 链接                                         |
| -------------------------- | -------------------------------------------- |
| `encoding` 库 API 使用文档 | [encoding](../../api/encoding.md)            |
| `serialization` 使用教程   | [serialization](./serialization.md)          |
| 模组脚本开发安全限制       | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 三种编码对比

| 方法                              | 特点                         | 常见用途                         |
| --------------------------------- | ---------------------------- | -------------------------------- |
| `base64_encode` / `base64_decode` | 体积紧凑、仅含可见 ASCII     | 导出可复制粘贴的关卡或配置分享码 |
| `hex_encode` / `hex_decode`       | 每字节转为 2 个十六进制字符  | 调试二进制字节流、展示校验值     |
| `url_encode` / `url_decode`       | 转义空格、非 ASCII 与保留符号 | 拼接带查询参数的 `widget.link` 网址 |

---

## 示例一：制作与还原关卡分享码

本示例分两步将关卡表编码为紧凑分享码，并安全还原。

### 步骤 1：序列化后编码为 Base64

```lua
local level = { name = "迷宫1", width = 12, seed = 42 }

-- 先转为 JSON 字符串，再做 Base64 编码
local json = serialization.json_encode(level)
local share_code = encoding.base64_encode(json)
debug.info("关卡分享码：" .. share_code)
```

### 步骤 2：用 `debug.pcall` 安全解码外部输入

```lua
local function import_share_code(code_text)
  -- 外部粘贴的内容可能损坏，解码前用 debug.pcall 兜底
  local ok, raw_json = debug.pcall(encoding.base64_decode, code_text)
  if not ok then
    debug.warn("分享码格式非法")
    return nil
  end
  local ok_json, parsed = debug.pcall(serialization.json_decode, raw_json)
  return ok_json and parsed or nil
end
```

**输出：**

```lua
```

---

## 示例二：查看二进制数据的十六进制

`encoding` 接受任意原始字节字符串（不要求合法 UTF-8），非常适合配合 `serialization.binary_pack` 检查二进制结构：

```lua
-- 将两个 16 位无符号整数按小端序打包（共 4 字节）
local bytes = serialization.binary_pack("<I2 I2", 1, 256)

-- 转为十六进制字符串查看具体字节排列
local hex = encoding.hex_encode(bytes) -- "01000001"
debug.info("十六进制：" .. hex)

-- 反向还原为原始字节再解包
local raw = encoding.hex_decode(hex)
local values = serialization.binary_unpack("<I2 I2", raw)
debug.info("解包结果：" .. tostring(values[1]) .. ", " .. tostring(values[2]))
```

**输出：**

```lua
```

---

## 示例三：编码与解析 URL 查询参数

向 `widget.link` 构造带中文或空格的查询网址时，先对参数值执行 `url_encode`：

```lua
local keyword = "TUI GAME 教程"
local encoded = encoding.url_encode(keyword)
local url = "https://example.com/search?q=" .. encoded

-- 需要还原展示原始查询词时执行 url_decode
local restored = encoding.url_decode(encoded)
debug.info("外链：" .. url .. " | 原词：" .. restored)
```

**输出：**

```lua
```

---

## 常见注意点

- 遇到非法 Base64、奇数长度或含非十六进制字符的 Hex、不完整百分号转义时，解码函数会抛出同步异常，建议统一包裹 `debug.pcall`。
- 常规输入与解码输出上限为 **1 MiB**，`hex_encode` 输入上限为 **512 KiB**。
