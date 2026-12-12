# 插值轨道引擎参数规范

## 前言

本文档列出 `animation` 库中复杂参数的结构定义与基本用法。

---

## 目录

| 章节                                           | 说明                       | 索引                                                                          |
| ---------------------------------------------- | -------------------------- | ----------------------------------------------------------------------------- |
| `keyframes`                                    | 参数关键帧轨道结构         | [keyframes](#keyframes)                                                       |
| `easing` 与 `reverse_easing`                   | 插值函数配置结构           | [easing 与 reverse_easing](#easing-与-reverse_easing)                         |
| `callback_easing` 与 `callback_reverse_easing` | 默认回退插值函数配置结构   | [callback_easing 与 callback_reverse_easing](#callback_easing-与-callback_reverse_easing) |
| 自定义插值函数                                 | 插值回调函数签名与参数     | [自定义插值函数](#自定义插值函数)                                             |
| 采样返回值                                     | `animation.sample` 返回结构 | [采样返回值](#采样返回值)                                                     |

## 链接

| 说明                        | 链接                             |
| --------------------------- | -------------------------------- |
| `animation` 库 API 使用文档 | [animation](../api/animation.md) |

---

## `keyframes`

按时间点定义参数关键帧的连续数组表，可为空表 `{}`。

### 字段结构

每个关键帧元素包含以下字段：

| 字段        | 类型            | 说明                                      |
| ----------- | --------------- | ----------------------------------------- |
| `timestamp` | integer / float | 时间点（秒），范围 $[0, \text{duration}]$ |
| `values`    | table           | 当前时间点的参数键值对表（可为空表 `{}`） |

> 非空时首项 `timestamp` 须为 `0`，末项须等于 `duration`。

### 示例

```lua
keyframes = {
  [1] = {
    timestamp = 0,
    values = { x = 0, y = 10 },
  },
  [2] = {
    timestamp = 1.5,
    values = { x = 20 },
  },
  [3] = {
    timestamp = 3,
    values = { x = 40, y = 30 },
  },
}
```

---

## `easing` 与 `reverse_easing`

控制各参数的插值方式。`easing` 用于正向播放，`reverse_easing` 用于反向播放。

### 参数结构

| 写法       | 类型                                                       | 说明                                                  |
| ---------- | ---------------------------------------------------------- | ----------------------------------------------------- |
| 全局共用   | const-animation / function                                 | 所有参数与区段共用同一个插值函数                      |
| 按参数指定 | `{ [参数名] = const-animation / function }`                | 指定参数的所有区段共用同一个插值函数                  |
| 按区段指定 | `{ [参数名] = { [区段号] = const-animation / function } }` | 为指定参数的第 $n$ 个闭合区段（从 `1` 开始）单独指定  |

### 内置插值常量

| 常量                                  | 说明     |
| ------------------------------------- | -------- |
| `animation.STEP`                      | 步进     |
| `animation.LINEAR`                    | 线性     |
| `animation.EASE_IN_QUAD`              | 缓入快出 |
| `animation.EASE_OUT_QUAD`             | 快入缓出 |
| `animation.EASE_IN_OUT_CUBIC`         | 慢快慢   |
| `animation.EASE_IN_OUT_REVERSE_CUBIC` | 快慢快   |

### 示例

```lua
-- 全局共用
easing = animation.LINEAR

-- 按参数与区段指定
easing = {
  x = animation.EASE_IN_OUT_CUBIC,
  y = {
    [1] = animation.LINEAR,
    [2] = animation.EASE_OUT_QUAD,
  },
}
```

---

## `callback_easing` 与 `callback_reverse_easing`

当 `easing` / `reverse_easing` 未指定对应参数或区段时使用的回退插值函数，不支持按区段指定。

### 参数结构

| 写法       | 类型                                        | 说明                           |
| ---------- | ------------------------------------------- | ------------------------------ |
| 全局回退   | const-animation / function                  | 所有未命中参数共用的回退函数   |
| 按参数回退 | `{ [参数名] = const-animation / function }` | 指定参数未命中区段时的回退函数 |

### 示例

```lua
-- 全局回退
callback_easing = animation.LINEAR

-- 按参数回退
callback_easing = {
  x = animation.LINEAR,
  y = animation.STEP,
}
```

---

## 自定义插值函数

在 `easing` 等参数中传入 `function`，返回当前时间点的插值结果（任意类型）。

### 函数签名

```lua
function(current_time, start_time, end_time, start_value, end_value)
  return value
end
```

### 回调参数

| 参数名         | 类型  | 说明                 |
| -------------- | ----- | -------------------- |
| `current_time` | float | 当前已持续时间（秒） |
| `start_time`   | float | 当前区段开始时间（秒） |
| `end_time`     | float | 当前区段结束时间（秒） |
| `start_value`  | any   | 当前区段起始值       |
| `end_value`    | any   | 当前区段结束值       |

### 示例

```lua
local function custom_lerp(current_time, start_time, end_time, start_value, end_value)
  local p = (current_time - start_time) / (end_time - start_time)
  return start_value + (end_value - start_value) * p
end
```

---

## 采样返回值

`animation.sample` 根据是否传入 `key` 返回不同结构：

| 调用方式                         | 返回类型 | 说明                             |
| -------------------------------- | -------- | -------------------------------- |
| `animation.sample(id)`           | table    | `{ [参数名] = 当前值 }` 对象表   |
| `animation.sample(id, { key })`  | any      | 指定参数的当前值                 |
| 轨道为空或指定 `key` 不存在      | nil      | 无插值结果                       |

### 示例

```lua
-- 获取全部参数
local values = animation.sample(an)
-- { x = 20, y = 20 }

-- 获取单个参数
local x = animation.sample(an, { key = "x" })
-- 20
```
