# `file` 库使用教程

## 前言

如果你想读取模组包里的关卡地图 JSON、剧情文本，或者往模组 `assets/` 目录写入自定义配置，就需要用到 `file` 库。除了 `file.exists` 是立刻返回结果的同步判断外，其余读写和目录操作都是**异步**执行的。

---

## 目录

| 章节                     | 说明                                       | 索引                                            |
| ------------------------ | ------------------------------------------ | ----------------------------------------------- |
| 科普：异步任务与统一错误处理 | 为什么读写文件不立刻返回内容、怎么接结果与兜底 | [科普：异步任务与统一错误处理](#科普异步任务与统一错误处理) |
| 入门：异步读取关卡文本   | 发起 `file.read` 并在 `HandleEvent` 接收   | [入门：异步读取关卡文本](#入门异步读取关卡文本) |
| 进阶：写入文件、建目录与遍历 | 配合 `serialization` 读写配置文件          | [进阶：写入文件建目录与遍历](#进阶写入文件建目录与遍历) |
| 常见注意点               | `assets/` 沙箱边界与屏保只读限制           | [常见注意点](#常见注意点)                       |

## 链接

| 说明                    | 链接                                        |
| ----------------------- | ------------------------------------------- |
| `file` 库 API 使用文档  | [file](../../api/file.md)                   |
| 事件协议规范            | [事件协议规范](../../format/EVENT.md)       |
| `serialization` 使用教程 | [serialization](./serialization.md)        |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：异步任务与统一错误处理

读写硬盘可能耗时几毫秒甚至几十毫秒。如果让脚本原地干等，画面就会卡顿掉帧。因此 TUI GAME 的 `file`、`i18n`、`image` 三个资源库都采用统一的**异步任务模型**：

![异步任务执行与事件回调流程图](../../image/edu_async_flow.svg)

写代码时只要记住「两道防线」：

1. **调用阶段（同步）**：如果路径非法（如用了 `..`）、参数类型错了、或者后台队列满了（`E_QUEUE_FULL`），API 会**当场抛同步异常**（可用 `debug.pcall` 接住），不会产生事件。
2. **后台阶段（异步）**：校验通过后，方法立刻返回一个请求 ID（如 `"file_001"`）。后台干完活后会往 `HandleEvent` 发事件：
   - **成功**：收到 `event.type == "file"`，用 `event.data.request_id` 确认是哪次请求。
   - **失败**：统一收到 `event.type == "error"`，用 `event.data.type == "file"` 与 `event.data.id` 对应请求，再按整数 `event.data.code`（如 `404` 不存在、`403` 无权限、`413` 超过 1 MiB、`429` 队列等待超时）做友好提示或兜底！

---

## 入门：异步读取关卡文本

```lua
local read_req = nil
local level_text = "加载中..."

function Init(ctx)
  if file.exists("levels/stage1.txt") then
    read_req = file.read("levels/stage1.txt")
  else
    level_text = "未找到关卡文件"
  end
end

function HandleEvent(event)
  if event.type == "file" and event.data.request_id == read_req then
    level_text = event.data.text
  elseif event.type == "error" and event.data.type == "file" and event.data.id == read_req then
    level_text = "读取失败，错误码：" .. tostring(event.data.code)
  end
end
```

---

## 进阶：写入文件、建目录与遍历

`file.write` 不会自动创建缺失的父目录，所以写入前通常先调一次 `file.create_dir`（同一路径的目录创建与写入会自动按提交顺序依次执行）：

```lua
local save_req = nil
local list_req = nil

local function save_custom_map(map_table)
  file.create_dir("custom_maps")
  local json = serialization.json_encode(map_table)
  save_req = file.write("custom_maps/my_map.json", json)
end

local function scan_maps()
  list_req = file.list_dir("custom_maps", { extension = "json" })
end

function HandleEvent(event)
  if event.type == "file" then
    if event.data.request_id == save_req then
      debug.info("地图保存成功：" .. event.data.path)
    elseif event.data.request_id == list_req then
      for i = 1, event.data.entries.n do
        debug.info("发现地图：" .. event.data.entries[i].path)
      end
    end
  elseif event.type == "error" and event.data.type == "file" then
    debug.warn("文件操作失败 [" .. tostring(event.data.code) .. "] " .. event.data.message)
  end
end
```

如果需要读写图片或压缩包等非文本原始字节，在 `file.read` / `file.write` 选项中传 `binary_mode = true`（读取结果在 `event.data.bytes` 中）。

---

## 常见注意点

- 所有路径均相对于当前模组的 `assets/` 目录，不能跳出 `assets/`；如果只是想存玩家续玩存档或最高分，请优先使用 `SaveGame` / `SaveBest` 回调。
- **屏保权限**：屏保会话只允许调用 `file.read` 和 `file.exists`，写入、建目录、删除、枚举仅限游戏会话。
- 单文件读写上限为 **1 MiB**，完整事件字段与错误码见文档⌊[事件协议规范-`file` 事件](../../format/EVENT.md#file-事件)⌉与文档⌊[事件协议规范-`error` 事件](../../format/EVENT.md#error-事件)⌉。
