# `image` 库使用教程

## 前言

终端里也能展示彩色图片！`image` 库可以把模组 `assets/` 中的 PNG / JPG 图片异步转换成带颜色标签的**终端方块字形富文本**，拿到结果后直接交给 `draw.text` 就能画在画布上。

---

## 目录

| 章节                     | 说明                                     | 索引                                          |
| ------------------------ | ---------------------------------------- | --------------------------------------------- |
| 科普：图片如何变成终端画面 | 认识两种转换模式与异步加载机制           | [科普：图片如何变成终端画面](#科普图片如何变成终端画面) |
| 入门：加载并绘制一张封面图 | 异步请求 → 存下富文本 → `draw.text` 渲染 | [入门：加载并绘制一张封面图](#入门加载并绘制一张封面图) |
| 进阶：裁剪雪碧图与背景混合 | `crop_*`、`background` 与 `cache` 选项   | [进阶：裁剪雪碧图与背景混合](#进阶裁剪雪碧图与背景混合) |
| 常见注意点               | 输出格数控制、不要在每帧调用 `load`      | [常见注意点](#常见注意点)                     |

## 链接

| 说明                     | 链接                                        |
| ------------------------ | ------------------------------------------- |
| `image` 库 API 使用文档  | [image](../../api/image.md)                 |
| 事件协议规范             | [事件协议规范](../../format/EVENT.md)       |
| `draw` 使用教程          | [draw](./draw.md)                           |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：图片如何变成终端画面

终端里一个字符格的高度大约是宽度的两倍。`image` 库会按你指定的目标字符格宽高（`block_width` × `block_height`）对原图采样，并用 Unicode 方块字符搭配真彩色前背景色拼出整张图：

- **`image.HALF_BLOCK`（默认）**：用半方块（如 `▀`）把每个字符格分成上下两个像素，竖向清晰度翻倍，最适合绝大多数像素画和封面图。
- **`image.MIX_BLOCK`**：结合半方块与四分之一方块，在细碎边缘处提供更丰富的块形过渡。

由于图片解码和重采样较耗时，`image.load` 采用统一的异步流程：

![异步任务执行与事件回调流程图](../../image/edu_async_flow.svg)

---

## 入门：加载并绘制一张封面图

在 `Init` 里发起加载，在 `HandleEvent` 里把转换结果保存下来，然后在 `Render` 里用 `draw.text` 直接画出：

```lua
local cover_req = nil
local cover_art = nil
local status_text = "图片加载中..."

function Init(ctx)
  cover_req = image.load("cover.png", {
    block_width = 40,
    block_height = 16,
    mode = image.HALF_BLOCK,
  })
end

function HandleEvent(event)
  if event.type == "image" and event.data.request_id == cover_req then
    cover_art = event.data.output
  elseif event.type == "error" and event.data.type == "image" and event.data.id == cover_req then
    status_text = "图片加载失败：" .. tostring(event.data.code)
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  if cover_art ~= nil then
    draw.text(2, 1, cover_art)
  else
    draw.text(2, 1, status_text)
  end
end
```

---

## 进阶：裁剪雪碧图与背景混合

如果是一张带透明通道的 PNG 精灵表（Sprite Sheet），可以用 `crop_*` 只切出其中一个角色，并用 `background` 指定透明像素要混合的底色：

```lua
local hero_req = image.load("sprites/sheet.png", {
  crop_x = 0,
  crop_y = 0,
  crop_width = 32,
  crop_height = 32,
  block_width = 16,
  block_height = 8,
  background = "#1a1b26", -- 透明背景融合为深蓝底色
  anti_alias = 0.5,
})
```

---

## 常见注意点

- **只在初始化或切场景时调用 `image.load`**，把收到的 `event.data.output` 字符串缓存到变量里反复绘制，千万不要在每帧 `Render()` 里调用 `image.load`！
- 仅支持 `assets/` 下的 `.png`、`.jpg`、`.jpeg` 文件；输出尺寸上限为单边 `2048` 格且总格数不超过 `16384` 格。
- 后台同时最多并发解码 **4** 张图片，更多限额见文档⌊[模组脚本开发安全限制-资源与异步库](../../format/SAFE.md#资源与异步库)⌉。
