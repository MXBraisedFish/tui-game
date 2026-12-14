# `serialization` 库使用教程

## 前言

本文档介绍 `serialization` 库支持的多格式编解码能力，通过三个示例展示 JSON 配置文件读写、CSV 数值表解析以及二进制数据打包与解包的基本用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 支持格式速览               | 7 种数据格式的特点与适用场景                 | [支持格式速览](#支持格式速览)                     |
| 示例一：JSON 编码与安全解码 | 逐步骤演示 Lua 表与 JSON 文本的双向转换      | [示例一：json-编码与安全解码](#示例一json-编码与安全解码) |
| 示例二：解析 CSV 数值配置表 | 读取二维表格数据并转换为游戏道具表           | [示例二：解析-csv-数值配置表](#示例二解析-csv-数值配置表) |
| 示例三：紧凑二进制打包与解包 | 使用格式串打包定长数据并计算字节占用         | [示例三：紧凑二进制打包与解包](#示例三紧凑二进制打包与解包) |
| 常见注意点                 | `serialization.NULL`、表结构约束与大小上限   | [常见注意点](#常见注意点)                         |

## 链接

| 说明                           | 链接                                                                   |
| ------------------------------ | ---------------------------------------------------------------------- |
| `serialization` 库 API 使用文档 | [serialization](../../api/serialization.md)                            |
| 多格式序列化与反序列化规范     | [多格式序列化与反序列化规范](../../format/SERIALIZATION_FORMATS.md)    |
| Lua 二进制格式字符串的语法规范 | [Lua 二进制格式字符串的语法规范](../../format/BINARY_FORMAT_STRING.md) |

---

## 支持格式速览

| 格式   | 编解码方法                      | 适用场景                             |
| ------ | ------------------------------- | ------------------------------------ |
| JSON   | `json_encode` / `json_decode`   | 通用配置、关卡导出与数据交换         |
| TOML   | `toml_encode` / `toml_decode`   | 带注释的手写结构化配置文件           |
| YAML   | `yaml_encode` / `yaml_decode`   | 多层级剧情、事件或配置表             |
| CSV    | `csv_encode` / `csv_decode`     | 电子表格导出的属性、怪物与商店数值表 |
| INI    | `ini_encode` / `ini_decode`     | 扁平的分组键值对配置                 |
| XML    | `xml_encode` / `xml_decode`     | 兼容外部 XML 工具导出的地图与数据    |
| 二进制 | `binary_pack` / `binary_unpack` | 体积紧凑的地图块或帧记录数据         |

---

## 示例一：JSON 编码与安全解码

本示例分两步将 Lua 配置表转为 JSON 字符串，并处理 `null` 值与解码异常。

### 步骤 1：编码 Lua 表为 JSON

```lua
local profile = {
  title = "像素冒险",
  volume = 80,
  nickname = serialization.NULL, -- 使用 NULL 常量显式表示 JSON 的 null
  stages = { "forest", "cave" },
}

local json_text = serialization.json_encode(profile)
debug.info(json_text)
```

### 步骤 2：带异常保护地解码回 Lua 表

```lua
local ok, data = debug.pcall(serialization.json_decode, json_text)
if ok then
  -- 判断字段是否为 JSON null，需与 serialization.NULL 比较
  local has_nick = (data.nickname ~= serialization.NULL)
  debug.info(data.title .. " | 已设昵称=" .. tostring(has_nick))
else
  debug.warn("JSON 解析失败：" .. tostring(data))
end
```

**输出：**

```lua
```

---

## 示例二：解析 CSV 数值配置表

CSV 解码后返回二维字符串数组（第 1 行通常为表头），数字字段需要手动用 `tonumber` 转换：

```lua
local csv_text = "id,name,price\npotion,治疗药水,50\nsword,铁剑,200"
local rows = serialization.csv_decode(csv_text)

local items = {}
-- 跳过第 1 行表头，从第 2 行开始构造道具字典
for i = 2, #rows do
  local row = rows[i]
  items[row[1]] = {
    name = row[2],
    price = tonumber(row[3]) or 0,
  }
end

debug.info(items.sword.name .. " 售价：" .. tostring(items.sword.price))
```

**输出：**

```lua
```

---

## 示例三：紧凑二进制打包与解包

对固定结构的坐标或帧数据，可先用 `binary_packsize` 确认长度，再用 `binary_pack` / `binary_unpack` 读写紧凑字节流：

```lua
-- 格式 "<I2 I2 B"：小端序，两个 2 字节无符号整数 + 一个 1 字节无符号整数
local fmt = "<I2 I2 B"
local size = serialization.binary_packsize(fmt) -- 5 字节

local bytes = serialization.binary_pack(fmt, 320, 180, 1)
local values, next_pos = serialization.binary_unpack(fmt, bytes)

debug.info(string.format(
  "总字节=%d, 解包=(%d, %d, %d), 下一起始位置=%d",
  size, values[1], values[2], values[3], next_pos
))
```

**输出：**

```lua
```

---

## 常见注意点

- JSON / YAML 中的 `null` 使用 `serialization.NULL` 表示，不能直接用 `nil`。
- 文本格式编码拒绝循环引用、稀疏数组以及混合数组键与字符串键的表。
- 单次编解码上限为 **1 MiB**，最大嵌套深度 **32** 层；详细映射规范见文档⌊[多格式序列化与反序列化规范](../../format/SERIALIZATION_FORMATS.md)⌉。
