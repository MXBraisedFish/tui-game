# `date` 库使用教程

## 前言

本文档介绍 `date` 库的当前时间读取、时间戳与日期互转以及时间差计算方法，通过三个示例展示实时时钟、局内耗时统计与跨时区日期转换的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 两种时间格式               | 毫秒时间戳与日期对象表的区别                 | [两种时间格式](#两种时间格式)                     |
| 示例一：绘制实时终端时钟   | 逐步骤读取本机日期并格式化显示               | [示例一：绘制实时终端时钟](#示例一绘制实时终端时钟) |
| 示例二：统计单局游玩耗时   | 使用毫秒时间戳与 `date.timestamp_diff` 计时  | [示例二：统计单局游玩耗时](#示例二统计单局游玩耗时) |
| 示例三：跨时区与目标日期换算 | 在 `UTC` 与固定偏移时区间转换日期和时间戳    | [示例三：跨时区与目标日期换算](#示例三跨时区与目标日期换算) |
| 常见注意点                 | 时间差顺序与本地夏令时边界                   | [常见注意点](#常见注意点)                         |

## 链接

| 说明                   | 链接                                         |
| ---------------------- | -------------------------------------------- |
| `date` 库 API 使用文档 | [date](../../api/date.md)                    |
| 模组脚本开发安全限制   | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 两种时间格式

- **`date.TIMESTAMP`（默认）**：Unix 毫秒整数时间戳，适合存入存档或参与差值计算。
- **`date.DATETIME`**：包含年月日与时分秒毫秒的对象表，适合界面展示。注意各字段的起始值并不完全相同（月、日从 `1` 开始，时、分、秒、毫秒均从 `0` 开始）：

| 字段          | 取值范围                     | 起点 |
| ------------- | ---------------------------- | ---- |
| `year`        | 有符号 32 位整数             | -    |
| `month`       | $[1, 12]$                    | `1`  |
| `day`         | $[1, 31]$（按实际公历月份）  | `1`  |
| `hour`        | $[0, 23]$                    | `0`  |
| `minute`      | $[0, 59]$                    | `0`  |
| `second`      | $[0, 59]$（不含闰秒）        | `0`  |
| `millisecond` | $[0, 999]$                   | `0`  |

---

## 示例一：绘制实时终端时钟

本示例分两步读取本机当前时间并格式化输出。

### 步骤 1：获取本地日期时间表

```lua
local function get_clock_text()
  -- 指定 return_type = date.DATETIME 返回拆分好的年月日与时分秒
  local now = date.now({
    timezone = date.LOCAL,
    return_type = date.DATETIME,
  })
  -- 使用 %02d 补零对齐两位数字
  return string.format(
    "%04d-%02d-%02d %02d:%02d:%02d",
    now.year, now.month, now.day, now.hour, now.minute, now.second
  )
end
```

### 步骤 2：在 `Render` 中居中显示时钟

```lua
function Render()
  local text = get_clock_text()
  local w = measurement.get_text_width(text)
  local x = align.resolve_x(w, align.CENTER)
  draw.text(x, 2, text, { fg = color.BRIGHT_GREEN, bold = true })
end
```

【需展示图】![示例一效果](../../image/edu_date_example_1.gif)

---

## 示例二：统计单局游玩耗时

开局时记录一个毫秒时间戳，通关时调用 `date.timestamp_diff` 计算总耗时，并转换为「分:秒」格式：

```lua
local run_start_ms = 0

function Init(ctx)
  -- 默认返回毫秒时间戳整数
  run_start_ms = date.now()
end

local function format_run_duration()
  local now_ms = date.now()
  -- 计算经过的毫秒数（要求第二参数 >= 第一参数）
  local elapsed_ms = date.timestamp_diff(run_start_ms, now_ms)
  local total_sec = math.floor(elapsed_ms / 1000)
  local minutes = math.floor(total_sec / 60)
  local seconds = total_sec % 60
  return string.format("%02d:%02d", minutes, seconds)
end
```

---

## 示例三：跨时区与目标日期换算

将存档中的时间戳转换为指定时区的日期展示，或计算距离某个固定活动时间点还剩多少天：

```lua
-- 1. 将当前时间戳转换为 UTC+8（北京时间）日期表
local now_ms = date.now({ timezone = date.UTC })
local bj = date.timestamp_to_date(now_ms, { timezone = date.UTC_PLUS_8 })
debug.info(string.format("UTC+8 时间：%02d:%02d", bj.hour, bj.minute))

-- 2. 将具体公历时间转为毫秒时间戳（例如 2027-01-01 00:00:00.000 UTC）
local target_ms = date.date_to_timestamp(2027, 1, 1, 0, 0, 0, 0, {
  timezone = date.UTC,
})

-- 3. 若当前尚未到达目标时间，计算剩余天数
if target_ms >= now_ms then
  local remain_ms = date.timestamp_diff(now_ms, target_ms)
  local remain_days = math.floor(remain_ms / (1000 * 60 * 60 * 24))
  debug.info("距离目标日期还剩 " .. tostring(remain_days) .. " 天")
end
```

**输出：**

```lua
```

---

## 常见注意点

- `date.timestamp_diff(start_time, end_time)` 要求 $end\_time \ge start\_time$，否则会抛出异常。
- 使用 `date.LOCAL` 将日期转为时间戳时，若命中夏令时跳空或重复时刻会报错；需要跨地区一致比较时建议统一使用 `date.UTC` 或直接保存毫秒时间戳。
- 完整日历字段校验范围见文档⌊[模组脚本开发安全限制-时间与数学库](../../format/SAFE.md#时间与数学库)⌉。
