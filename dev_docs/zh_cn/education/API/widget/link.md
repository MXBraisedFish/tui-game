# `widget.link` 库使用教程

## 前言

本文档介绍 `widget.link` 超链接组件的构成、安全目标白名单与交互方式，通过三个示例展示网页外链、打开包内文档以及结合键盘动作模拟点击的常见用法。

---

## 目录

| 章节                         | 说明                                       | 索引                                              |
| ---------------------------- | ------------------------------------------ | ------------------------------------------------- |
| 组件构成与允许目标           | 绘制 + 交互组件以及网页与 `assets/` 白名单 | [组件构成与允许目标](#组件构成与允许目标)         |
| 示例一：放置可点击的网页外链 | 逐步骤创建、监听点击事件并绘制超链接       | [示例一：放置可点击的网页外链](#示例一放置可点击的网页外链) |
| 示例二：打开模组包内文档资源 | 指向 `assets/` 下的文档并配置复制行为      | [示例二：打开模组包内文档资源](#示例二打开模组包内文档资源) |
| 示例三：支持键盘选中的模拟点击 | 结合 `widget.link.click` 兼顾纯键盘玩家    | [示例三：支持键盘选中的模拟点击](#示例三支持键盘选中的模拟点击) |
| 常见注意点                   | 打开冷却时间、扩展名白名单与屏保限制       | [常见注意点](#常见注意点)                         |

## 链接

| 说明                          | 链接                                           |
| ----------------------------- | ---------------------------------------------- |
| `widget.link` 库 API 使用文档 | [widget.link](../../../api/widget/link.md)     |
| 事件协议规范                  | [事件协议规范](../../../format/EVENT.md)       |
| 模组脚本开发安全限制          | [模组脚本开发安全限制](../../../format/SAFE.md) |

---

## 组件构成与允许目标

`widget.link` 由 **绘制组件 + 交互组件** 构成，固定单行显示。目标地址仅允许：
- 以 `http://` 或 `https://` 开头的合法网页 URL；
- 当前模组 `assets/` 内的安全相对路径（支持目录及常见文本、图片、音视频、PDF、JSON、CSV 文件，拒绝可执行文件）。

---

## 示例一：放置可点击的网页外链

本示例分三步在「关于」页面中放置一个带悬停变色的项目主页链接。

### 步骤 1：在 `Init` 中创建链接对象

```lua
local home_link = nil

function Init(ctx)
  home_link = widget.link.create("访问项目主页", "https://github.com/MXBraisedFish/tui-game", {
    fg = color.BRIGHT_BLUE,
    hover_fg = color.BRIGHT_CYAN,
    underline = true,
  })
end
```

### 步骤 2：在 `HandleEvent` 中接收点击回调

```lua
function HandleEvent(event)
  if event.type == "link" and event.data.id == home_link then
    -- kind 为 "clicked"（玩家点击）或 "simulated_click"（脚本模拟）
    debug.info("触发链接 [" .. event.data.kind .. "]：" .. event.data.link)
  end
end
```

### 步骤 3：在 `Render` 中绘制链接

```lua
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  widget.link.draw(home_link, 4, 2)
end
```

【需展示图】![示例一效果](../../../image/edu_widget_link_example_1.png)

**输出：**

```lua
```

---

## 示例二：打开模组包内文档资源

除了网页地址，也可以指向模组 `assets/` 目录下的说明文档或攻略图片，并通过 `copy_to_clipboard` 控制是否同时将目标写入剪贴板：

```lua
-- 指向当前模组的 assets/docs/manual.md
local manual_link = widget.link.create("查看本地说明书", "docs/manual.md", {
  fg = color.BRIGHT_GREEN,
  hover_fg = color.BRIGHT_YELLOW,
  copy_to_clipboard = false, -- 仅尝试打开文件，不额外复制路径
})
```

---

## 示例三：支持键盘选中的模拟点击

为了让不使用鼠标的纯键盘玩家也能触发链接事件，可在玩家按下确认动作时调用 `widget.link.click`（仅发送 `kind = "simulated_click"` 事件，便于脚本统一接管反馈逻辑）：

```lua
local links = { home_link, manual_link }
local selected_idx = 1

function HandleEvent(event)
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "confirm" then
      -- 模拟点击当前选中的链接
      widget.link.click(links[selected_idx])
    end
  elseif event.type == "link" then
    debug.info("链接被激活：" .. event.data.text .. " -> " .. event.data.link)
  end
end
```

**输出：**

```lua
```

---

## 常见注意点

- 玩家点击打开外部链接有 **500 ms** 冷却间隔，防止短时间重复弹出窗口。
- 屏保会话调用 `widget.link.click` 返回 `false` 且不接收 `link` 事件。
- 完整安全白名单见文档⌊[模组脚本开发安全限制-组件库](../../../format/SAFE.md#组件库)⌉。
