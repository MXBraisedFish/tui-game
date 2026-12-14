# `file` 库使用教程

## 前言

本文档介绍 `file` 库的异步文件模型、错误事件处理机制以及 `assets/` 沙箱读写方法，通过三个示例展示文本读取、结构化配置写入与目录枚举及二进制读写用法。

---

## 目录

| 章节                       | 说明                                           | 索引                                              |
| -------------------------- | ---------------------------------------------- | ------------------------------------------------- |
| 科普：异步任务与统一错误处理 | 区分同步校验异常与后台 `file`/`error` 事件     | [科普：异步任务与统一错误处理](#科普异步任务与统一错误处理) |
| 示例一：异步读取关卡文本   | 逐步骤检查存在性、发起读取并处理成功与失败事件 | [示例一：异步读取关卡文本](#示例一异步读取关卡文本) |
| 示例二：创建目录并写入配置 | 组合 `create_dir`、`write` 与 `serialization`  | [示例二：创建目录并写入配置](#示例二创建目录并写入配置) |
| 示例三：枚举目录与二进制读写 | 过滤扩展名扫描文件并使用 `binary_mode` 读写字节 | [示例三：枚举目录与二进制读写](#示例三枚举目录与二进制读写) |
| 常见注意点                 | `assets/` 沙箱边界、屏保权限与体积上限         | [常见注意点](#常见注意点)                         |

## 链接

| 说明                     | 链接                                         |
| ------------------------ | -------------------------------------------- |
| `file` 库 API 使用文档   | [file](../../api/file.md)                    |
| 事件协议规范             | [事件协议规范](../../format/EVENT.md)        |
| `serialization` 使用教程 | [serialization](./serialization.md)          |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：异步任务与统一错误处理

磁盘 IO 可能阻塞主线程导致画面掉帧，因此 `file`（除同步的 `file.exists` 外）、`i18n` 与 `image` 统一采用**异步任务模型**：

![异步任务统一流程](../../image/edu_async_flow.svg)

处理请求时需同时覆盖两步：
1. **同步校验**：路径越权、参数非法或队列已满（`E_QUEUE_FULL`）时当场抛出同步异常（可用 `debug.pcall` 捕获），不产生事件。
2. **异步结果**：校验通过后立即返回请求 ID（如 `"file_001"`）。后台完成后通过 `HandleEvent` 交付结果：成功为 `type = "file"`（按 `data.request_id` 匹配），失败统一为 `type = "error"`（按 `data.type == "file"`、`data.id` 与整数 `data.code` 兜底）。

---

## 示例一：异步读取关卡文本

本示例分三步读取模组 `assets/levels/stage1.txt` 并安全处理失败情况。

### 步骤 1：在 `Init` 中检查文件存在并发起异步读取

```lua
local read_req = nil
local stage_text = "加载中..."

function Init(ctx)
  if file.exists("levels/stage1.txt") then
    -- 立刻返回请求 ID，不阻塞当前帧
    read_req = file.read("levels/stage1.txt")
  else
    stage_text = "未找到关卡文件"
  end
end
```

### 步骤 2：在 `HandleEvent` 中接收成功与失败事件

```lua
function HandleEvent(event)
  if event.type == "file" and event.data.request_id == read_req then
    stage_text = event.data.text
  elseif event.type == "error" and event.data.type == "file" and event.data.id == read_req then
    -- 按错误码做兜底提示（如 404 不存在、413 超出 1 MiB、429 队列繁忙）
    stage_text = "读取失败 [" .. tostring(event.data.code) .. "]"
  end
end
```

### 步骤 3：在 `Render` 中展示当前状态

```lua
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.text(2, 2, stage_text)
end
```

【需展示图】![示例一效果](../../image/edu_file_example_1.png)

---

## 示例二：创建目录并写入配置

`file.write` 不会自动创建缺失的父目录；可先调用 `file.create_dir` 再调用 `file.write`（同一路径的写/建目录操作会自动按提交顺序串行执行）：

```lua
local write_req = nil

local function save_user_map(map_data)
  -- 确保父目录存在，再写入 JSON 文本
  file.create_dir("custom_maps")
  local json = serialization.json_encode(map_data)
  write_req = file.write("custom_maps/slot1.json", json)
end

function HandleEvent(event)
  if event.type == "file" and event.data.request_id == write_req then
    debug.info("地图写入完成：" .. event.data.path)
  elseif event.type == "error" and event.data.type == "file" and event.data.id == write_req then
    debug.warn("写入失败：" .. tostring(event.data.code) .. " " .. event.data.message)
  end
end
```

**输出：**

```lua
```

---

## 示例三：枚举目录与二进制读写

按扩展名扫描用户自定义关卡目录，以及使用 `binary_mode = true` 读写原始二进制字节：

```lua
local list_req = nil
local bin_read_req = nil

local function scan_and_load_binary()
  -- 1. 仅扫描 custom_maps 下扩展名为 json 的文件
  list_req = file.list_dir("custom_maps", { recursive = false, extension = "json" })

  -- 2. 写入并读取原始二进制数据（二进制模式读取结果在 event.data.bytes 中）
  local raw = serialization.binary_pack("<I4", 2026)
  file.write("custom_maps/header.bin", raw, { binary_mode = true })
  bin_read_req = file.read("custom_maps/header.bin", { binary_mode = true })
end

function HandleEvent(event)
  if event.type == "file" then
    if event.data.request_id == list_req then
      for i = 1, event.data.entries.n do
        debug.info("发现文件：" .. event.data.entries[i].path)
      end
    elseif event.data.request_id == bin_read_req then
      local values = serialization.binary_unpack("<I4", event.data.bytes)
      debug.info("读取二进制版本号：" .. tostring(values[1]))
    end
  end
end
```

**输出：**

```lua
```

---

## 常见注意点

- 所有路径均限定在当前模组的 `assets/` 目录内；玩家续玩存档与最佳记录请使用 `SaveGame` / `SaveBest`。
- **屏保权限**：屏保会话仅允许 `file.read` 与 `file.exists`，其余写、删、目录操作仅限游戏会话。
- 单文件读写上限 **1 MiB**；完整事件与错误码见文档⌊[事件协议规范-`file` 事件](../../format/EVENT.md#file-事件)⌉与文档⌊[事件协议规范-`error` 事件](../../format/EVENT.md#error-事件)⌉。
