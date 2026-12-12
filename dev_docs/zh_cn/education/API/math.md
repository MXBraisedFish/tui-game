# `math` 库使用教程

## 前言

`math` 库提供了游戏开发常用的数学常量和计算函数，包含取整、三角函数、对数幂运算、百分比计算与浮点误差比较等。它比原生 Lua 的 `math` 库更丰富，也更适合网格坐标与数值策划计算。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 常用功能一览         | 快速找到你需要的数学方法                 | [常用功能一览](#常用功能一览)                 |
| 入门：坐标取整与边界限制 | `round`/`floor`/`ceil` 与 `min`/`max` | [入门：坐标取整与边界限制](#入门坐标取整与边界限制) |
| 进阶：角度运动与误差比较 | 角度/弧度互转、`atan2`、`approx_equal` 与 `ratio` | [进阶：角度运动与误差比较](#进阶角度运动与误差比较) |
| 常见注意点           | `min`/`max` 传表与有限数校验             | [常见注意点](#常见注意点)                     |

## 链接

| 说明                   | 链接                                        |
| ---------------------- | ------------------------------------------- |
| `math` 库 API 使用文档 | [math](../../api/math.md)                   |
| 模组脚本开发安全限制   | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 常用功能一览

- **取整与最值**：`abs`、`floor`、`ceil`、`round`、`round_to`、`min`、`max`
- **三角与角度**：`sin`、`cos`、`tan`、`atan2`、`deg`、`rad`、`normalize_angle`
- **幂、对数与组合**：`pow`、`sqrt`、`exp`、`log`、`lg`、`ln`、`factorial`、`combination`
- **实用工具**：`approx_equal`（浮点近似相等）、`ratio`（比例/百分比）、`tointeger`、`type`
- **常用常量**：`math.PI`、`math.E`、`math.POSITIVE_INFINITE`、`math.MAX_INTEGER`

---

## 入门：坐标取整与边界限制

终端画布的格子坐标是整数，移动时通常会用小数保存位置，绘制前再取整；用 `math.max` 和 `math.min` 可以把角色稳稳限制在画布范围内：

```lua
local pos_x = 12.6
local draw_x = math.round(pos_x) -- 13

-- 注意：math.min 和 math.max 接收的是数组表！
local clamped = math.max({ 0, math.min({ 79, draw_x }) })

-- 保留两位小数用于界面展示
local display_dps = math.round_to(123.456, 2) -- 123.46
```

---

## 进阶：角度运动与误差比较

做弹幕或追踪敌人时，用 `atan2` 算朝向、用 `sin`/`cos` 分解速度；比较小数时用 `approx_equal` 避免浮点精度误差：

```lua
-- 计算从玩家指向目标的角度（弧度）与单位方向向量
local angle = math.atan2(target_y - player_y, target_x - player_x)
local vx = math.cos(angle) * speed
local vy = math.sin(angle) * speed

-- 将角度规整到 [0, 360)
local deg = math.normalize_angle(-45) -- 315

-- 判断两个浮点数是否近似相等
if math.approx_equal(0.1 + 0.2, 0.3) then
  debug.info("近似相等")
end

-- 计算血量百分比
local hp_percent = math.ratio(35, 100, { as_percent = true }) -- 35.0
```

---

## 常见注意点

- **和原生 Lua 的区别**：`math.max` 与 `math.min` 必须传入**数组表**（例如 `math.min({ a, b, c })`），不要直接传多个逗号分隔的参数。
- 计算结果不允许出现 `NaN` 或无穷大（比如对负数开平方、除以 0 求比例），否则会抛出同步异常。
- 随机数相关功能已独立拆到 `random` 库，见文档⌊[random 库使用教程](./random.md)⌉。
