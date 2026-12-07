---@meta tui_game.image
-- Auto-generated from dev_docs/zh_cn/api/image.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.ImageLoadOptions
---@field block_width? integer 输出字符格宽度（默认: `max(floor(原图宽度 / 100), 1)`）
---@field block_height? integer 输出字符格高度（默认: `max(floor(原图高度 / 200), 1)`）
---@field crop_x? integer 像素裁剪起点 x（默认: `0`）
---@field crop_y? integer 像素裁剪起点 y（默认: `0`）
---@field crop_width? integer 像素裁剪宽度（默认: 从 `crop_x` 到图片右侧的剩余区域）
---@field crop_height? integer 像素裁剪高度（默认: 从 `crop_y` 到图片底部的剩余区域）
---@field scale? integer|number 裁剪区域的缩放比例（默认: `1.0`）
---@field anti_alias? integer|number 平滑像素边缘（默认: `0.8`）
---@field cache? boolean 是否读写图像缓存（默认: `true`）
---@field mode? tg.const.image 转换模式（默认: `image.HALF_BLOCK`）
---@field background? string RGBA 透明像素的混合背景（默认: `"#000000"`）

---`image` 将包内图片转换为终端方块字形富文本，并通过事件交付结果。
---@class tg.ImageLib
---@field HALF_BLOCK tg.const.image 半方块渲染方式。 等值: `"half_block"`
---@field MIX_BLOCK tg.const.image 混合方块渲染方式。 等值: `"mix_block"`
image = {}

---读取包内图片，并转换为可以绘制的终端字符画。
---@param path string 相对 `assets/` 的路径
---@param options? tg.ImageLoadOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 事件 ID，格式如 `"image_001"`
function image.load(path, options) end
