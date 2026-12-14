# `string` 库使用教程

## 前言

本文档介绍 `string` 库的常用文本处理、格式化拼接、模式与正则表达式匹配以及富文本剥离功能，通过三个示例展示文本操作在脚本开发中的常见写法。

---

## 目录

| 章节                         | 说明                                       | 索引                                              |
| ---------------------------- | ------------------------------------------ | ------------------------------------------------- |
| 与原生 Lua 的主要差异        | Unicode 字符索引、内置正则与选项表传参     | [与原生-lua-的主要差异](#与原生-lua-的主要差异)   |
| 示例一：基础文本截取与格式化 | 逐步骤演示 `sub`、`split`、`rep` 与 `format` | [示例一：基础文本截取与格式化](#示例一基础文本截取与格式化) |
| 示例二：模式匹配与正则校验   | 使用 Lua 模式、自定义替换函数与 `regex_*` 校验 | [示例二：模式匹配、自定义替换函数与正则校验](#示例二模式匹配自定义替换函数与正则校验) |
| 示例三：提取标签与剥离富文本 | 使用 `gmatch` 与 `rich_text_to_plain_text` | [示例三：提取标签与剥离富文本](#示例三提取标签与剥离富文本) |
| 常见注意点                   | 禁止冒号调用、空分隔符与长度上限           | [常见注意点](#常见注意点)                         |

## 链接

| 说明                         | 链接                                                      |
| ---------------------------- | --------------------------------------------------------- |
| `string` 库 API 使用文档     | [string](../../api/string.md)                             |
| Lua 模式与正则表达式语法规范 | [Lua 模式与正则表达式语法规范](../../format/REGEX.md)     |
| 富文本语法                   | [富文本语法](../../format/RICH_TEXT.md)                   |

---

## 与原生 Lua 的主要差异

- **按 Unicode 字符索引**：`string.sub`、`string.reverse` 等均按字符而非字节计算位置，截取多字节字符不会产生乱码。
- **内置正则表达式**：除 Lua 模式（`find`/`match`/`gsub`）外，额外提供完整的 `regex_*` 方法族。
- **统一函数形式**：所有方法须写作 `string.xxx(text, ...)`，不支持 `text:xxx()` 冒号调用。

---

## 示例一：基础文本截取与格式化

本示例分两步演示文本截取、拆分、重复拼接与模板格式化。

### 步骤 1：大小写转换、按字符截取与拆分

```lua
local title = string.upper("stage 01")                         -- "STAGE 01"
local head = string.sub("终端游戏引擎", 1, { finish = 4 })     -- "终端游戏"（按字符截取）
local parts = string.split("fire,ice,wind", ",")               -- 返回带 n 计数的混合表
debug.info(title .. " | " .. head .. " | 首元素=" .. parts[1])
```

### 步骤 2：重复字符与格式化状态栏

```lua
local stars = string.rep("★", 3, { sep = " " })                -- "★ ★ ★"
local hud = string.format("HP %03d/%03d | 金币 %d | %s", 45, 100, 320, stars)
debug.info(hud)
```

**输出：**

```lua
```

---

## 示例二：模式匹配、自定义替换函数与正则校验

简单提取与替换可用 Lua 模式；需要动态计算替换文本时，可在 `string.gsub` 或 `string.regex_gsub` 的 `repl` 参数传入自定义函数；复杂格式校验则可使用 `regex_*` 系列接口，配合 Lua 长字符串 `[[...]]` 避免双重反斜杠转义：

> **自定义替换函数（`repl`）约定**：
> - **传入参数数量**：若模式/正则中声明了 $n$ 个捕获组，按顺序传入 $n$ 个捕获值（未命中的可选捕获传 `nil`）；若未声明任何捕获组，则固定传入 **1 个参数**（完整匹配到的子串）。
> - **返回值（1 个）**：返回 `string` 或数字作为替换文本；返回 `nil` 或 `false` 表示保留原匹配文本不做替换（返回其他类型会抛出异常）。

```lua
-- 1. Lua 模式：传入自定义替换函数，将数值翻倍（无捕获组时传入 1 个完整匹配串）
local doubled, count = string.gsub("Lv12 HP340", "%d+", function(num_str)
  return tostring(tonumber(num_str) * 2)
end)
debug.info(doubled .. "（共替换 " .. tostring(count) .. " 处）")

-- 2. 带多个捕获组的自定义替换函数：依次接收 2 个捕获值 (key, val)
local masked = string.regex_gsub("atk=10 def=5", [[(\w+)=(\d+)]], function(key, val)
  if key == "def" then
    return false -- 返回 false/nil 保留原匹配 "def=5"
  end
  return key .. ":" .. tostring(tonumber(val) + 5)
end)
debug.info(masked)

-- 3. 正则表达式：校验玩家输入的指令是否符合 "/tp x y" 格式
local cmd = "/tp 12 34"
if string.regex_test(cmd, [[^/tp\s+\d+\s+\d+$]]) then
  local captures = string.regex_match(cmd, [[^/tp\s+(\d+)\s+(\d+)$]])
  debug.info("传送目标：(" .. captures[1] .. ", " .. captures[2] .. ")")
end
```

**输出：**

```lua
```

---

## 示例三：提取标签与剥离富文本

遍历一段文本中的全部匹配项，或将带样式标签的富文本还原为纯文本（适用于写入日志或系统剪贴板）：

```lua
-- 1. 使用 gmatch 迭代提取所有形如 #tag 的标签
local note = "任务 #主线 前往 #森林 寻找宝藏"
for captures in string.gmatch(note, "#([^%s]+)") do
  debug.info("发现标签：" .. captures[1])
end

-- 2. 将带动态参数的富文本转为纯文本
local rich = "f%得分：<fg:bright_green>{value:score}</fg>  状态：<b>通关</b>"
local plain = string.rich_text_to_plain_text(rich, {
  rich_params = { score = 1280 },
})
debug.info(plain)
```

**输出：**

```lua
```

---

## 常见注意点

- 选填参数均在末尾选项表中，例如 `string.find(text, "a.b", { plain = true })`、`string.gsub(text, "%d+", "0", { limit = 2 })`。
- `string.split` 禁止传入空分隔串 `""`。
- 完整模式与正则语法见文档⌊[Lua 模式与正则表达式语法规范](../../format/REGEX.md)⌉；安全上限见文档⌊[模组脚本开发安全限制-文本与数据库](../../format/SAFE.md#文本与数据库)⌉。
