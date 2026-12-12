# Lua 原生方法与常量重定向速查表

## 前言

为保证开发者获得更便捷、统一的开发方式，程序对大部分 Lua 原生库、方法及常量的使用方式进行了重定向。本文档将列出所有 Lua 原生库、方法及常量的重定向指引。

---

## 目录

| 章节           | 说明                                         | 索引                              |
| -------------- | -------------------------------------------- | --------------------------------- |
| 重定向方式说明 | 各类重定向方式的含义与数量统计               | [重定向方式说明](#重定向方式说明) |
| 库             | Lua 原生标准库的重定向与禁用对照             | [库](#库)                         |
| 常量           | Lua 原生常量与全局环境字段的重定向与禁用对照 | [常量](#常量)                     |
| 方法           | Lua 原生标准方法的重定向与禁用对照           | [方法](#方法)                     |

## 链接

| 说明             | 链接                           |
| ---------------- | ------------------------------ |
| API 总文档       | [API 文档](../API.md)          |
| 模组脚本开发安全限制 | [模组脚本开发安全限制](./SAFE.md) |

---

## 重定向方式说明

| 重定向方式                | 说明                                                                 | 总数 |
| ------------------------- | -------------------------------------------------------------------- | ---- |
| 未重定向                  | 完全保留 Lua 原生实现，未作任何修改                                  | 0    |
| 完全禁用                  | 该库、方法或常量已完全禁用                                           | 59   |
| 同名替换                  | 保留原名称，但程序对使用方法做出修改                                 | 48   |
| 库内改名                  | 保留在原所属库内，但程序对其进行了重命名                             | 8    |
| 迁移到其他库              | 保留其对应能力，但程序将其迁移至其他专用库中                         | 22   |
| 提供额外的入口            | 保留原全局调用方式，同时额外提供调用入口                             | 12   |
| 同名替换 / 提供额外的入口 | 同时对使用方法做出修改并额外提供调用入口                             | 2    |
| 部分迁移                  | 原库已移除，部分能力被迁移，部分由其他专用库替代，另有部分被完全禁用 | 3    |

---

## 库

| 原始库名    | 重定向库名               | 重定向方式     | 文档链接                                                                          |
| ----------- | ------------------------ | -------------- | --------------------------------------------------------------------------------- |
| `base`      | `base`                   | 提供额外的入口 | [base 库](../api/base.md)                                                         |
| `os`        | `date` / `file` / `game` | 部分迁移       | [date 库](../api/date.md) / [file 库](../api/file.md) / [game 库](../api/game.md) |
| `debug`     | `debug`                  | 同名替换       | [debug 库](../api/debug.md)                                                       |
| `io`        | `file`                   | 部分迁移       | [file 库](../api/file.md)                                                         |
| `package`   | `loader`                 | 部分迁移       | [loader 库](../api/loader.md)                                                     |
| `math`      | `math`                   | 同名替换       | [math 库](../api/math.md)                                                         |
| `string`    | `string`                 | 同名替换       | [string 库](../api/string.md)                                                     |
| `table`     | `table`                  | 同名替换       | [table 库](../api/table.md)                                                       |
| `utf8`      | `utf8`                   | 同名替换       | [utf8 库](../api/utf8.md)                                                         |
| `coroutine` | -                        | 完全禁用       | -                                                                                 |

---

## 常量

| 原始常量名          | 重定向常量名             | 重定向方式   | 文档链接                    |
| ------------------- | ------------------------ | ------------ | --------------------------- |
| `_VERSION`          | `debug.VERSION`          | 迁移到其他库 | [debug 库](../api/debug.md) |
| `math.huge`         | `math.POSITIVE_INFINITE` | 库内改名     | [math 库](../api/math.md)   |
| `math.maxinteger`   | `math.MAX_INTEGER`       | 库内改名     | [math 库](../api/math.md)   |
| `math.mininteger`   | `math.MIN_INTEGER`       | 库内改名     | [math 库](../api/math.md)   |
| `math.pi`           | `math.PI`                | 库内改名     | [math 库](../api/math.md)   |
| `_G`                | -                        | 完全禁用     | -                           |
| `io.stderr`         | -                        | 完全禁用     | -                           |
| `io.stdin`          | -                        | 完全禁用     | -                           |
| `io.stdout`         | -                        | 完全禁用     | -                           |
| `package.config`    | -                        | 完全禁用     | -                           |
| `package.cpath`     | -                        | 完全禁用     | -                           |
| `package.loaded`    | -                        | 完全禁用     | -                           |
| `package.path`      | -                        | 完全禁用     | -                           |
| `package.preload`   | -                        | 完全禁用     | -                           |
| `package.searchers` | -                        | 完全禁用     | -                           |
| `utf8.charpattern`  | -                        | 完全禁用     | -                           |

---

## 方法

| 原始方法名              | 重定向方法名                          | 重定向方式                | 文档链接                                    |
| ----------------------- | ------------------------------------- | ------------------------- | ------------------------------------------- |
| `getmetatable`          | `getmetatable` / `base.getmetatable`  | 提供额外的入口            | [base 库](../api/base.md)                   |
| `ipairs`                | `ipairs` / `base.ipairs`              | 提供额外的入口            | [base 库](../api/base.md)                   |
| `next`                  | `next` / `base.next`                  | 同名替换 / 提供额外的入口 | [base 库](../api/base.md)                   |
| `pairs`                 | `pairs` / `base.pairs`                | 提供额外的入口            | [base 库](../api/base.md)                   |
| `rawequal`              | `rawequal` / `base.rawequal`          | 提供额外的入口            | [base 库](../api/base.md)                   |
| `rawget`                | `rawget` / `base.rawget`              | 提供额外的入口            | [base 库](../api/base.md)                   |
| `rawlen`                | `rawlen` / `base.rawlen`              | 提供额外的入口            | [base 库](../api/base.md)                   |
| `rawset`                | `rawset` / `base.rawset`              | 提供额外的入口            | [base 库](../api/base.md)                   |
| `select`                | `select` / `base.select`              | 提供额外的入口            | [base 库](../api/base.md)                   |
| `setmetatable`          | `setmetatable` / `base.setmetatable`  | 提供额外的入口            | [base 库](../api/base.md)                   |
| `tonumber`              | `tonumber` / `base.tonumber`          | 同名替换 / 提供额外的入口 | [base 库](../api/base.md)                   |
| `tostring`              | `tostring` / `base.tostring`          | 提供额外的入口            | [base 库](../api/base.md)                   |
| `type`                  | `type` / `base.type`                  | 提供额外的入口            | [base 库](../api/base.md)                   |
| `os.date`               | `date.now` / `date.timestamp_to_date` | 迁移到其他库              | [date 库](../api/date.md)                   |
| `os.difftime`           | `date.timestamp_diff`                 | 迁移到其他库              | [date 库](../api/date.md)                   |
| `os.time`               | `date.now` / `date.date_to_timestamp` | 迁移到其他库              | [date 库](../api/date.md)                   |
| `assert`                | `debug.assert`                        | 迁移到其他库              | [debug 库](../api/debug.md)                 |
| `pcall`                 | `debug.pcall`                         | 迁移到其他库              | [debug 库](../api/debug.md)                 |
| `print`                 | `debug.print`                         | 迁移到其他库              | [debug 库](../api/debug.md)                 |
| `warn`                  | `debug.warn`                          | 迁移到其他库              | [debug 库](../api/debug.md)                 |
| `xpcall`                | `debug.xpcall`                        | 迁移到其他库              | [debug 库](../api/debug.md)                 |
| `os.remove`             | `file.remove`                         | 迁移到其他库              | [file 库](../api/file.md)                   |
| `os.exit`               | `game.exit_game`                      | 迁移到其他库              | [game 库](../api/game.md)                   |
| `dofile`                | `loader.dofile`                       | 迁移到其他库              | [loader 库](../api/loader.md)               |
| `loadfile`              | `loader.loadfile`                     | 迁移到其他库              | [loader 库](../api/loader.md)               |
| `require`               | `loader.require`                      | 迁移到其他库              | [loader 库](../api/loader.md)               |
| `math.abs`              | `math.abs`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.acos`             | `math.acos`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.asin`             | `math.asin`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.atan`             | `math.atan`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.atan2`            | `math.atan2`                          | 同名替换                  | [math 库](../api/math.md)                   |
| `math.ceil`             | `math.ceil`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.cos`              | `math.cos`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.deg`              | `math.deg`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.exp`              | `math.exp`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.floor`            | `math.floor`                          | 同名替换                  | [math 库](../api/math.md)                   |
| `math.fmod`             | `math.fmod`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.frexp`            | `math.frexp`                          | 同名替换                  | [math 库](../api/math.md)                   |
| `math.ldexp`            | `math.ldexp`                          | 同名替换                  | [math 库](../api/math.md)                   |
| `math.log`              | `math.log`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.max`              | `math.max`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.min`              | `math.min`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.modf`             | `math.modf`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.pow`              | `math.pow`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.rad`              | `math.rad`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.sin`              | `math.sin`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.sqrt`             | `math.sqrt`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.tan`              | `math.tan`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.tointeger`        | `math.tointeger`                      | 同名替换                  | [math 库](../api/math.md)                   |
| `math.type`             | `math.type`                           | 同名替换                  | [math 库](../api/math.md)                   |
| `math.ult`              | `math.ult`                            | 同名替换                  | [math 库](../api/math.md)                   |
| `math.random`           | `random.randint` / `random.randfloat` | 迁移到其他库              | [random 库](../api/random.md)               |
| `math.randomseed`       | `random.create` / `random.set`        | 迁移到其他库              | [random 库](../api/random.md)               |
| `string.pack`           | `serialization.binary_pack`           | 迁移到其他库              | [serialization 库](../api/serialization.md) |
| `string.packsize`       | `serialization.binary_packsize`       | 迁移到其他库              | [serialization 库](../api/serialization.md) |
| `string.unpack`         | `serialization.binary_unpack`         | 迁移到其他库              | [serialization 库](../api/serialization.md) |
| `string.find`           | `string.find`                         | 同名替换                  | [string 库](../api/string.md)               |
| `string.format`         | `string.format`                       | 同名替换                  | [string 库](../api/string.md)               |
| `string.gmatch`         | `string.gmatch`                       | 同名替换                  | [string 库](../api/string.md)               |
| `string.gsub`           | `string.gsub`                         | 同名替换                  | [string 库](../api/string.md)               |
| `string.lower`          | `string.lower`                        | 同名替换                  | [string 库](../api/string.md)               |
| `string.match`          | `string.match`                        | 同名替换                  | [string 库](../api/string.md)               |
| `string.rep`            | `string.rep`                          | 同名替换                  | [string 库](../api/string.md)               |
| `string.reverse`        | `string.reverse`                      | 同名替换                  | [string 库](../api/string.md)               |
| `string.sub`            | `string.sub`                          | 同名替换                  | [string 库](../api/string.md)               |
| `string.upper`          | `string.upper`                        | 同名替换                  | [string 库](../api/string.md)               |
| `table.concat`          | `table.concat`                        | 同名替换                  | [table 库](../api/table.md)                 |
| `table.insert`          | `table.insert`                        | 同名替换                  | [table 库](../api/table.md)                 |
| `table.move`            | `table.move`                          | 同名替换                  | [table 库](../api/table.md)                 |
| `table.pack`            | `table.pack`                          | 同名替换                  | [table 库](../api/table.md)                 |
| `table.remove`          | `table.remove`                        | 同名替换                  | [table 库](../api/table.md)                 |
| `table.sort`            | `table.sort`                          | 同名替换                  | [table 库](../api/table.md)                 |
| `table.unpack`          | `table.unpack`                        | 同名替换                  | [table 库](../api/table.md)                 |
| `string.byte`           | `utf8.char_to_ascii`                  | 迁移到其他库              | [utf8 库](../api/utf8.md)                   |
| `string.char`           | `utf8.ascii_to_char`                  | 迁移到其他库              | [utf8 库](../api/utf8.md)                   |
| `string.len`            | `utf8.byte_len`                       | 迁移到其他库              | [utf8 库](../api/utf8.md)                   |
| `utf8.char`             | `utf8.codepoint_to_char`              | 库内改名                  | [utf8 库](../api/utf8.md)                   |
| `utf8.codepoint`        | `utf8.char_to_codepoint`              | 库内改名                  | [utf8 库](../api/utf8.md)                   |
| `utf8.codes`            | `utf8.codepoints`                     | 库内改名                  | [utf8 库](../api/utf8.md)                   |
| `utf8.len`              | `utf8.len`                            | 同名替换                  | [utf8 库](../api/utf8.md)                   |
| `utf8.offset`           | `utf8.char_byte_position`             | 库内改名                  | [utf8 库](../api/utf8.md)                   |
| `collectgarbage`        | -                                     | 完全禁用                  | -                                           |
| `coroutine.close`       | -                                     | 完全禁用                  | -                                           |
| `coroutine.create`      | -                                     | 完全禁用                  | -                                           |
| `coroutine.isyieldable` | -                                     | 完全禁用                  | -                                           |
| `coroutine.resume`      | -                                     | 完全禁用                  | -                                           |
| `coroutine.running`     | -                                     | 完全禁用                  | -                                           |
| `coroutine.status`      | -                                     | 完全禁用                  | -                                           |
| `coroutine.wrap`        | -                                     | 完全禁用                  | -                                           |
| `coroutine.yield`       | -                                     | 完全禁用                  | -                                           |
| `debug.debug`           | -                                     | 完全禁用                  | -                                           |
| `debug.gethook`         | -                                     | 完全禁用                  | -                                           |
| `debug.getinfo`         | -                                     | 完全禁用                  | -                                           |
| `debug.getlocal`        | -                                     | 完全禁用                  | -                                           |
| `debug.getmetatable`    | -                                     | 完全禁用                  | -                                           |
| `debug.getregistry`     | -                                     | 完全禁用                  | -                                           |
| `debug.getupvalue`      | -                                     | 完全禁用                  | -                                           |
| `debug.getuservalue`    | -                                     | 完全禁用                  | -                                           |
| `debug.sethook`         | -                                     | 完全禁用                  | -                                           |
| `debug.setlocal`        | -                                     | 完全禁用                  | -                                           |
| `debug.setmetatable`    | -                                     | 完全禁用                  | -                                           |
| `debug.setupvalue`      | -                                     | 完全禁用                  | -                                           |
| `debug.setuservalue`    | -                                     | 完全禁用                  | -                                           |
| `debug.traceback`       | -                                     | 完全禁用                  | -                                           |
| `debug.upvalueid`       | -                                     | 完全禁用                  | -                                           |
| `debug.upvaluejoin`     | -                                     | 完全禁用                  | -                                           |
| `error`                 | -                                     | 完全禁用                  | -                                           |
| `io.close`              | -                                     | 完全禁用                  | -                                           |
| `io.flush`              | -                                     | 完全禁用                  | -                                           |
| `io.input`              | -                                     | 完全禁用                  | -                                           |
| `io.lines`              | -                                     | 完全禁用                  | -                                           |
| `io.open`               | -                                     | 完全禁用                  | -                                           |
| `io.output`             | -                                     | 完全禁用                  | -                                           |
| `io.popen`              | -                                     | 完全禁用                  | -                                           |
| `io.read`               | -                                     | 完全禁用                  | -                                           |
| `io.tmpfile`            | -                                     | 完全禁用                  | -                                           |
| `io.type`               | -                                     | 完全禁用                  | -                                           |
| `io.write`              | -                                     | 完全禁用                  | -                                           |
| `load`                  | -                                     | 完全禁用                  | -                                           |
| `os.clock`              | -                                     | 完全禁用                  | -                                           |
| `os.execute`            | -                                     | 完全禁用                  | -                                           |
| `os.getenv`             | -                                     | 完全禁用                  | -                                           |
| `os.rename`             | -                                     | 完全禁用                  | -                                           |
| `os.setlocale`          | -                                     | 完全禁用                  | -                                           |
| `os.tmpname`            | -                                     | 完全禁用                  | -                                           |
| `package.loadlib`       | -                                     | 完全禁用                  | -                                           |
| `package.searchpath`    | -                                     | 完全禁用                  | -                                           |
| `string.dump`           | -                                     | 完全禁用                  | -                                           |
