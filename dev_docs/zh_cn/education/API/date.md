# `date` 库使用教程

## 前言

`date` 库用来获取当前真实时间，并在「毫秒时间戳」与「年月日时分秒」之间互相转换。做屏保时钟、每日签到、存档时间戳展示或计算耗时统计时都会用到它。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 两种时间表示方式     | 毫秒时间戳与日期对象表                   | [两种时间表示方式](#两种时间表示方式)         |
| 入门：做一个终端时钟 | 用 `date.now` 读取本地时间并格式化显示   | [入门：做一个终端时钟](#入门做一个终端时钟)   |
| 进阶：跨时区与时间差计算 | 时间戳互转、UTC 转换与计算间隔毫秒数 | [进阶：跨时区与时间差计算](#进阶跨时区与时间差计算) |
| 常见注意点           | 夏令时与差值顺序                         | [常见注意点](#常见注意点)                     |

## 链接

| 说明                   | 链接                                        |
| ---------------------- | ------------------------------------------- |
| `date` 库 API 使用文档 | [date](../../api/date.md)                   |
| 模组脚本开发安全限制   | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 两种时间表示方式

- **`date.TIMESTAMP`（默认）**：Unix 毫秒时间戳整数，适合存进存档或做加减比较。
- **`date.DATETIME`**：包含 `year`、`month`、`day`、`hour`、`minute`、`second`、`millisecond` 的对象表，适合直接展示给玩家看。

---

## 入门：做一个终端时钟

在 `Render()` 中读取本机当前时间并用 `string.format` 补零显示：

```lua
function Render()
  local now = date.now({
    timezone = date.LOCAL,
    return_type = date.DATETIME,
  })
  local text = string.format(
    "%04d-%02d-%02d %02d:%02d:%02d",
    now.year, now.month, now.day, now.hour, now.minute, now.second
  )
  draw.text(2, 1, text, { fg = color.BRIGHT_GREEN })
end
```

---

## 进阶：跨时区与时间差计算

把存档里记录的毫秒时间戳转成指定时区的日期，或者算一局游戏一共玩了多久：

```lua
local start_ms = date.now() -- 默认返回毫秒时间戳

-- 稍后计算经过的毫秒数
local end_ms = date.now()
local elapsed_ms = date.timestamp_diff(start_ms, end_ms)
debug.info("本局耗时：" .. tostring(math.floor(elapsed_ms / 1000)) .. " 秒")

-- 把时间戳按 UTC+8（北京时间）转成日期表
local dt = date.timestamp_to_date(end_ms, { timezone = date.UTC_PLUS_8 })
debug.info(tostring(dt.hour) .. ":" .. tostring(dt.minute))

-- 反向把具体日期转成时间戳
local target_ms = date.date_to_timestamp(2026, 1, 1, 0, 0, 0, 0, {
  timezone = date.UTC_PLUS_8,
})
```

---

## 常见注意点

- `date.timestamp_diff(start_time, end_time)` 要求结束时间**大于等于**开始时间，否则会抛错。
- 涉及本地时区（`date.LOCAL`）的日期转时间戳时，如果正好碰到某些地区夏令时跳空或重复的时刻，可能报错；跨地区存时间建议统一用 `date.UTC` 或直接存毫秒时间戳。
- 完整日历字段范围见文档⌊[模组脚本开发安全限制-时间与数学库](../../format/SAFE.md#时间与数学库)⌉。
