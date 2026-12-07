# Lua 兼容性与当前注册面

更新时间：2026-10-27。本文说明脚本能使用哪些接口，以及与标准 Lua 调用方式的区别。

## 环境边界

脚本只能调用本页列出的接口。`io`、`os`、`package`、原生 `debug` 不开放；项目提供的 `debug` 用于输出信息、断言和受保护调用。

### 基础接口

下表列出当前可用的基础接口。所有公开 API 的选填参数统一放在末尾严格选项表中，变参作为业务数据依次传递；`math`、`string`、`utf8` 的项目接口以各自文档为准，不保证与同名标准函数有相同的签名和结果。

| 位置 | 当前安装项 |
|---|---|
| 全局及 `base` | `ipairs`, `pairs`, `next`, `select`, `rawequal`, `rawget`, `rawset`, `rawlen`, `tonumber`, `tostring`, `type`, `setmetatable`, `getmetatable` |
| `math` | 函数：`abs`, `ceil`, `floor`, `round`, `round_to`, `fmod`, `pow`, `exp`, `log`, `lg`, `ln`, `sqrt`, `ldexp`, `frexp`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `deg`, `rad`, `normalize_angle`, `max`, `min`, `modf`, `tointeger`, `type`, `ult`, `approx_equal`, `ratio`, `factorial`, `combination`；常量：`PI`, `E`, `POSITIVE_INFINITE`, `INFINITE`, `NEGATIVE_INFINITE`, `DEG`, `RAD`, `MAX_INTEGER`, `MIN_INTEGER` |
| `table` | Lua 5.4 表操作：`concat`, `insert`, `move`, `pack`, `remove`, `sort`, `unpack`（选填参数使用末尾严格选项表，并保留操作上限）；项目扩展：`count`, `count_array`, `count_hash`, `compact`, `deepcopy`, `pretty` |
| `string` | 常量 `AUTO`, `PLAIN_TEXT`, `RICH_TEXT`；函数 `lower`, `upper`, `reverse`, `regex_escape`, `split`, `sub`, `rep`, `find`, `match`, `gmatch`, `gsub`, `regex_find`, `regex_match`, `regex_gmatch`, `regex_gsub`, `regex_test`, `regex_split`, `format`, `rich_text_to_plain_text` |
| `utf8` | `len`, `byte_len`, `is_ascii`, `codepoint_to_char`, `ascii_to_char`, `char_to_codepoint`, `char_to_ascii`, `char_byte_position`, `codepoints`, `next` |

更多调用示例见⌊[API 总览](API.md)⌉。

### 项目扩展

下表列出项目扩展。部分方法名与标准 Lua 相同，仍需使用项目文档中的参数与返回值。

| 命名空间 | 当前注册项 |
|---|---|
| `math` | `round`, `round_to`, `pow`, `lg`, `ln`, `ldexp`, `frexp`, `atan2`, `normalize_angle`, `approx_equal`, `ratio`, `factorial`, `combination`, `PI`, `E`, `POSITIVE_INFINITE`, `INFINITE`, `NEGATIVE_INFINITE`, `DEG`, `RAD` |
| `table` | `count`, `count_array`, `count_hash`, `compact`, `deepcopy`, `pretty` |
| `string` | 常量 `AUTO`, `PLAIN_TEXT`, `RICH_TEXT`；`split`, `regex_escape`, `regex_find`, `regex_match`, `regex_gmatch`, `regex_gsub`, `regex_test`, `regex_split`, `rich_text_to_plain_text` |
| `utf8` | `byte_len`, `is_ascii`, `codepoint_to_char`, `ascii_to_char`, `char_to_codepoint`, `char_to_ascii`, `char_byte_position`, `codepoints` |
| `color` | `BLACK`, `RED`, `GREEN`, `YELLOW`, `BLUE`, `MAGENTA`, `CYAN`, `GRAY`, `GREY`, `BRIGHT_GRAY`, `BRIGHT_GREY`, `BRIGHT_RED`, `BRIGHT_GREEN`, `BRIGHT_YELLOW`, `BRIGHT_BLUE`, `BRIGHT_MAGENTA`, `BRIGHT_CYAN`, `WHITE`, `NONE`, `TRANSPARENT`, `rgb`, `hex` |
| `char` | `LINE`, `BOLD_LINE`, `DOUBLE_LINE`, `ROUNDED_LINE`, `ASCII_NUMBER`, `ASCII_LOWERCASE`, `ASCII_UPPERCASE`, `ASCII_LETTER`, `ASCII_CHARACTER`, `ASCII` |
| `align` | 常量 `AUTO`, `LEFT`, `HORIZONTAL_CENTER`, `RIGHT`, `TOP`, `VERTICAL_CENTER`, `BOTTOM`, `CENTER`；函数 `resolve_x`, `resolve_y`, `resolve_rect` |
| `measurement` | `get_text_size`, `get_text_width`, `get_text_height` |
| `random` | 常量 `INT`, `FLOAT`；函数 `randint`, `randfloat`, `create`, `delete`, `clear`, `list`, `count`, `generate`, `set`, `exists`, `get_info` |
| `keyboard` | `enable_action_event`、`disable_action_event`、`enable_key_event`、`disable_key_event`；游戏 action 默认开启、key 默认关闭，开关独立；仅游戏脚本可用；详见 [keyboard](api/keyboard.md) |
| `mouse` | `enable_mouse_event`、`disable_mouse_event`；原生鼠标事件默认开启，与 `hitbox` 独立；仅游戏脚本可用。详见 [mouse](api/mouse.md) |
| `ime` | `lock`、`unlock`、`enable_input_event`、`disable_input_event`、`write_clipboard`；文字事件默认不接收；unlock 的 restore_ime 选项默认为 true；仅游戏脚本可用；详见 [ime](api/ime.md) |
| `timer` | `create`, `list`, `count`, `delete`, `clear`, `exists`, `set`, `get_info`, `start`, `pause`, `reset`, `restart` |
| `slice` | `create`, `delete`, `clear`, `set`, `draw`, `exists`, `get_info`, `list`, `count` |
| `serialization` | 常量 `NULL`；`json_encode/decode`, `csv_encode/decode`, `yaml_encode/decode`, `toml_encode/decode`, `ini_encode/decode`, `xml_encode/decode`, `binary_pack`, `binary_unpack`, `binary_packsize` |
| `encoding` | `base64_encode`, `base64_decode`, `url_encode`, `url_decode`, `hex_encode`, `hex_decode` |
| `draw` | `text`, `fill_rect`, `stroke_rect`, `erase_rect`, `render` |
| `date` | 常量 `LOCAL`、`UTC`、`UTC_MINUS_1`～`UTC_MINUS_12`、`UTC_PLUS_1`～`UTC_PLUS_14`、`TIMESTAMP`、`DATE`；方法 `now`、`date_to_timestamp`、`timestamp_to_date`、`timestamp_diff`，必填参数按顺序传入，选填参数使用末尾严格选项表；详见 [date](api/date.md) |
| `debug` | `VERSION`, `TRACE`, `DEBUG`, `INFO`, `WARN`, `ERROR`, `FATAL`, `print`, `info`, `warn`, `error`, `assert`, `pcall`, `xpcall` |
| `game` | `exit_game`, `save_game`, `save_best` |
| `i18n` | `create`, `get_value`, `get_language_code`, `reload` |
| `image` | `load` |
| `widget.link` | `create`、`delete`、`clear`、`list`、`count`、`draw`、`click`、`set`、`get_info`、`exists`；详见 [link](api/widget/link.md) |
| `widget.input` | 常量 `SINGLELINE`、`MULTILINE`、`BLOCK`、`UNDERLINE`、`LINE`；方法 `create`、`delete`、`clear`、`list`、`count`、`draw`、`focus`、`blur`、`set`、`get_info`、`exists`；详见 [input](api/widget/input.md) |
| `widget.hitbox` | `create`、`delete`、`clear`、`list`、`count`、`draw`、`set`、`get_info`、`exists`；详见 [hitbox](api/widget/hitbox.md) |
| `events` | `skip_actions`, `clear_actions` |
| `loader` | `require`, `dofile`, `loadfile` |
| `file` | `read`, `write`, `create_dir`, `exists`, `remove`, `list_dir`；另有编码与换行常量，详见 `api/file.md` |

各库的参数、返回值和使用限制见⌊[API 总览](API.md)⌉。

### 尚未开放

`image.load` 已开放，通过请求编号关联异步结果。`widget.hitbox` 已开放，提供 `create`、`delete`、`clear`、`list`、`count`、`draw`、`set`、`get_info`、`exists`，事件类型为 `hitbox`。命中区域只在本帧调用 `draw` 后生效；`slice_id` 指定绘制目标，默认 `"base"`。事件 `x/y` 为目标切片坐标，`relative_x/relative_y` 为相对于 hitbox 原始左上角的坐标，`dx/dy` 仍为拖动位移。切片 `create/set` 的 `event_passthrough` 默认 `false`，控制没有本层控件命中时是否允许穿透到下层；屏保可管理和提交对象，但沿用屏保不接收交互事件的规则。`widget.input` 已开放，事件类型为 `widget_input`，与原始终端文字的 `input` 事件按类型区分；聚焦输入框暂停普通游戏按键及原始文字投递。`widget.link` 已开放，使用 `link` 点击事件，支持包内 assets 文件/目录与 http/https 网页的系统默认应用打开及可选复制；失败静默。`widget.input.create` 的 `mouse` 默认 `true`。`audio`、`animation`、`http`、`effect` 及其他 `widget` 子库未由当前 `install` 注册。存在相应服务、事件类型或文档页不等于 Lua 脚本可以调用。

## 调用差异

- `timer` 使用秒作为计时单位；必填参数按顺序传入，选填参数放在末尾严格表里，例如 `timer.create(1, {loop = true})`。参数与状态的查询、修改只提供 `get_info` 和 `set`。

- `date` 必填参数按顺序传入，选填参数用末尾严格表显式填写，例如 `date.timestamp_to_date(0, {timezone = date.UTC})`。时间戳单位为毫秒，时区默认本机时区；时区和返回格式使用该库常量。

- 使用 Lua 5.4，不把 Lua 5.5 新增能力视为已提供。
- `base` 方法也能直接使用全局名称，例如 `pairs(t)`。`debug.pcall` 和 `debug.xpcall` 使用变参；全局 `pcall`、`xpcall`、`assert`、`print` 不开放。
- 所有选填参数使用末尾严格选项表，例如 `next(t, {key = previous_key})`、`tonumber("ff", {base = 16})`、`table.concat(t, {sep = ","})`；旧的位置选填参数写法不再接受。
- `table.insert(target, value, {position = 2})` 先传入要插入的值；`pairs`、`ipairs` 的内部迭代协议保持不变，遍历表使用 `pairs(t)`。
- `select`、`table.pack`、格式化与受保护调用的变参属于业务数据，仍依次传入，表和 nil 原样保留。
- `string.find` 返回起点、终点、捕获表；`string.match` 和 `string.gmatch` 返回捕获表。字符位置按 Unicode 字符计数，不能直接套用标准 Lua 的字节位置和捕获多返回值写法。
- `math.max/min` 接收一个数值数组，`math.log` 要求显式给出底数，`math.fmod` 只接受整数。其余限制查看各方法说明。
- `utf8` 仅提供上表列出的名字，没有 `utf8.codepoint`、`utf8.byte_position` 或 `utf8.position` 别名。
- 使用 `string.sub(text, start, options)` 等库函数；不支持借助字符串冒号方法调用原生接口。
- 相关多个结果按顺序返回；捕获列表、解码对象和配置列表等数据本身仍为表。查看⌊[Lua API 调用约定](LUA_API_MIGRATION.md)⌉。

按键兼容性：动作允许共享绑定，宿主层优先，各层 priority 降序、实际命中组合键优先、注册顺序优先。held 改为 pressed 后下一宿主帧只发送一次，持续移动请保存状态并在 Update 中处理。失焦、覆盖屏和拒收补发已交付输入的 released；event 队列控制不影响 key 或收尾释放。schema 2 和已有改键存档保持有效。
