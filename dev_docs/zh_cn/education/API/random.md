# `random` 库使用教程

## 前言

本文档介绍 `random` 库的直接随机抽取与独立生成器对象用法，通过三个由浅入深的示例，说明如何完成普通随机判定、固定种子地图生成以及存档续接随机序列。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 直接抽取与生成器对象对比   | 区分临时随机与可复现随机流的适用场景         | [直接抽取与生成器对象对比](#直接抽取与生成器对象对比) |
| 示例一：常规骰子与概率判定 | 逐步骤使用 `randint` 与 `randfloat`          | [示例一：常规骰子与概率判定](#示例一常规骰子与概率判定) |
| 示例二：按固定种子生成地图 | 使用 `random.create` 与 `seed` 复现随机序列  | [示例二：按固定种子生成地图](#示例二按固定种子生成地图) |
| 示例三：存档续接与权重抽卡 | 保存 `seed`/`offset` 续接序列及实现权重掉落  | [示例三：存档续接与权重抽卡](#示例三存档续接与权重抽卡) |
| 常见注意点                 | 闭区间边界、对象上限与非密码学用途           | [常见注意点](#常见注意点)                         |

## 链接

| 说明                     | 链接                                         |
| ------------------------ | -------------------------------------------- |
| `random` 库 API 使用文档 | [random](../../api/random.md)                |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 直接抽取与生成器对象对比

| 方式                                  | 特点                             | 典型场景                           |
| ------------------------------------- | -------------------------------- | ---------------------------------- |
| `random.randint` / `random.randfloat` | 直接返回随机数，不占用生成器名额 | 伤害浮动、暴击判定、随机刷怪坐标   |
| `random.create` + `random.generate`   | 独立状态，支持指定 `seed`/`offset` | Roguelike 种子地图、每日挑战、回放 |

---

## 示例一：常规骰子与概率判定

本示例分两步实现整数范围随机抽取与浮点概率判定。

### 步骤 1：抽取闭区间随机整数

```lua
-- 模拟掷一颗 6 面骰子，结果落在闭区间 [1, 6]
local dice = random.randint({ min = 1, max = 6 })
debug.info("骰子点数：" .. tostring(dice))
```

### 步骤 2：抽取随机浮点数做概率判定

```lua
-- 模拟 25% 暴击率：randfloat 默认范围 [0, 1]
local roll = random.randfloat({ min = 0, max = 1 })
local damage = (roll < 0.25) and 40 or 20
debug.info("本次伤害：" .. tostring(damage))
```

**输出：**

```lua
```

---

## 示例二：按固定种子生成地图

给生成器传入相同的 `seed`，每次重新开局都会生成完全一致的房间序列；不再使用时记得调用 `random.delete` 释放对象：

```lua
local function generate_rooms(seed_value, room_count)
  -- 创建一个固定种子的整数生成器，范围 [1, 4] 代表四种房间类型
  local rng = random.create({
    type = random.INT,
    min = 1,
    max = 4,
    seed = seed_value,
  })

  local rooms = {}
  for i = 1, room_count do
    rooms[i] = random.generate(rng) -- 依次产出可复现的房间编号
  end

  random.delete(rng) -- 临时生成器用完即删
  return rooms
end

local map_a = generate_rooms(20261213, 5)
local map_b = generate_rooms(20261213, 5) -- map_a 与 map_b 完全相同
```

---

## 示例三：存档续接与权重抽卡

利用 `random.get_info` 保存当前 `seed` 与 `offset`，读档时传入即可从断点处继续同一条随机流；结合区间累加还可实现带权重的物品掉落：

```lua
-- 1. 存档时保存生成器状态，读档时原地恢复
local loot_rng = random.create({ type = random.INT, min = 1, max = 100, seed = 8888 })
local first_roll = random.generate(loot_rng)

local snapshot = random.get_info(loot_rng) -- 记录 seed 与当前 offset
local restored_rng = random.create({
  type = random.INT,
  min = 1,
  max = 100,
  seed = snapshot.seed,
  offset = snapshot.offset, -- 从上次生成后的位置继续
})

-- 2. 按权重抽取掉落品（普通 70%、稀有 25%、传说 5%）
local function draw_loot(rng)
  local n = random.generate(rng) -- [1, 100]
  if n <= 70 then return "普通药水" end
  if n <= 95 then return "稀有宝石" end
  return "传说武器"
end

debug.info("续接掉落：" .. draw_loot(restored_rng))
```

**输出：**

```lua
```

---

## 常见注意点

- `min` 与 `max` 均为**闭区间**（包含两端），且必须满足 $min \le max$。
- 单会话最多同时保留 **4096** 个生成器对象。
- 本库用于游戏随机性，**不具备密码学安全性**。
