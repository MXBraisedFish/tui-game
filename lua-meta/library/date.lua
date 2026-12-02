---@meta tui_game.date
-- Auto-generated from dev_docs/zh_cn/api/date.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.DateNowOptions
---@field timezone? tg.const.date 时区（默认: `date.LOCAL`）
---@field return_type? tg.const.date 返回格式（默认: `date.TIMESTAMP`）
---@class (exact) tg.DateDateToTimestampOptions
---@field timezone? tg.const.date 时区（默认: `date.LOCAL`）
---@class (exact) tg.DateTimestampToDateOptions
---@field timezone? tg.const.date 时区（默认: `date.LOCAL`）
---@class (exact) tg.DateTimestampDiffOptions
---@field timezone? tg.const.date 日期表所属的时区（默认: `date.LOCAL`）

---`date` 用于获取当前时间，并在毫秒时间戳与年月日、时分秒之间转换。
---@class tg.DateLib
---@field LOCAL tg.const.date 使用程序运行时的本机时区。 等值: `"local"`
---@field UTC tg.const.date 使用 UTC 固定时区。 等值: `"utc"`
---@field UTC_MINUS_12 tg.const.date 使用 UTC-12 固定时区。 等值: `"utc-12"`
---@field UTC_MINUS_11 tg.const.date 使用 UTC-11 固定时区。 等值: `"utc-11"`
---@field UTC_MINUS_10 tg.const.date 使用 UTC-10 固定时区。 等值: `"utc-10"`
---@field UTC_MINUS_9 tg.const.date 使用 UTC-9 固定时区。 等值: `"utc-9"`
---@field UTC_MINUS_8 tg.const.date 使用 UTC-8 固定时区。 等值: `"utc-8"`
---@field UTC_MINUS_7 tg.const.date 使用 UTC-7 固定时区。 等值: `"utc-7"`
---@field UTC_MINUS_6 tg.const.date 使用 UTC-6 固定时区。 等值: `"utc-6"`
---@field UTC_MINUS_5 tg.const.date 使用 UTC-5 固定时区。 等值: `"utc-5"`
---@field UTC_MINUS_4 tg.const.date 使用 UTC-4 固定时区。 等值: `"utc-4"`
---@field UTC_MINUS_3 tg.const.date 使用 UTC-3 固定时区。 等值: `"utc-3"`
---@field UTC_MINUS_2 tg.const.date 使用 UTC-2 固定时区。 等值: `"utc-2"`
---@field UTC_MINUS_1 tg.const.date 使用 UTC-1 固定时区。 等值: `"utc-1"`
---@field UTC_PLUS_1 tg.const.date 使用 UTC+1 固定时区。 等值: `"utc+1"`
---@field UTC_PLUS_2 tg.const.date 使用 UTC+2 固定时区。 等值: `"utc+2"`
---@field UTC_PLUS_3 tg.const.date 使用 UTC+3 固定时区。 等值: `"utc+3"`
---@field UTC_PLUS_4 tg.const.date 使用 UTC+4 固定时区。 等值: `"utc+4"`
---@field UTC_PLUS_5 tg.const.date 使用 UTC+5 固定时区。 等值: `"utc+5"`
---@field UTC_PLUS_6 tg.const.date 使用 UTC+6 固定时区。 等值: `"utc+6"`
---@field UTC_PLUS_7 tg.const.date 使用 UTC+7 固定时区。 等值: `"utc+7"`
---@field UTC_PLUS_8 tg.const.date 使用 UTC+8 固定时区。 等值: `"utc+8"`
---@field UTC_PLUS_9 tg.const.date 使用 UTC+9 固定时区。 等值: `"utc+9"`
---@field UTC_PLUS_10 tg.const.date 使用 UTC+10 固定时区。 等值: `"utc+10"`
---@field UTC_PLUS_11 tg.const.date 使用 UTC+11 固定时区。 等值: `"utc+11"`
---@field UTC_PLUS_12 tg.const.date 使用 UTC+12 固定时区。 等值: `"utc+12"`
---@field UTC_PLUS_13 tg.const.date 使用 UTC+13 固定时区。 等值: `"utc+13"`
---@field UTC_PLUS_14 tg.const.date 使用 UTC+14 固定时区。 等值: `"utc+14"`
---@field TIMESTAMP tg.const.date 返回毫秒时间戳。 等值: `"timestamp"`
---@field DATETIME tg.const.date 返回包含年月日和时间的对象表。 等值: `"datetime"`
date = {}

---获取当前时间。
---@param options? tg.DateNowOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|table # 选填参数 `return_type` 为 `date.TIMESTAMP` 时: 毫秒时间戳; 选填参数 `return_type` 为 `date.DATETIME` 时: 时间对象表
function date.now(options) end

---把年月日、时分秒和毫秒转为时间戳。
---@param year integer 年
---@param month integer 月
---@param day integer 日
---@param hour integer 时
---@param minute integer 分
---@param second integer 秒
---@param millisecond integer 毫秒
---@param options? tg.DateDateToTimestampOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 毫秒时间戳
function date.date_to_timestamp(year, month, day, hour, minute, second, millisecond, options) end

---把毫秒时间戳转为指定时区的年月日、时分秒和毫秒。
---@param timestamp integer 毫秒时间戳
---@param options? tg.DateTimestampToDateOptions 可选配置表（可省略或传入空表 `{}`）
---@return table # 时间对象表
function date.timestamp_to_date(timestamp, options) end

---计算两个时间点之间相差多少毫秒。
---@param start_time integer|table 较早的毫秒时间戳或日期表
---@param end_time integer|table 较晚的毫秒时间戳或日期表
---@param options? tg.DateTimestampDiffOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 相差的毫秒数
function date.timestamp_diff(start_time, end_time, options) end
