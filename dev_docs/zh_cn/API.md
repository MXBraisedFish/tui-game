# API 文档

---

## 目录

- [API 使用注意事项](#api-使用注意事项)
- [原生 Lua API 重定向文档索引](#原生-lua-api-重定向文档索引)
- [API 子库文档索引](#api-子库文档索引)
- [API 使用标准](#api-使用标准)

---

## API 使用注意事项

TUI GAME 使用 Lua 作为脚本语言。
Lua 基础语法保持不变，但程序对脚本运行环境的原生 Lua API 均有所改造，并提供了便于脚本开发的专用 API。

---

## 原生 Lua API 重定向文档索引

| 说明                           | 索引                                                   |
| ------------------------------ | ------------------------------------------------------ |
| Lua 原版方法与常量重定向速查表 | [Lua 原版方法与常量重定向速查表](./format/OVERRIDE.md) |

---

## API 子库文档索引

| 库名                 | 作用                                                     | 索引                                                | 教程                                                          | 包含        |
| -------------------- | -------------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------- | ----------- |
| `lifecycle`          | 用于脚本的生命周期                                       | [LIFECYCLE](./api/lifecycle.md)                     | [教程](./education/API/lifecycle.md)                          | 方法        |
| `align`              | 用于计算绘制坐标                                         | [ALIGN](./api/align.md)                             | [教程](./education/API/align.md)                              | 方法 / 常量 |
| `animation`          | 提供插值轨道引擎                                         | [ANIMATION](./api/animation.md)                     | [教程](./education/API/animation.md)                          | 方法 / 常量 |
| `base`               | 提供 Lua 的基础操作                                      | [BASE](./api/base.md)                               | [教程](./education/API/base.md)                               | 方法        |
| `char`               | 提供常用的字符集常量                                     | [CHAR](./api/char.md)                               | [教程](./education/API/char.md)                               | 常量        |
| `color`              | 提供基础颜色与标准颜色字符串构造                         | [COLOR](./api/color.md)                             | [教程](./education/API/color.md)                              | 方法 / 常量 |
| `date`               | 用于获取当前时间，并在毫秒时间戳与年月日、时分秒之间转换 | [DATE](./api/date.md)                               | [教程](./education/API/date.md)                               | 方法 / 常量 |
| `debug`              | 提供调试日志、断言和受保护调用                           | [DEBUG](./api/debug.md)                             | [教程](./education/API/debug.md)                              | 方法 / 常量 |
| `draw`               | 提供终端画布绘制指令                                     | [DRAW](./api/draw.md)                               | [教程](./education/API/draw.md)                               | 方法        |
| `effect`             | 提供画布字符着色器                                       | [EFFECT](./api/effect.md)                           | [教程](./education/API/effect.md)                             | 方法 / 常量 |
| `encoding`           | 用于在原始字符串与编码之间相互转换                       | [ENCODING](./api/encoding.md)                       | [教程](./education/API/encoding.md)                           | 方法        |
| `events`             | 提供对当前游戏输入动作队列的控制                         | [EVENTS](./api/events.md)                           | [教程](./education/API/events.md)                             | 方法        |
| `file`               | 提供 `assets/` 目录中的异步文件操作                      | [FILE](./api/file.md)                               | [教程](./education/API/file.md)                               | 方法 / 常量 |
| `frame`              | 提供会话渲染帧率控制与实测帧率查询                       | [FRAME](./api/frame.md)                             | [教程](./education/API/frame.md)                              | 方法        |
| `game`               | 提供退出游戏、保存继续游戏数据和保存最佳记录的控制       | [GAME](./api/game.md)                               | [教程](./education/API/game.md)                               | 方法        |
| `i18n`               | 用来异步加载语言资源，并按命名空间和键名读取翻译文本     | [I18N](./api/i18n.md)                               | [教程](./education/API/i18n.md)                               | 方法        |
| `image`              | 将包内图片转换为终端方块字形富文本，并通过事件交付结果   | [IMAGE](./api/image.md)                             | [教程](./education/API/image.md)                              | 方法 / 常量 |
| `ime`                | 用于控制输入法                                           | [IME](./api/ime.md)                                 | [教程](./education/API/ime.md)                                | 方法        |
| `keyboard`           | 用于控制键盘动作事件                                     | [KEYBOARD](./api/keyboard.md)                       | [教程](./education/API/keyboard.md)                           | 方法        |
| `loader`             | 用于加载并执行 Lua 模块                                  | [LOADER](./api/loader.md)                           | [教程](./education/API/loader.md)                             | 方法        |
| `math`               | 提供数学常量和计算方法                                   | [MATH](./api/math.md)                               | [教程](./education/API/math.md)                               | 方法 / 常量 |
| `measurement`        | 用于测量文本占用的终端显示列数与行数                     | [MEASUREMENT](./api/measurement.md)                 | [教程](./education/API/measurement.md)                        | 方法        |
| `mouse`              | 用于控制原生鼠标事件                                     | [MOUSE](./api/mouse.md)                             | [教程](./education/API/mouse.md)                              | 方法        |
| `random`             | 提供随机数生成和随机数生成器管理                         | [RANDOM](./api/random.md)                           | [教程](./education/API/random.md)                             | 方法 / 常量 |
| `serialization`      | 提供多种格式的数据编码和解码                             | [SERIALIZATION](./api/serialization.md)             | [教程](./education/API/serialization.md)                      | 方法 / 常量 |
| `slice`              | 用于创建和管理图层切片对象                               | [SLICE](./api/slice.md)                             | [教程](./education/API/slice.md)                              | 方法        |
| `string`             | 提供字符串处理                                           | [STRING](./api/string.md)                           | [教程](./education/API/string.md)                             | 方法 / 常量 |
| `table`              | 提供表的操作                                             | [TABLE](./api/table.md)                             | [教程](./education/API/table.md)                              | 方法        |
| `timer`              | 提供计时器管理                                           | [TIMER](./api/timer.md)                             | [教程](./education/API/timer.md)                              | 方法        |
| `utf8`               | 提供 UTF-8 字符串处理                                    | [UTF8](./api/utf8.md)                               | [教程](./education/API/utf8.md)                               | 方法        |
| `widget.hitbox`      | 用于设置鼠标响应区域                                     | [WIDGET.HITBOX](./api/widget/hitbox.md)             | [教程](./education/API/widget/hitbox.md)                      | 方法        |
| `widget.input`       | 用于设置输入框                                           | [WIDGET.INPUT](./api/widget/input.md)               | [教程](./education/API/widget/input.md)                       | 方法 / 常量 |
| `widget.link`        | 用于设置链接内容                                         | [WIDGET.LINK](./api/widget/link.md)                 | [教程](./education/API/widget/link.md)                        | 方法        |
| `widget.markdown`    | 用于设置 Markdown 文档                                   | [WIDGET.MARKDOWN](./api/widget/markdown.md)         | [教程](./education/API/widget/markdown.md)                    | 方法        |
| `widget.progressbar` | 用于设置进度条                                           | [WIDGET.PROGRESSBAR](./api/widget/progressbar.md)   | [教程](./education/API/widget/progressbar.md)                 | 方法        |
| `widget.scrollbox`   | 用于设置滚动框                                           | [WIDGET.SCROLLBOX](./api/widget/scrollbox.md)       | [教程](./education/API/widget/scrollbox.md)                   | 方法 / 常量 |
| `widget.table`       | 用于设置表格                                             | [WIDGET.TABLE](./api/widget/table.md)               | [教程](./education/API/widget/table.md)                       | 方法        |

---

## API 使用标准

### 生命周期回调 API

**库**：`lifecycle`。

通过声明函数的方式使用，并接收固定参数和返回所需的值。

**示例**：

```lua
function Init(ctx)
  -- 初始化逻辑
end
```

### 库 API

**库**：除 `lifecycle` 之外的所有库。

使用 `库名.方法名(...)` 调用。

- 必填参数按顺序传递。
- 选填参数放在末尾的表中（可省略或传递 `{}`）。

**示例**：

```lua
draw.text(1, 2, "Hello TUI GAME", { fg = color.WHITE }) -- 在画布的坐标 (1, 2) 作为起始位置绘制字符串 "Hello TUI GAME"，字符前景颜色为白色
```
