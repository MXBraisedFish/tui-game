# TUI GAME 开发文档首页

## 前言

TUI GAME 支持开发者使用 Lua 制作游戏与屏保模组包。本文档汇总了全部官方教程、结构规范与 API 速查文档，无论是否接触过 Lua 或终端游戏开发，均可按需查阅。

---

## 目录

| 章节           | 说明                           | 索引                        |
| -------------- | ------------------------------ | --------------------------- |
| Lua 基础       | 面向新手的 Lua 语言快速入门    | [Lua 基础](#lua-基础)       |
| 辅助插件       | 编辑器开发辅助插件             | [辅助插件](#辅助插件)       |
| 游戏开发教程   | 由浅入深的游戏实战开发教程     | [游戏开发教程](#游戏开发教程) |
| 屏保开发教程   | 由浅入深的屏保实战开发教程     | [屏保开发教程](#屏保开发教程) |
| 独立教程       | 专题与各 API 库的使用教程      | [独立教程](#独立教程)       |
| 安全限制       | 沙箱环境与各接口安全限额说明   | [安全限制](#安全限制)       |
| 规范文档       | 包结构、事件、语法与参数规范   | [规范文档](#规范文档)       |
| API 文档       | 全部内置库与原版重定向速查     | [API 文档](#api-文档)       |
| 玩家使用文档   | 面向普通玩家的配置说明         | [玩家使用文档](#玩家使用文档) |

---

## Lua 基础

如果你还没有学过 Lua 语言，可以从这里快速入门。Lua 轻量简洁，约半小时即可上手。

| 链接                                                            | 说明                     |
| --------------------------------------------------------------- | ------------------------ |
| [前言与 Lua 简介](./education/LUA/0_preface.md)                 | 教程说明与官方文档入口   |
| [Lua 基本数据类型](./education/LUA/1_base_data_type.md)         | 常见数据类型与变量定义   |
| [Lua 运算符](./education/LUA/2_operator.md)                     | 算术、关系、逻辑与位运算 |
| [Lua 控制语句](./education/LUA/3_control_statement.md)          | 分支与循环语句           |
| [Lua 函数](./education/LUA/4_function.md)                       | 函数定义、多返回值与闭包 |
| [Lua 关键字](./education/LUA/5_keyword.md)                      | 关键字速查与注意事项     |
| [Lua 模块](./education/LUA/6_module.md)                         | 模块划分与复用           |
| [Lua 元表与伪面向对象](./education/LUA/7_metatable.md)          | 元表原理与伪面向对象（进阶可选） |
| [Lua 好习惯建议](./education/LUA/8_good_habits.md)              | 日常编码建议             |

---

## 辅助插件

TUI GAME 提供了一些主流代码编辑器的辅助插件，可帮助开发者更高效地编写模组脚本。

| 链接 | 说明 |
| ---- | ---- |
| -    | 待补充 |

---

## 游戏开发教程

这部分文档将通过三个游戏实例带你入门游戏开发，并循序渐进掌握更多进阶操作。

| 链接 | 说明 |
| ---- | ---- |
| -    | 待补充 |

---

## 屏保开发教程

这部分文档将通过两个屏保实例带你入门屏保开发，并了解屏保与游戏脚本的差异。

| 链接 | 说明 |
| ---- | ---- |
| -    | 待补充 |

---

## 独立教程

专题教程与全部 37 个内置 API 库的独立上手指南，可按需查阅。

### 专题教程

| 链接                              | 说明                     |
| --------------------------------- | ------------------------ |
| [国际化语言](./education/I18N.md) | 国际化语言配置与使用入门 |

### API 库使用教程

| 链接                                                              | 说明                                           |
| ----------------------------------------------------------------- | ---------------------------------------------- |
| [`lifecycle` 库使用教程](./education/API/lifecycle.md)            | 生命周期回调职责、最小脚本与逻辑/渲染分离      |
| [`align` 库使用教程](./education/API/align.md)                    | 画布与图层切片的对齐排版计算                   |
| [`animation` 库使用教程](./education/API/animation.md)            | 插值轨道引擎原理、内置缓动曲线与多参数轨道     |
| [`base` 库使用教程](./education/API/base.md)                      | 遍历、类型转换、元表与原始操作                 |
| [`char` 库使用教程](./education/API/char.md)                      | 边框样式常量与 ASCII 字符集                    |
| [`color` 库使用教程](./education/API/color.md)                    | 基础色、真彩色与透明背景用法                   |
| [`date` 库使用教程](./education/API/date.md)                      | 实时时钟、时间戳互转与跨时区计算               |
| [`debug` 库使用教程](./education/API/debug.md)                    | 调试模式、分级日志、断言、受保护调用与耗时监控 |
| [`draw` 库使用教程](./education/API/draw.md)                      | 文本、矩形、边框绘制与富文本用法               |
| [`effect` 库使用教程](./education/API/effect.md)                  | 字符着色器作用域、批处理机制与后期特效         |
| [`encoding` 库使用教程](./education/API/encoding.md)              | Base64、Hex 与 URL 编解码                      |
| [`events` 库使用教程](./education/API/events.md)                  | 失焦防卡键控制与调试期动作队列管理             |
| [`file` 库使用教程](./education/API/file.md)                      | 异步文件读写、目录操作与统一错误处理           |
| [`frame` 库使用教程](./education/API/frame.md)                    | 渲染帧率上限控制、动态切帧与实测 FPS 监控      |
| [`game` 库使用教程](./education/API/game.md)                      | 退出游戏、触发续玩存档与最佳记录保存           |
| [`i18n` 库使用教程](./education/API/i18n.md)                      | 异步多语言加载、查询与热重载                   |
| [`image` 库使用教程](./education/API/image.md)                    | 图片转终端方块字符画、裁剪与异步加载           |
| [`ime` 库使用教程](./education/API/ime.md)                        | 输入法锁定、自由文字输入与只写剪贴板           |
| [`keyboard` 库使用教程](./education/API/keyboard.md)              | 语义动作事件与原始物理按键事件切换             |
| [`loader` 库使用教程](./education/API/loader.md)                  | 模块拆分与 `require`/`dofile`/`loadfile`       |
| [`math` 库使用教程](./education/API/math.md)                      | 网格取整、边界限制、角度运动与误差比较         |
| [`measurement` 库使用教程](./education/API/measurement.md)        | 宽字符与富文本显示宽高测量                     |
| [`mouse` 库使用教程](./education/API/mouse.md)                    | 原生鼠标事件、坐标区分与按需开关               |
| [`random` 库使用教程](./education/API/random.md)                  | 随机抽取与可复现带种子生成器                   |
| [`serialization` 库使用教程](./education/API/serialization.md)    | JSON/TOML/YAML/CSV/XML/INI 与二进制打包        |
| [`slice` 库使用教程](./education/API/slice.md)                    | 画布与图层切片原理、层级叠加与事件穿透         |
| [`string` 库使用教程](./education/API/string.md)                  | 按字符文本处理、模式/正则匹配与富文本剥离      |
| [`table` 库使用教程](./education/API/table.md)                    | 列表增删排序、深拷贝、美化打印与稀疏表压实     |
| [`timer` 库使用教程](./education/API/timer.md)                    | 单次与循环计时器及暂停/恢复控制                |
| [`utf8` 库使用教程](./education/API/utf8.md)                      | Unicode 字符统计、码点互转与遍历               |
| [`widget.hitbox` 库使用教程](./education/API/widget/hitbox.md)    | 组件构成层级与鼠标响应区域、按钮、拖拽         |
| [`widget.input` 库使用教程](./education/API/widget/input.md)      | 单行/多行输入框与焦点接管机制                  |
| [`widget.link` 库使用教程](./education/API/widget/link.md)        | 网页与包内安全超链接组件                       |
| [`widget.markdown` 库使用教程](./education/API/widget/markdown.md) | 自带滚动与链接的 Markdown 阅读组件            |
| [`widget.progressbar` 库使用教程](./education/API/widget/progressbar.md) | 单行进度条与预览段效果                   |
| [`widget.scrollbox` 库使用教程](./education/API/widget/scrollbox.md) | 滚动框图层切片容器与子组件嵌套               |
| [`widget.table` 库使用教程](./education/API/widget/table.md)      | 自动排版表格、精细对齐与超宽滚动               |

---

## 安全限制

为保护玩家终端与设备安全，TUI GAME 对运行时与部分 API 施加了限制。进行进阶开发前可在此查阅。

| 链接                                            | 说明                     |
| ----------------------------------------------- | ------------------------ |
| [模组脚本开发安全限制](./format/SAFE.md)        | 沙箱与接口安全限制总览   |

---

## 规范文档

这些文档用于查询模组包配置、生命周期、事件协议及各类参数与语法规范。

| 链接                                                                      | 说明                               |
| ------------------------------------------------------------------------- | ---------------------------------- |
| [模组游戏包文件结构与配置文件规范](./format/PACKAGE_GAME.md)              | 游戏包目录与清单文件规范           |
| [模组屏保包文件结构与配置文件规范](./format/PACKAGE_SCREENSAVER.md)       | 屏保包目录与清单文件规范           |
| [脚本的生命周期循环与回调函数](./format/LIFECYCLE.md)                     | 生命周期流程与回调参数说明         |
| [事件协议规范](./format/EVENT.md)                                         | 各类事件结构与触发条件             |
| [物理按键与代码字符串对照表](./format/KEY.md)                             | 按键代码与展示名称对照             |
| [富文本语法](./format/RICH_TEXT.md)                                       | 富文本样式标签与替换标签规范       |
| [国际化语言结构规范](./format/I18N.md)                                    | 语言资源目录与 JSON 文件格式       |
| [插值轨道引擎参数规范](./format/ANIMATION.md)                             | `animation` 库复杂参数与返回值结构 |
| [字符着色器参数规范](./format/EFFECT.md)                                  | `effect` 库着色器与字符格表结构    |
| [表格组件参数规范](./format/WIDGET_TABLE.md)                              | `widget.table` 库配置参数结构      |
| [多格式序列化与反序列化规范](./format/SERIALIZATION_FORMATS.md)           | JSON/TOML/YAML/CSV/XML/INI/二进制  |
| [Lua 二进制格式字符串的语法规范](./format/BINARY_FORMAT_STRING.md)        | 二进制打包与解包格式串语法         |
| [Lua 模式与正则表达式语法规范](./format/REGEX.md)                         | Lua 模式与正则匹配语法             |
| [Lua 元方法使用规范](./format/METAMETHOD.md)                              | 常用元方法速查                     |
| [Lua 原生方法与常量重定向速查表](./format/OVERRIDE.md)                    | Lua 原生库、常量与方法重定向对照   |

---

## API 文档

查阅所有内置库的方法、常量签名与示例。

| 链接                                                        | 说明                             |
| ----------------------------------------------------------- | -------------------------------- |
| [API 文档](./API.md)                                        | 全部已实现 API 子库总索引        |
| [Lua 原生方法与常量重定向速查表](./format/OVERRIDE.md)      | Lua 原生方法与常量重定向速查     |

---

## 玩家使用文档

以下文档面向普通玩家，不涉及脚本开发内容。

| 链接                                                | 说明                 |
| --------------------------------------------------- | -------------------- |
| [外部依赖配置](./education/NO_DEV/SYSTEM.md)        | 配置系统外部依赖     |
| [自定义语言配置](./education/NO_DEV/LANGUAGE.md)    | 添加自定义界面语言   |
