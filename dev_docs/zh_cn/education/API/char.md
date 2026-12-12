# `char` 库使用教程

## 前言

在终端里画好看的窗口边框，或者随机挑字符做特效时，总去复制粘贴制表符和字母表很麻烦。`char` 库是一个纯常量库，提前为你准备好了四套边框字符和常用 ASCII 字符数组。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 里面装了哪些常量     | 四套边框表 + 六组 ASCII 字符数组         | [里面装了哪些常量](#里面装了哪些常量)         |
| 入门：直接画不同风格边框 | 配合 `draw.stroke_rect` 切换边框样式   | [入门：直接画不同风格边框](#入门直接画不同风格边框) |
| 进阶：用字符集做随机字符特效 | 搭配 `random` 生成随机字符雨或密码 | [进阶：用字符集做随机字符特效](#进阶用字符集做随机字符特效) |
| 常见注意点           | 全部常量均为只读                         | [常见注意点](#常见注意点)                     |

## 链接

| 说明                   | 链接                        |
| ---------------------- | --------------------------- |
| `char` 库 API 使用文档 | [char](../../api/char.md)   |
| `draw` 使用教程        | [draw](./draw.md)           |

---

## 里面装了哪些常量

- **边框样式表**（可直接传给 `draw.stroke_rect` 的 `border_chars`）：
  - `char.LINE`（单线 `┌─┐`）
  - `char.BOLD_LINE`（粗线 `┏━┓`）
  - `char.DOUBLE_LINE`（双线 `╔═╗`）
  - `char.ROUNDED_LINE`（圆角 `╭─╮`）
- **ASCII 字符数组**：`char.ASCII_NUMBER`（数字）、`char.ASCII_LOWERCASE`（小写字母）、`char.ASCII_UPPERCASE`（大写字母）、`char.ASCII_LETTER`（全部字母）、`char.ASCII_CHARACTER`（标点符号）、`char.ASCII`（全部可打印 ASCII）。

---

## 入门：直接画不同风格边框

```lua
function Render()
  draw.stroke_rect(2, 1, 18, 5, {
    border_chars = char.ROUNDED_LINE,
    fg = color.BRIGHT_CYAN,
  })
  draw.stroke_rect(22, 1, 18, 5, {
    border_chars = char.DOUBLE_LINE,
    fg = color.BRIGHT_YELLOW,
  })
end
```

---

## 进阶：用字符集做随机字符特效

做屏保数字雨或随机故障字符时，直接按索引从 `char.ASCII_LETTER` / `char.ASCII` 里抽字符就行：

```lua
local function random_glyph()
  local pool = char.ASCII_LETTER
  local idx = random.randint({ min = 1, max = #pool })
  return pool[idx]
end
```

也可以把边框表里的单个字符取出来拼自定义 UI（例如 `char.LINE.top` 画一条横分隔线）。

---

## 常见注意点

- `char` 库里的所有表和数组均为**只读常量**，不能直接往里面插入或修改元素；如果需要自定义增删，先 `table.deepcopy` 一份再改。
