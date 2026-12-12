# `widget.link` 库使用教程

## 前言

想在「关于」页面放一个模组官网、GitHub 主页链接，或者一键打开模组 `assets/` 里的说明文档/图片？`widget.link` 提供了自带悬停高亮、支持点击打开或复制链接地址的超链接组件。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 组件构成与允许的目标 | 绘制 + 交互组件，以及安全的链接白名单    | [组件构成与允许的目标](#组件构成与允许的目标) |
| 入门：放一个可点击的网页链接 | 创建、绘制并监听 `link` 点击事件       | [入门：放一个可点击的网页链接](#入门放一个可点击的网页链接) |
| 进阶：打开包内文档与模拟点击 | 指向 `assets/` 文件及 `widget.link.click` | [进阶：打开包内文档与模拟点击](#进阶打开包内文档与模拟点击) |
| 常见注意点           | 打开冷却时间与安全限制                   | [常见注意点](#常见注意点)                     |

## 链接

| 说明                          | 链接                                           |
| ----------------------------- | ---------------------------------------------- |
| `widget.link` 库 API 使用文档 | [widget.link](../../../api/widget/link.md)     |
| 事件协议规范                  | [事件协议规范](../../../format/EVENT.md)       |
| 模组脚本开发安全限制          | [模组脚本开发安全限制](../../../format/SAFE.md) |

---

## 组件构成与允许的目标

`widget.link` 由 **绘制组件 + 交互组件** 构成，固定单行显示。

出于安全考虑，链接目标仅支持以下两类：
1. **网页地址**：以 `http://` 或 `https://` 开头的合法 URL；
2. **包内资源路径**：当前模组 `assets/` 下的安全相对路径（允许目录及 `.txt`/`.md`/`.pdf`/常见图片/音视频/JSON/CSV 等文件，禁止可执行文件与越界路径）。

---

## 入门：放一个可点击的网页链接

```lua
local repo_link = nil

function Init(ctx)
  repo_link = widget.link.create("访问项目主页", "https://github.com/MXBraisedFish/tui-game", {
    fg = color.BRIGHT_BLUE,
    hover_fg = color.BRIGHT_CYAN,
    underline = true,
  })
end

function HandleEvent(event)
  if event.type == "link" and event.data.id == repo_link then
    debug.info("链接被点击：" .. event.data.link)
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  widget.link.draw(repo_link, 4, 2)
end
```

---

## 进阶：打开包内文档与模拟点击

如果想让键盘选中链接后按确认键也能触发（不依赖鼠标），可以调用 `widget.link.click(id)`：

```lua
local guide_link = widget.link.create("打开本地攻略", "docs/guide.md", {
  copy_to_clipboard = false,
})

-- 键盘确认时模拟点击（会触发 kind = "simulated_click" 的 link 事件）
widget.link.click(guide_link)
```

---

## 常见注意点

- 外部打开操作有 **500 ms** 冷却间隔，避免短时间内重复弹出大量浏览器或文件窗口。
- 屏保会话调用 `widget.link.click` 会直接返回 `false`，且不接收 `link` 事件。
- 详细允许的文件扩展名见文档⌊[模组脚本开发安全限制-组件库](../../../format/SAFE.md#组件库)⌉。
