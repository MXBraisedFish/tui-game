# Lua 好习惯建议

> 该教程文档使用的是原生 Lua 语言，语法本身完全合规，但 TUI GAME 程序并非原生 Lua 运行器，因此无法直接运行该文档中的代码。

---

掌握语法之后，养成良好的 Lua 编码习惯能大幅减少隐蔽 Bug，也能让你的脚本在 TUI GAME 的内存与回调预算下跑得更稳。

## 1. 少用全局，变量、函数和模块一律优先使用 `local`

在 Lua 中不写 `local` 会自动变成全局变量或全局函数，不仅访问速度更慢，还极易在多文件协作时互相覆盖。除了 TUI GAME 要求的生命周期回调（`Init`、`HandleEvent`、`Update`、`UpdateFrame`、`Render`、`SaveGame`、`SaveBest`）外，其余变量与函数都应尽量声明为 `local`。

```lua
local x = 1                 -- 好：局部变量
y = 1                       -- 坏：意外污染全局环境

local function helper() end -- 好：局部辅助函数
function helper() end       -- 坏：全局函数

local M = {}                -- 好：模块表保持局部
return M
```

---

## 2. 判断 `nil` 时尽量显式比较

由于 Lua 中 `false` 和 `nil` 都会让 `if not x then` 成立，当变量可能合法取值 `false`（如布尔开关）时，必须显式判断 `== nil` / `~= nil`：

```lua
-- 区分“未传参（nil）”与“显式关闭（false）”
if opts.visible == nil then
  opts.visible = true
end
```

---

## 3. 正确使用 `and` / `or` 短路求值

`and` 和 `or` 返回的是操作数本身而非一定是布尔值：
- 用 `val = input or default` 赋默认值时，确认 `input` 不会合法取 `false`；
- 用 `cond and a or b` 模拟三元运算时，确认 `a` 必然为真值（不能是 `false` 或 `nil`），否则改写为 `if / else`。

```lua
local name = input or "default" -- 常用默认值写法（字符串必然为真）
```

---

## 4. 字符串拼接用 `..`，数字两侧始终留空格

紧贴数字的 `..` 会被误判成小数点语法错误，养成运算符两侧留空格的习惯既安全又易读：

```lua
local s = x .. y -- 好
local s = x..y   -- 坏，若 x 为数字字面量（如 1..2）会直接报错
```

---

## 5. 不在稀疏表或中文字符串上依赖 `#`

- `#t` 只返回数组部分的边界，遇到含 `nil` 空洞的表或字典表时结果不可控；
- `#"中文"` 返回的是 UTF-8 字节数而不是字符数或终端列宽。

在 TUI GAME 中统计表大小请用 `table.count` / `table.count_array`，统计文本字符数与显示宽度请用 `utf8.len` / `measurement.width`。

---

## 6. 列表边遍历边删除时采用倒序循环

正序遍历时调用 `table.remove` 会导致后面的元素前移，从而跳过紧挨着的下一项；改用倒序遍历即可彻底避免漏删：

```lua
for i = #bullets, 1, -1 do
  if bullets[i].expired then
    table.remove(bullets, i)
  end
end
```

---

## 7. 用 `:` 或 `.` 定义的方法，调用时保持一致

混用 `.` 与 `:` 会导致参数错位（多传或少传一个 `self`），往往在调用深处才暴露 `attempt to index a nil value` 错误：

```lua
function Obj:method(x) end
obj:method(10)       -- 定义与调用统一用 :

function Obj.method(self, x) end
obj.method(obj, 10)  -- 定义与调用统一用 .
```

---

## 8. 用表分派替代超长 `if / elseif` 链

当需要根据动作名、状态名执行不同分支时，用表把名称映射到处理函数比十几层 `elseif` 更清晰也更易扩展：

```lua
local handlers = {
  move_left  = function() player.x = player.x - 1 end,
  move_right = function() player.x = player.x + 1 end,
  jump       = function() player.vy = -10 end,
}

local fn = handlers[action_name]
if fn ~= nil then
  fn()
end
```

---

## 9. 减少高频回调中的临时对象分配，及时释放不再使用的引用

在每秒运行几十次的 `Update` 与 `Render` 中，尽量避免在循环内部反复创建大型临时表或拼接大量碎片字符串，以减轻垃圾回收（GC）负担、留足回调预算；不再需要的大表或缓存数据，及时置为 `nil` 协助回收：

```lua
cached_map = nil -- 切关后释放旧地图引用，便于 GC 回收
```

---

## 10. 为关键状态与非直观逻辑写明注释

注释重点写清**“为什么这样写”和边界约定**，而不是逐行复述代码本身：

```lua
-- 留出 1 列边距，避免宽字符贴边被裁切
local inner_width = math.max({ 1, canvas_w - 2 })
```

---

| 上一篇                                   |
| ---------------------------------------- |
| [Lua 元表与伪面向对象](./7_metatable.md) |
