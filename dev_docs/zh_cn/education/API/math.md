# `math` 库使用教程

## 前言

本文档介绍 `math` 库提供的常用数学常量与计算方法，通过三个示例展示坐标取整与边界夹紧、三角函数方向计算以及比例统计与浮点误差比较的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 常用功能分组               | 取整、三角、幂对数、概率组合与常量一览       | [常用功能分组](#常用功能分组)                     |
| 示例一：坐标取整与边界限制 | 逐步骤将小数位置转为画布整数格并防越界       | [示例一：坐标取整与边界限制](#示例一坐标取整与边界限制) |
| 示例二：计算追踪方向与速度 | 使用 `atan2`、`cos`/`sin` 与 `normalize_angle` | [示例二：计算追踪方向与速度](#示例二计算追踪方向与速度) |
| 示例三：比例展示、组合与误差比较 | 使用 `ratio`、`round_to`、`approx_equal` 与 `combination` | [示例三：比例展示组合与误差比较](#示例三比例展示组合与误差比较) |
| 常见注意点                 | `min`/`max` 传数组表及有限数限制             | [常见注意点](#常见注意点)                         |

## 链接

| 说明                   | 链接                                         |
| ---------------------- | -------------------------------------------- |
| `math` 库 API 使用文档 | [math](../../api/math.md)                    |
| `random` 使用教程      | [random](./random.md)                        |
| 模组脚本开发安全限制   | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 常用功能分组

- **取整与最值**：`abs`、`floor`、`ceil`、`round`、`round_to`、`min`、`max`
- **三角与角度**：`sin`、`cos`、`tan`、`atan2`、`deg`、`rad`、`normalize_angle`
- **幂、对数与组合**：`pow`、`sqrt`、`exp`、`log`、`lg`、`ln`、`factorial`、`combination`
- **数值辅助**：`approx_equal`、`ratio`、`modf`、`tointeger`、`type`
- **常用常量**：`math.PI`、`math.E`、`math.POSITIVE_INFINITE`、`math.MAX_INTEGER`

---

## 示例一：坐标取整与边界限制

本示例分两步将连续浮点坐标转换为画布内的安全整数坐标。

### 步骤 1：用浮点累加位移后四舍五入

```lua
local pos_x = 12.6
local draw_x = math.round(pos_x) -- 13（就近取整）
local floor_x = math.floor(pos_x) -- 12（向下取整）
```

### 步骤 2：使用 `math.max` 与 `math.min` 限制在合法区间内

注意 `math.min` 与 `math.max` 接收的是**数组表**：

```lua
-- 封装通用的区间夹紧函数
local function clamp(value, lo, hi)
  return math.max({ lo, math.min({ hi, value }) })
end

local safe_x = clamp(draw_x, 0, 79) -- 保证结果落在 [0, 79]
debug.info("绘制列坐标：" .. tostring(safe_x))
```

**输出：**

```lua
```

---

## 示例二：计算追踪方向与速度

制作追踪弹或朝向目标移动的敌人时，用 `atan2` 求出方向弧度，再分解为水平与垂直速度分量：

```lua
local function aim_velocity(from_x, from_y, to_x, to_y, speed)
  local dx = to_x - from_x
  local dy = to_y - from_y
  -- 距离过近时直接返回零速度，避免无意义计算
  if math.sqrt(dx * dx + dy * dy) < 0.001 then
    return 0, 0
  end
  local rad = math.atan2(dy, dx)        -- 目标方向弧度
  local vx = math.cos(rad) * speed      -- 水平速度分量
  local vy = math.sin(rad) * speed      -- 垂直速度分量
  return vx, vy
end

-- 将任意角度规整到 [0, 360) 便于展示朝向
local facing_deg = math.normalize_angle(-30) -- 330
```

---

## 示例三：比例展示、组合与误差比较

界面统计数值、抽卡组合数计算或比较浮点结果时，可直接调用以下便捷函数：

```lua
-- 1. 计算完成度百分比并保留 1 位小数
local pct = math.ratio(37, 120, { as_percent = true })
debug.info("收集进度：" .. tostring(math.round_to(pct, 1)) .. "%") -- 30.8%

-- 2. 使用 approx_equal 避免二进制浮点精度偏差
if math.approx_equal(0.1 + 0.2, 0.3, { epsilon = 1e-9 }) then
  debug.info("数值在误差范围内相等")
end

-- 3. 计算从 10 张牌中抽取 3 张的组合数 C(10, 3)
local ways = math.combination(10, 3) -- 120
```

**输出：**

```lua
```

---

## 常见注意点

- `math.max` 与 `math.min` 必须传入数组表（如 `math.max({ a, b })`），不接受多个独立参数。
- 计算结果不允许出现 `NaN` 或无穷大（如负数开方、分母为 `0`），否则会抛出同步异常。
- 随机数功能位于独立库，见文档⌊[random 库使用教程](./random.md)⌉。
