# `string` 库使用教程

## 前言

`string` 库用于处理游戏中的各种文本：大小写转换、分割、格式化拼接、Lua 模式匹配、正则表达式，以及把带颜色标签的富文本转为纯文本。

---

## 目录

| 章节                   | 说明                                       | 索引                                            |
| ---------------------- | ------------------------------------------ | ----------------------------------------------- |
| 与原生 Lua 的重要改进  | 按 Unicode 字符计数与内置正则支持          | [与原生 Lua 的重要改进](#与原生-lua-的重要改进) |
| 入门：常用文本处理与格式化 | `sub`、`split`、`rep`、`format`          | [入门：常用文本处理与格式化](#入门常用文本处理与格式化) |
| 进阶：模式匹配与正则表达式 | Lua 模式与 `regex_*` 怎么选              | [进阶：模式匹配与正则表达式](#进阶模式匹配与正则表达式) |
| 进阶：剥离富文本标签   | 使用 `string.rich_text_to_plain_text`      | [进阶：剥离富文本标签](#进阶剥离富文本标签)     |
| 常见注意点             | 选项表传参、不使用冒号调用与长度上限       | [常见注意点](#常见注意点)                       |

## 链接

| 说明                         | 链接                                                      |
| ---------------------------- | --------------------------------------------------------- |
| `string` 库 API 使用文档     | [string](../../api/string.md)                             |
| Lua 模式与正则表达式语法规范 | [Lua 模式与正则表达式语法规范](../../format/REGEX.md)     |
| 富文本语法                   | [富文本语法](../../format/RICH_TEXT.md)                   |

---

## 与原生 Lua 的重要改进

1. **按字符而不是按字节索引**：像 `string.sub("你好世界", 1, { finish = 2 })` 会正确截取 `"你好"`，不会把中文截成乱码！
2. **原生支持正则表达式**：除了轻量级的 Lua 模式（`find`/`match`/`gsub`），还提供了一整套 `regex_*` 方法（`regex_test`、`regex_find`、`regex_gsub`、`regex_split` 等）。
3. **统一函数调用**：所有方法都写成 `string.xxx(text, ...)`，不支持 `text:xxx()` 冒号调用。

---

## 入门：常用文本处理与格式化

```lua
-- 大小写与按字符截取
local upper = string.upper("score") -- "SCORE"
local head = string.sub("终端游戏开发", 1, { finish = 4 }) -- "终端游戏"

-- 重复拼接（非常适合画分隔线）
local line = string.rep("-", 10) -- "----------"
local joined = string.rep("★", 3, { sep = " " }) -- "★ ★ ★"

-- 按分隔符拆分（返回带 n 计数的混合表）
local tags = string.split("fire,ice,wind", ",")
debug.print(tags[1]) -- "fire"

-- 格式化模板
local hud = string.format("HP: %03d / %03d  金币: %d", 45, 100, 320)
```

---

## 进阶：模式匹配与正则表达式

简单的提取、替换用 Lua 模式就够了；遇到复杂格式校验（比如校验指令格式、多分支匹配）可以用 `regex_*`，配合长字符串 `[[...]]` 写正则能省去双重反斜杠：

```lua
-- Lua 模式：把所有数字加上括号
local res = string.gsub("Lv12 HP340", "%d+", "[%0]")
-- "Lv[12] HP[340]"

-- 正则表达式：判断是否符合 "/tp x y" 指令格式
local ok = string.regex_test("/tp 10 20", [[^/tp\s+\d+\s+\d+$]])
-- true
```

模式与正则语法速查见文档⌊[Lua 模式与正则表达式语法规范](../../format/REGEX.md)⌉。

---

## 进阶：剥离富文本标签

如果你想把一段带颜色标签和占位符的富文本转换成纯文本（比如用来写入日志或剪贴板），可以用 `string.rich_text_to_plain_text`：

```lua
local plain = string.rich_text_to_plain_text(
  "f%得分：<fg:bright_green>{value:score}</fg>",
  { rich_params = { score = 999 } }
)
-- "得分：999"
```

---

## 常见注意点

- 选填参数都在末尾选项表里，例如 `string.sub(s, 2, { finish = 4 })`、`string.find(s, "a.b", { plain = true })`。
- `string.split` 不允许传空分隔符 `""`。
- 单次字符串输入/输出上限为 **1 MiB**，模式与正则上限 **8 KiB**，详见文档⌊[模组脚本开发安全限制-文本与数据库](../../format/SAFE.md#文本与数据库)⌉。
