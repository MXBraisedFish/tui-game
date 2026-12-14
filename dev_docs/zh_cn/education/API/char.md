# `char` 库使用教程

## 前言

本文档介绍纯常量库 `char` 内置的四套边框样式表与六组 ASCII 字符数组，通过两个示例展示边框绘制与随机字符抽样的常见用法。

---

## 目录

| 章节                     | 说明                                       | 索引                                              |
| ------------------------ | ------------------------------------------ | ------------------------------------------------- |
| 内置常量一览             | 四套边框字符表与六组 ASCII 字符数组        | [内置常量一览](#内置常量一览)                     |
| 示例一：绘制不同风格的面板边框 | 逐步骤结合 `draw.stroke_rect` 与单字符分隔线 | [示例一：绘制不同风格的面板边框](#示例一绘制不同风格的面板边框) |
| 示例二：使用字符集生成随机内容 | 搭配 `random` 生成数字雨字符与随机验证码   | [示例二：使用字符集生成随机内容](#示例二使用字符集生成随机内容) |
| 常见注意点               | 只读常量保护与自定义拷贝                   | [常见注意点](#常见注意点)                         |

## 链接

| 说明                   | 链接                        |
| ---------------------- | --------------------------- |
| `char` 库 API 使用文档 | [char](../../api/char.md)   |
| `draw` 使用教程        | [draw](./draw.md)           |
| `random` 使用教程      | [random](./random.md)       |

---

## 内置常量一览

- **边框字符表**（可直接传给 `draw.stroke_rect` 的 `border_chars`）：
  - `char.LINE`（单线 `┌─┐`）、`char.BOLD_LINE`（粗线 `┏━┓`）、`char.DOUBLE_LINE`（双线 `╔═╗`）、`char.ROUNDED_LINE`（圆角 `╭─╮`）
- **ASCII 字符数组**：
  - `char.ASCII_NUMBER`（数字）、`char.ASCII_LOWERCASE`（小写字母）、`char.ASCII_UPPERCASE`（大写字母）、`char.ASCII_LETTER`（全部字母）、`char.ASCII_CHARACTER`（标点符号）、`char.ASCII`（全部可打印 ASCII）

---

## 示例一：绘制不同风格的面板边框

本示例分两步用内置边框表画窗口外框，并取出表内横线字符拼出标题分隔线。

### 步骤 1：用 `char.ROUNDED_LINE` 与 `char.DOUBLE_LINE` 绘制外框

```lua
function Render()
  -- 圆角外框适合提示卡或普通对话框
  draw.stroke_rect(2, 1, 20, 6, {
    border_chars = char.ROUNDED_LINE,
    fg = color.BRIGHT_CYAN,
  })
  -- 双线外框适合主菜单或重要弹窗
  draw.stroke_rect(24, 1, 20, 6, {
    border_chars = char.DOUBLE_LINE,
    fg = color.BRIGHT_YELLOW,
  })
end
```

### 步骤 2：复用边框表内的单字符画内部分隔线

```lua
local function draw_divider(x, y, width)
  -- 取出单线边框的横向字符 "─" 重复拼接
  local line = string.rep(char.LINE.top, width)
  draw.text(x, y, line, { fg = color.GRAY })
end
```

【需展示图】![示例一效果](../../image/edu_char_example_1.png)

---

## 示例二：使用字符集生成随机内容

从内置 ASCII 数组中按随机索引抽样，可用于屏保字符雨、乱码解密效果或生成随机房间编号：

```lua
-- 生成指定长度的随机大写字母+数字编码（例如房间号 "A7K3"）
local function generate_code(length)
  local chars = {}
  for i = 1, length do
    -- 偶数位抽数字，奇数位抽大写字母
    local pool = (i % 2 == 0) and char.ASCII_NUMBER or char.ASCII_UPPERCASE
    local idx = random.randint({ min = 1, max = #pool })
    chars[i] = pool[idx]
  end
  return table.concat(chars)
end

debug.info("房间号：" .. generate_code(6))
```

**输出：**

```lua
```

---

## 常见注意点

- `char` 库中的所有表与数组均为**只读常量**，禁止直接修改；如需自定义增删字符，先通过 `table.deepcopy` 拷贝一份副本再修改。
