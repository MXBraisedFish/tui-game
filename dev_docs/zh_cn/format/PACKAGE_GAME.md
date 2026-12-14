# 模组游戏包文件结构与配置文件规范

## 前言

本文档列出模组游戏包的目录结构与各配置文件的字段规范。

---

## 目录

### 目录与文件

| 章节           | 说明                                   | 索引                           |
| -------------- | -------------------------------------- | ------------------------------ |
| 目录结构       | 游戏包的目录结构规范                   | [目录结构](#目录结构)          |
| `package.json` | 声明模组包元信息                       | [`package.json`](#packagejson) |
| `display.json` | 声明模组包在模组列表的展示信息         | [`display.json`](#displayjson) |
| `game.json`    | 声明游戏的元信息与在游戏列表的展示信息 | [`game.json`](#gamejson)       |
| `actions.json` | 声明游戏的动作与物理按键映射表         | [`actions.json`](#actionsjson) |
| i18n 文件      | 配置 i18n 类型的语言配置表语言内容     | [i18n 文件](#i18n-文件)        |

### 附录

| 章节             | 说明                                           | 索引                                  |
| ---------------- | ---------------------------------------------- | ------------------------------------- |
| 语言配置表       | 配置文件普通文本与 i18n 国际化文本的写法与规则 | [语言配置表](#语言配置表)             |
| API 版本区间语法 | `api_version` 字段的版本区间表达与运算语法     | [API 版本区间语法](#api-版本区间语法) |

## 链接

| 说明                         | 链接                                                 |
| ---------------------------- | ---------------------------------------------------- |
| 物理按键与代码字符串对照表   | [物理按键与代码字符串对照表](./KEY.md)               |
| 国际化语言结构规范           | [国际化语言结构规范](./I18N.md)                      |
| 富文本语法                   | [富文本语法](./RICH_TEXT.md)                         |
| 脚本的生命周期循环与回调函数 | [脚本的生命周期循环与回调函数](./LIFECYCLE.md)       |
| `frame` 库 API 使用文档      | [frame](../api/frame.md)                             |

---

## 目录结构

```text
<game_package>/
├── package.json
├── display.json
├── game.json
├── actions.json
├── scripts/
└── assets/
    └── language/
        └── <语言代码>/
            └── package/
```

| 文件 / 目录                           | 是否必须 | 说明                                 |
| ------------------------------------- | -------- | ------------------------------------ |
| `package.json`                        | 必须     | 模组包元信息                         |
| `display.json`                        | 必须     | 模组列表展示信息                     |
| `game.json`                           | 必须     | 游戏运行配置与展示信息               |
| `actions.json`                        | 可选     | 游戏动作与物理按键映射表             |
| `scripts/`                            | 必须     | Lua 脚本目录                         |
| `assets/`                             | 可选     | 资源目录                             |
| `assets/language/<语言代码>/package/` | 可选     | 配置文件与最佳记录文本的专属翻译目录 |

---

## `package.json`

声明模组包元信息。

### 字段表

| 字段               | 类型            | 限定值       | 是否必填 | 默认值 | 说明                         |
| ------------------ | --------------- | ------------ | -------- | ------ | ---------------------------- |
| `package`          | string          | `"tui game"` | 否       | -      | 开发包标识                   |
| `mod_id`           | string          | -            | 是       | -      | 模组包唯一身份标识           |
| `manifest_version` | array           | -            | 是       | -      | 支持的清单校验版本数组       |
| `type`             | string          | `"game"`     | 是       | -      | 模组包类型                   |
| `version`          | string / object | -            | 是       | -      | 展示版本号（支持语言配置表） |
| `version_code`     | integer         | -            | 是       | -      | 整数版本码                   |
| `api_version`      | string          | -            | 是       | -      | API 版本兼容区间表达式       |

**树形图**

```text
package.json
├── package          (string, 可选)
├── mod_id           (string, 必填)
├── manifest_version (integer[], 必填)
├── type             (string, 必填)
├── version          (string | object, 必填)
├── version_code     (integer, 必填)
└── api_version      (string, 必填)
```

### 限定值含义

**package**

| 值           | 类型   | 说明                                       |
| ------------ | ------ | ------------------------------------------ |
| `"tui game"` | string | 声明该目录为 TUI GAME 模组包（供工具识别） |

**type**

| 值       | 类型   | 说明   |
| -------- | ------ | ------ |
| `"game"` | string | 游戏包 |

### 示例

```json
{
  "package": "tui game",
  "mod_id": "example_game",
  "manifest_version": [1],
  "type": "game",
  "version": "1.0.0",
  "version_code": 1,
  "api_version": "1.0"
}
```

### 额外说明

- `mod_id` 仅可包含英文字母、数字和 `_`。
- `version` 支持语言配置表，普通文本与 i18n 写法见[语言配置表](#语言配置表)。
- `api_version` 字段详细语法见[API 版本区间语法](#api-版本区间语法)。

---

## `display.json`

声明模组包在模组列表的展示信息。

### 字段表

| 字段           | 类型            | 限定值                          | 是否必填 | 默认值           | 说明                          |
| -------------- | --------------- | ------------------------------- | -------- | ---------------- | ----------------------------- |
| `title`        | string / object | -                               | 是       | -                | 模组标题（支持语言配置表）    |
| `description`  | string / object | -                               | 是       | -                | 模组简介（支持语言配置表）    |
| `author`       | string / object | -                               | 是       | -                | 模组作者（支持语言配置表）    |
| `icon`         | object          | -                               | 否       | 程序内置默认图标 | 模组图标资源配置              |
| `icon.type`    | string          | `"image"` \| `"text"`           | 是       | -                | 图标资源类型                  |
| `icon.path`    | string          | -                               | 是       | -                | 相对 `assets/` 的图标文件路径 |
| `icon.block`   | string          | `"half_block"` \| `"mix_block"` | 否       | `"half_block"`   | 图片像素块渲染模式            |
| `banner`       | object          | -                               | 否       | 程序内置默认横幅 | 模组横幅资源配置              |
| `banner.type`  | string          | `"image"` \| `"text"`           | 是       | -                | 横幅资源类型                  |
| `banner.path`  | string          | -                               | 是       | -                | 相对 `assets/` 的横幅文件路径 |
| `banner.block` | string          | `"half_block"` \| `"mix_block"` | 否       | `"half_block"`   | 图片像素块渲染模式            |

**树形图**

```text
display.json
├── title            (string | object, 必填)
├── description      (string | object, 必填)
├── author           (string | object, 必填)
├── icon             (object, 可选)
│   ├── type         (string, 必填)
│   ├── path         (string, 必填)
│   └── block        (string, 可选)
└── banner           (object, 可选)
    ├── type         (string, 必填)
    ├── path         (string, 必填)
    └── block        (string, 可选)
```

### 限定值含义

**icon.type / banner.type**

| 值        | 类型   | 说明           |
| --------- | ------ | -------------- |
| `"image"` | string | 图片资源       |
| `"text"`  | string | 文本字符画资源 |

**icon.block / banner.block**

| 值             | 类型   | 说明             |
| -------------- | ------ | ---------------- |
| `"half_block"` | string | 半方块渲染模式   |
| `"mix_block"`  | string | 混合方块渲染模式 |

### 示例

```json
{
  "title": {
    "type": "i18n",
    "key": "display.title",
    "callback": "Example Game"
  },
  "description": "An example terminal game.",
  "author": "Author",
  "icon": {
    "type": "image",
    "path": "ui/icon.png",
    "block": "mix_block"
  },
  "banner": {
    "type": "text",
    "path": "ui/banner.txt"
  }
}
```

### 额外说明

- 限定值 `"text"` 仅接受 `.txt` 类型文件。
- 限定值 `"image"` 仅接受 `.png`、`.jpg`、`.jpeg` 类型文件。
- `icon` 字符单元格尺寸为 $8 \times 4$，图片尺寸比例为 $1:1$。
- `banner` 字符单元格尺寸为 $60 \times 14$，图片尺寸比例为 $15:7$。
- `title`、`description`、`author` 支持语言配置表，普通文本与 i18n 写法见[语言配置表](#语言配置表)。

---

## `game.json`

声明游戏的元信息与在游戏列表的展示信息。

### 字段表

| 字段                    | 类型            | 限定值                | 是否必填 | 默认值       | 说明                                           |
| ----------------------- | --------------- | --------------------- | -------- | ------------ | ---------------------------------------------- |
| `name`                  | string / object | -                     | 是       | -            | 游戏列表展示名称（支持语言配置表）             |
| `detail`                | string / object | -                     | 是       | -            | 游戏详情介绍（支持语言配置表）                 |
| `command`               | string          | -                     | 是       | -            | 游戏快捷启动命令                               |
| `entry`                 | string          | -                     | 是       | -            | 相对 `scripts/` 的 Lua 入口脚本路径            |
| `min_width`             | integer         | -                     | 否       | `0`          | 最小游戏画面宽度                               |
| `min_height`            | integer         | -                     | 否       | `0`          | 最小游戏画面高度                               |
| `mouse`                 | boolean         | -                     | 否       | `false`      | 声明是否需要终端鼠标支持                       |
| `truecolor`             | boolean         | -                     | 否       | `false`      | 声明是否需要 24 位真彩色终端支持               |
| `target_fps`            | integer         | `30` \| `60` \| `120` | 否       | 玩家设置帧率 | 目标渲染帧率上限                               |
| `language`              | array           | -                     | 是       | -            | 支持的语言代码                                 |
| `save_game`             | boolean         | -                     | 否       | `false`      | 声明是否启用全局游戏进度存档（继续游玩）功能   |
| `best_score`            | object          | -                     | 否       | -            | 最佳记录展示配置                               |
| `best_score.enable`     | boolean         | -                     | 是       | -            | 是否启用最佳记录功能                           |
| `best_score.empty_text` | string / object | -                     | 否       | `""`         | 暂无最佳记录时展示的占位文本（支持语言配置表） |

**树形图**

```text
game.json
├── name             (string | object, 必填)
├── detail           (string | object, 必填)
├── command          (string, 必填)
├── entry            (string, 必填)
├── min_width        (integer, 可选)
├── min_height       (integer, 可选)
├── mouse            (boolean, 可选)
├── truecolor        (boolean, 可选)
├── target_fps       (integer, 可选)
├── language         (string[], 必填)
├── save_game        (boolean, 可选)
└── best_score       (object, 可选)
    ├── enable       (boolean, 必填)
    └── empty_text   (string | object, 可选)
```

### 限定值含义

**target_fps**

| 值    | 类型    | 说明                 |
| ----- | ------- | -------------------- |
| `30`  | integer | 目标帧率上限 30 FPS  |
| `60`  | integer | 目标帧率上限 60 FPS  |
| `120` | integer | 目标帧率上限 120 FPS |

### 示例

```json
{
  "name": {
    "type": "i18n",
    "key": "game.name",
    "callback": "Example Game"
  },
  "detail": "f%An example <fg:bright_green>terminal</fg> game.",
  "command": "example_game",
  "entry": "main",
  "min_width": 60,
  "min_height": 20,
  "mouse": false,
  "truecolor": false,
  "target_fps": 60,
  "language": ["en_us", "zh_cn"],
  "save_game": false,
  "best_score": {
    "enable": true,
    "empty_text": {
      "type": "i18n",
      "key": "game.empty_text",
      "callback": "No best score"
    }
  }
}
```

### 额外说明

- `min_width` 和 `min_height` 填写 `0` 时表示不限制。
- `language` 数组填写对应语言的语言代码，可为空数组。
- `target_fps` 为期望帧率，实际运行帧率为 $min(target\_fps, 玩家设置帧率, 终端可达帧率)$；运行期间可通过 `frame` 库动态调整，见文档⌊[frame](../api/frame.md)⌉。
- `mouse` 和 `truecolor` 仅起开关界面提示作用。
- `name`、`detail`、`best_score.empty_text` 支持语言配置表，普通文本与 i18n 写法见[语言配置表](#语言配置表)。

---

## `actions.json`

声明游戏的动作与物理按键映射表。

### 字段表

| 字段                      | 类型            | 限定值 | 是否必填 | 默认值  | 说明                           |
| ------------------------- | --------------- | ------ | -------- | ------- | ------------------------------ |
| `<action_id>`             | object          | -      | 否       | -       | 动作注册名                     |
| `<action_id>.description` | string / object | -      | 是       | -       | 动作用途说明（支持语言配置表） |
| `<action_id>.keys`        | array           | -      | 是       | -       | 物理按键绑定列表               |
| `<action_id>.lock`        | boolean         | -      | 否       | `false` | 是否锁定该动作禁止玩家改键     |
| `<action_id>.priority`    | integer         | -      | 否       | `0`     | 命中优先级                     |

**树形图**

```text
actions.json
└── <action_id>          (object, 可选)
    ├── description      (string | object, 必填)
    ├── keys             (string[][], 必填)
    ├── lock             (boolean, 可选)
    └── priority         (integer, 可选)
```

### 示例

```json
{
  "move_up": {
    "description": {
      "type": "i18n",
      "key": "actions.move_up",
      "callback": "Move Up"
    },
    "keys": [["w"], ["up"]],
    "lock": false,
    "priority": 10
  },
  "unbound": {
    "description": "Unbound Action",
    "keys": []
  }
}
```

### 额外说明

- 文件顶层为 `{}` 对象结构。
- `<action_id>` 可在对象结构中注册多个。
- `<action_id>.keys` 为二维数组，最大数据量 $2 \times 2$，可为空数组，按键代码字符串见文档⌊[物理按键与代码字符串对照表](./KEY.md)⌉。
- `<action_id>.priority` 决定了动作触发后的事件发送顺序，所有命中的动作均会发送事件，不填写时程序按照默认顺序处理优先级。
- `<action_id>.description` 支持语言配置表，普通文本与 i18n 写法见[语言配置表](#语言配置表)。

---

## i18n 文件

### 目录结构

```text
<game_package>/
└── assets/
    └── language/
        └── <语言代码>/
            └── package/
                ├── best_string.json
                ├── actions.json
                ├── display.json
                └── game.json
```

| 文件                 | 说明           |
| ------------------ | ------------ |
| `best_string.json` | 应用于最佳记录展示    |
| `display.json`     | 模组列表展示信息     |
| `game.json`        | 游戏运行配置与展示信息  |
| `actions.json`     | 游戏动作与物理按键映射表 |

---

## 附录

### 语言配置表

标记为可填写该内容的字段同时支持直接填写文本或 i18n 国际化文本。

#### `text`

> 直接填写文本等价于该对象表写法。

| 字段   | 类型   | 限定值   | 是否必填 | 说明     |
| ------ | ------ | -------- | -------- | -------- |
| `type` | string | `"text"` | 是       | 文本类型 |
| `text` | string | -        | 是       | 文本内容 |

```json
{
  "type": "text",
  "text": "Example Game"
}
```

#### `i18n`

| 字段       | 类型   | 限定值   | 是否必填 | 说明      |
| ---------- | ------ | -------- | -------- | --------- |
| `type`     | string | `"i18n"` | 是       | i18n 类型 |
| `key`      | string | -        | 是       | 翻译键名  |
| `callback` | string | -        | 是       | 回退文本  |

```json
{
  "type": "i18n",
  "key": "display.title",
  "callback": "Example Game"
}
```

**翻译文件映射与查找规则**

- 每个配置文件固定读取 `assets/language/<语言代码>/package/` 下与其同名的 JSON 文件。
- 查找优先级依次为：**当前界面语言** → **回退语言 `en_us`** → **`callback` 回退文本**。

**游戏包支持语言配置表的字段总览**

| 配置文件       | 支持字段                                  | 对应翻译文件                                      |
| -------------- | ----------------------------------------- | ------------------------------------------------- |
| `package.json` | `version`                                 | `assets/language/<语言代码>/package/package.json` |
| `display.json` | `title`、`description`、`author`          | `assets/language/<语言代码>/package/display.json` |
| `game.json`    | `name`、`detail`、`best_score.empty_text` | `assets/language/<语言代码>/package/game.json`    |
| `actions.json` | `<action_id>.description`                 | `assets/language/<语言代码>/package/actions.json` |

### API 版本区间语法

`package.json` 中的 `api_version` 用于声明模组包兼容的 API 版本范围。

#### 版本字面量与通配符

| 格式          | 说明       | 示例         |
| ------------- | ---------- | ------------ |
| `major.minor` | API 版本号 | `1.0`、`2.8` |
| `*`           | 通配符     | `*.*`、`2.*` |

#### 比较运算符

| 运算符   | 含义             | 说明                           | 示例             |
| -------- | ---------------- | ------------------------------ | ---------------- |
| 无 / `=` | 精确匹配         | 匹配指定版本（支持通配符）     | `1.0`、`=1.*`    |
| `!=`     | 不等于           | 排除指定版本（支持通配符）     | `!=1.0`、`!=2.*` |
| `>`      | 大于             | 严格高于指定版本               | `>1.0`           |
| `>=`     | 大于等于         | 高于或等于指定版本             | `>=1.0`          |
| `<`      | 小于             | 严格低于指定版本               | `<2.0`           |
| `<=`     | 小于等于         | 低于或等于指定版本             | `<=1.5`          |
| `^`      | 同主版本向上兼容 | 主版本相同且次版本不小于给定值 | `^1.0`           |
| `~`      | 同主版本向下兼容 | 主版本相同且次版本不大于给定值 | `~1.2`           |

> 书写格式：<运算符><版本号>。

#### 逻辑运算与分组

| 运算符 | 含义   | 说明                 | 示例           |
| ------ | ------ | -------------------- | -------------- |
| 空格   | 逻辑与 | 两侧条件需同时满足   | `1.0 2.0`      |
| `\|\|` | 逻辑或 | 两侧条件满足其一即可 | `1.0 \|\| 2.0` |
| `()`   | 分组   | 改变分组优先级       | `(~2.2 ^2.5)`  |

#### 合法与非法示例

| 表达式                   | 是否合法 | 说明                               |
| ------------------------ | -------- | ---------------------------------- |
| `1.0`                    | 合法     | 仅匹配 `1.0`                       |
| `>=1.0 <2.0`             | 合法     | 匹配 $[1.0, 2.0)$ 区间内的任意版本 |
| `^1.0 \|\| >=2.0 <2.5`   | 合法     | 等价于 `(^1.0 \|\| >=2.0) <2.5`    |
| `^1.0 \|\| (>=2.0 <2.5)` | 合法     | 匹配 `^1.0` 或 $[2.0, 2.5)$ 区间   |
| `1.* !=1.2`              | 合法     | 匹配除 `1.2` 外的全部 `1.x` 版本   |
| `>= 1.0`                 | 非法     | 运算符与版本号之间不能有空格       |
| `1.0.0` / `1`            | 非法     | 必须为 `major.minor` 两段格式      |
| `>1.*` / `^1.*`          | 非法     | 通配符仅支持无运算符、`=` 或 `!=`  |
| `==1.0` / `1.0 \| 2.0`   | 非法     | 无效运算符                         |
