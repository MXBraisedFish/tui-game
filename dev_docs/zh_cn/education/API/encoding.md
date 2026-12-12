# `encoding` 库使用教程

## 前言

`encoding` 库提供 Base64、URL 百分号和十六进制（Hex）三类常用编解码方法。想把地图数据打包成一串方便玩家复制的「分享码」，或者查看二进制数据的十六进制表示时，用它就对了。

---

## 目录

| 章节               | 说明                                     | 索引                                      |
| ------------------ | ---------------------------------------- | ----------------------------------------- |
| 三种编码怎么选     | Base64、Hex 与 URL 编码的常见用途        | [三种编码怎么选](#三种编码怎么选)         |
| 入门：生成关卡分享码 | 用 Base64 把文本编码成一串分享码并还原 | [入门：生成关卡分享码](#入门生成关卡分享码) |
| 进阶：十六进制与 URL 编码 | 查看二进制字节或拼接网页链接参数     | [进阶：十六进制与-url-编码](#进阶十六进制与-url-编码) |
| 常见注意点         | 解码失败建议用 `debug.pcall` 兜底        | [常见注意点](#常见注意点)                 |

## 链接

| 说明                       | 链接                                        |
| -------------------------- | ------------------------------------------- |
| `encoding` 库 API 使用文档 | [encoding](../../api/encoding.md)           |
| `serialization` 使用教程   | [serialization](./serialization.md)         |
| 模组脚本开发安全限制       | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 三种编码怎么选

| 编解码方法                       | 特点                           | 常见场景                         |
| -------------------------------- | ------------------------------ | -------------------------------- |
| `base64_encode` / `base64_decode` | 体积较紧凑，只含可见 ASCII 字符 | 生成可复制的关卡/存档分享码      |
| `hex_encode` / `hex_decode`       | 1 字节变 2 个十六进制字符       | 调试二进制字节流、展示校验摘要   |
| `url_encode` / `url_decode`       | 转义空格、中文与特殊符号        | 拼接 `widget.link` 打开的网页 URL |

---

## 入门：生成关卡分享码

配合 `serialization.json_encode` 与 `encoding.base64_encode`，两行就能把一张自定义关卡导出成一串干净的分享码：

```lua
local level = { name = "迷宫1", width = 10, seed = 42 }
local json = serialization.json_encode(level)
local share_code = encoding.base64_encode(json)
debug.info("分享码：" .. share_code)

-- 玩家粘贴分享码后还原
local ok, decoded = debug.pcall(encoding.base64_decode, share_code)
if ok then
  local restored = serialization.json_decode(decoded)
  debug.info("还原关卡：" .. restored.name)
end
```

---

## 进阶：十六进制与 URL 编码

```lua
-- 把二进制字节转成可读的十六进制字符串
local raw = serialization.binary_pack("<I2", 1024)
debug.print(encoding.hex_encode(raw)) -- "0004"

-- 拼接带中文参数的网页链接
local query = encoding.url_encode("终端游戏")
local url = "https://example.com/search?q=" .. query
```

---

## 常见注意点

- 接收外部或玩家粘贴的字符串做解码时，非法格式会抛出同步异常，建议始终包一层 `debug.pcall`。
- `encoding` 允许输入任意原始字节（不强制 UTF-8）；常规输入上限 **1 MiB**，`hex_encode` 输入上限 **512 KiB**。
