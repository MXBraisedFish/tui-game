# `serialization` 库使用教程

## 前言

Lua 表只活在内存里，如果要把配置写进磁盘文件、解析关卡表，或者把数据打包成紧凑的字节流，就需要 `serialization` 库在「Lua 表」和「文本/二进制格式」之间做转换。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 支持哪些格式         | JSON、TOML、YAML、CSV、XML、INI 与二进制 | [支持哪些格式](#支持哪些格式)                 |
| 入门：用 JSON 读写配置 | 最通用、最省心的结构化数据读写方式     | [入门：用-json-读写配置](#入门用-json-读写配置) |
| 进阶：CSV 表格与二进制打包 | 读取数值配置表与打包紧凑字节流       | [进阶：csv-表格与二进制打包](#进阶csv-表格与二进制打包) |
| 常见注意点           | `serialization.NULL`、不支持混合键表     | [常见注意点](#常见注意点)                     |

## 链接

| 说明                            | 链接                                                             |
| ------------------------------- | ---------------------------------------------------------------- |
| `serialization` 库 API 使用文档 | [serialization](../../api/serialization.md)                      |
| 多格式序列化与反序列化规范      | [多格式序列化与反序列化规范](../../format/SERIALIZATION_FORMATS.md) |
| Lua 二进制格式字符串的语法规范  | [Lua 二进制格式字符串的语法规范](../../format/BINARY_FORMAT_STRING.md) |

---

## 支持哪些格式

| 格式   | 方法                              | 适合做什么                                 |
| ------ | --------------------------------- | ------------------------------------------ |
| JSON   | `json_encode` / `json_decode`     | 最通用，适合关卡、存档导出、数据交换       |
| TOML   | `toml_encode` / `toml_decode`     | 手写配置更清爽（支持注释与分组）           |
| YAML   | `yaml_encode` / `yaml_decode`     | 层级丰富的剧情、对话或配置脚本             |
| CSV    | `csv_encode` / `csv_decode`       | Excel 导出的怪物数值表、道具属性表         |
| INI    | `ini_encode` / `ini_decode`       | 简单的键值对设置文件                       |
| XML    | `xml_encode` / `xml_decode`       | 兼容外部 XML 地图/数据工具                 |
| 二进制 | `binary_pack` / `binary_unpack`   | 体积最小，适合紧凑地图块或录像帧数据       |

---

## 入门：用 JSON 读写配置

搭配 `file` 库读取出来的文本，直接解码成 Lua 表就能用：

```lua
local config = {
  title = "像素冒险",
  volume = 80,
  unlocked = { "forest", "cave" },
}

-- 编码为 JSON 字符串
local text = serialization.json_encode(config)

-- 解码回 Lua 表（解析外部文件建议用 debug.pcall 包裹）
local ok, parsed = debug.pcall(serialization.json_decode, text)
if ok then
  debug.info(parsed.title .. "，已解锁 " .. tostring(#parsed.unlocked) .. " 关")
end
```

---

## 进阶：CSV 表格与二进制打包

### 解析 CSV 道具表

CSV 解码后是一个二维数组表（所有单元格均为字符串，需要数字时再 `tonumber`）：

```lua
local csv_text = "name,price\n药水,50\n铁剑,200"
local rows = serialization.csv_decode(csv_text)

for i = 2, #rows do
  local name = rows[i][1]
  local price = tonumber(rows[i][2])
  debug.info(name .. "：" .. tostring(price) .. " 金币")
end
```

### 紧凑二进制打包

```lua
-- 按小端序打包两个 4 字节无符号整数（共 8 字节）
local bytes = serialization.binary_pack("<I4 I4", 100, 200)
local values = serialization.binary_unpack("<I4 I4", bytes)
debug.print(tostring(values[1]) .. ", " .. tostring(values[2])) -- 100, 200
```

各格式完整映射表见文档⌊[多格式序列化与反序列化规范](../../format/SERIALIZATION_FORMATS.md)⌉，二进制格式串见文档⌊[Lua 二进制格式字符串的语法规范](../../format/BINARY_FORMAT_STRING.md)⌉。

---

## 常见注意点

- JSON / YAML 里的 `null` 会映射为特殊常量 `serialization.NULL`，而不是 `nil`（因为 Lua 表里赋值 `nil` 相当于删除该键）。
- 文本格式编码拒绝循环引用、稀疏数组和「数组键与字符串键混在一起的表」。
- 单次编码/解码上限为 **1 MiB**，最大嵌套深度 **32** 层。
