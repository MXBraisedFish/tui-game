# `image` 库使用教程

## 前言

本文档介绍 `image` 库将包内图片异步转换为终端方块字符画的工作方式，通过三个示例展示基础图片加载、透明背景与雪碧图裁剪以及批量预加载多张资源图的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 科普：图片如何转为终端字符画 | 认识半方块/混合方块模式与异步加载机制        | [科普：图片如何转为终端字符画](#科普图片如何转为终端字符画) |
| 示例一：加载并绘制封面图   | 逐步骤发起异步转换、缓存富文本并在 `Render` 绘制 | [示例一：加载并绘制封面图](#示例一加载并绘制封面图) |
| 示例二：裁剪精灵表与混合底色 | 使用 `crop_*`、`background` 与 `anti_alias`  | [示例二：裁剪精灵表与混合底色](#示例二裁剪精灵表与混合底色) |
| 示例三：预加载多张图标并统一兜底 | 用请求 ID 映射表管理多张图片的异步回包       | [示例三：预加载多张图标并统一兜底](#示例三预加载多张图标并统一兜底) |
| 常见注意点                 | 禁止每帧调用 `load`、输出尺寸与并发上限      | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                                         |
| ----------------------- | -------------------------------------------- |
| `image` 库 API 使用文档 | [image](../../api/image.md)                  |
| 事件协议规范            | [事件协议规范](../../format/EVENT.md)        |
| `draw` 使用教程         | [draw](./draw.md)                            |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：图片如何转为终端字符画

终端字符格通常呈竖长形（高约为宽的 2 倍）。`image.load` 会将图片缩放到目标字符格尺寸（`block_width` × `block_height`），再转换为带真彩色标签的富文本字符串：

- **`image.HALF_BLOCK`（默认）**：用半方块（如 `▀`）在单个字符格内同时表示上下两行像素，竖向分辨率翻倍，适合大多数像素画与封面图。
- **`image.MIX_BLOCK`**：综合半方块与四分之一方块，在边缘斜线处提供更细致的块形过渡。

图片解码与重采样在后台异步完成：

![异步任务统一流程](../../image/edu_async_flow.svg)

---

## 示例一：加载并绘制封面图

本示例分三步将 `assets/cover.png` 加载并绘制到画布上。

### 步骤 1：在 `Init` 中发起异步转换

```lua
local cover_req = nil
local cover_art = nil
local status_msg = "封面加载中..."

function Init(ctx)
  -- 指定输出尺寸为 40 列 × 16 行，结果以富文本字符串返回
  cover_req = image.load("cover.png", {
    block_width = 40,
    block_height = 16,
    mode = image.HALF_BLOCK,
  })
end
```

### 步骤 2：在 `HandleEvent` 中缓存转换结果或记录失败

```lua
function HandleEvent(event)
  if event.type == "image" and event.data.request_id == cover_req then
    cover_art = event.data.output -- 缓存富文本结果供后续每帧直接绘制
  elseif event.type == "error" and event.data.type == "image" and event.data.id == cover_req then
    status_msg = "封面加载失败 [" .. tostring(event.data.code) .. "]"
  end
end
```

### 步骤 3：在 `Render` 中用 `draw.text` 渲染

```lua
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  if cover_art ~= nil then
    draw.text(2, 1, cover_art)
  else
    draw.text(2, 1, status_msg, { fg = color.GRAY })
  end
end
```

【需展示图】![示例一效果](../../image/edu_image_example_1.png)

---

## 示例二：裁剪精灵表与混合底色

对于包含透明通道的 PNG 精灵图集，可通过 `crop_*` 指定像素裁剪框，并通过 `background` 设置透明区域的混合底色：

```lua
-- 从精灵表 (32, 0) 处裁出 32x32 区域，转换为 16x8 字符画
local hero_req = image.load("sprites/characters.png", {
  crop_x = 32,
  crop_y = 0,
  crop_width = 32,
  crop_height = 32,
  block_width = 16,
  block_height = 8,
  background = "#1a1b26", -- 透明像素与面板深色背景融合
  anti_alias = 0.5,       -- 适度平滑缩放边缘
  cache = true,           -- 启用磁盘缓存加速下次启动
})
```

---

## 示例三：预加载多张图标并统一兜底

同时加载多张资源图时，维护一张 `pending[request_id] = key` 映射表，在 `HandleEvent` 中按 ID 自动归位：

```lua
local pending = {} -- request_id -> 图标名称
local icons = {}   -- 图标名称 -> 富文本字符串

function Init(ctx)
  local list = {
    sword = "icons/sword.png",
    shield = "icons/shield.png",
    potion = "icons/potion.png",
  }
  for name, path in pairs(list) do
    local req_id = image.load(path, { block_width = 12, block_height = 6 })
    pending[req_id] = name
  end
end

function HandleEvent(event)
  if event.type == "image" then
    local name = pending[event.data.request_id]
    if name ~= nil then
      icons[name] = event.data.output
      pending[event.data.request_id] = nil
    end
  elseif event.type == "error" and event.data.type == "image" then
    local name = pending[event.data.id]
    if name ~= nil then
      debug.warn("图标加载失败：" .. name .. " [" .. tostring(event.data.code) .. "]")
      pending[event.data.id] = nil
    end
  end
end
```

**输出：**

```lua
```

---

## 常见注意点

- **切勿在每帧 `Render()` 中调用 `image.load`**，应在初始化或切换场景时加载一次并复用缓存的富文本字符串。
- 仅支持 `assets/` 下的 PNG / JPG / JPEG；输出单边上限 **2048** 格、总格数上限 **16384** 格；后台最多同时并发解码 **4** 张图片，详见文档⌊[模组脚本开发安全限制-资源与异步库](../../format/SAFE.md#资源与异步库)⌉。
