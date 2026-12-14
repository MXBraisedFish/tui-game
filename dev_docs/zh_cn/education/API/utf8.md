# `utf8` 库使用教程

## 前言

本文档介绍 `utf8` 库的 Unicode 标量统计、码点互转与逐字符遍历方法，通过三个示例说明如何区分字节数、字符数与终端显示宽度，并安全处理多语言字符串。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 字节数、字符数与显示宽度   | 明确三种文本长度概念对应的接口               | [字节数字符数与显示宽度](#字节数字符数与显示宽度) |
| 示例一：统计字符长度与校验 | 逐步骤检查字符数、字节数与纯 ASCII 判定      | [示例一：统计字符长度与校验](#示例一统计字符长度与校验) |
| 示例二：码点数组与字符互转 | 使用 `codepoint_to_char` 与 `char_to_codepoint` | [示例二：码点数组与字符互转](#示例二码点数组与字符互转) |
| 示例三：逐字符遍历与位置定位 | 使用 `codepoints` 与 `char_byte_position`    | [示例三：逐字符遍历与位置定位](#示例三逐字符遍历与位置定位) |
| 常见注意点                 | 排版测量请使用 `measurement`                 | [常见注意点](#常见注意点)                         |

## 链接

| 说明                   | 链接                                         |
| ---------------------- | -------------------------------------------- |
| `utf8` 库 API 使用文档 | [utf8](../../api/utf8.md)                    |
| `measurement` 使用教程 | [measurement](./measurement.md)              |
| 模组脚本开发安全限制   | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 字节数、字符数与显示宽度

| 指标     | 对应接口                     | `"你好A"` 结果     | 典型用途                       |
| -------- | ---------------------------- | ------------------ | ------------------------------ |
| 字节数   | `utf8.byte_len(text)`        | `7`                | 体积校验、二进制与存储限制     |
| 字符数   | `utf8.len(text)`             | `3`                | 昵称字数限制、逐字打字机动画   |
| 显示宽度 | `measurement.get_text_width` | `5`（宽字符占 2 列） | 画布居中对齐、计算边框宽度     |

---

## 示例一：统计字符长度与校验

本示例分两步完成文本长度检查与 ASCII 校验。

### 步骤 1：区分字符数与字节数

```lua
local name = "勇者A"
local char_count = utf8.len(name)      -- 3（Unicode 标量数）
local byte_count = utf8.byte_len(name) -- 7（UTF-8 编码字节数）
debug.info("字符数=" .. tostring(char_count) .. ", 字节数=" .. tostring(byte_count))
```

### 步骤 2：校验昵称长度与字符集

```lua
local function is_valid_id(text)
  -- 要求全部为 ASCII 且长度在 3~12 之间
  local len = utf8.len(text)
  return utf8.is_ascii(text) and len >= 3 and len <= 12
end

debug.info("校验 hero_1：" .. tostring(is_valid_id("hero_1"))) -- true
debug.info("校验 勇者：" .. tostring(is_valid_id("勇者")))     -- false
```

**输出：**

```lua
```

---

## 示例二：码点数组与字符互转

通过 Unicode 码点生成特殊游戏图标，或将字符转为码点数组进行自定义校验与凯撒位移：

```lua
-- 1. 由 Unicode 码点构造特殊符号字符串
local symbols = utf8.codepoint_to_char({ 0x2665, 0x2605, 0x2660 }) -- "♥★♠"
debug.info("符号：" .. symbols)

-- 2. 将字符串转为码点数组（结果表带 n 计数）
local codes = utf8.char_to_codepoint("ABC")
debug.info("首字符码点：" .. tostring(codes[1])) -- 65

-- 3. 将一组 ASCII 码还原为字符串
local tag = utf8.ascii_to_char({ 84, 71 }) -- "TG"
```

**输出：**

```lua
```

---

## 示例三：逐字符遍历与位置定位

遍历每个字符的字节偏移与码点（例如统计文本中非 ASCII 字符数量，或按字符序号定位字节起点）：

```lua
local text = "Go!出发"
local non_ascii = 0

-- 逐个遍历 Unicode 标量，pos 为起始字节位置，cp 为码点
for pos, cp in utf8.codepoints(text) do
  if cp > 127 then
    non_ascii = non_ascii + 1
  end
end
debug.info("非 ASCII 字符数：" .. tostring(non_ascii)) -- 2

-- 查询第 4 个字符（"出"）在字符串中的起始 UTF-8 字节位置
local byte_pos = utf8.char_byte_position(text, 4) -- 4
```

**输出：**

```lua
```

---

## 常见注意点

- 计算文字在终端画布上的实际占列宽度时，请使用 `measurement` 库而非 `utf8.len`。
- `utf8.ascii_to_char` 仅接受 $[0, 127]$ 内的整数；批量转换单次上限为 **16384** 项。
