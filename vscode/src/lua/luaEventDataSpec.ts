/**
 * Complete `event.data` schemas for all 17 event types documented in `dev_docs/zh_cn/format/EVENT.md`.
 */

export interface EventFieldEnumValue {
  readonly value: string | number;
  readonly description: string;
  /** False when this enum value cannot occur in a `screensaver` session (defaults to true). */
  readonly screensaverSupported?: boolean;
}

export interface EventDataFieldSpec {
  readonly name: string;
  readonly type: string;
  readonly description: string;
  readonly enumValues?: readonly EventFieldEnumValue[];
  readonly dynamicKind?: "actionId" | "keyCode";
}

export interface EventTypeSchema {
  readonly type: string;
  readonly summary: string;
  /** Whether a `screensaver` session can receive this event per `format/EVENT.md` (`接收会话`). */
  readonly screensaverSupported: boolean;
  readonly fields: readonly EventDataFieldSpec[];
}

const BUTTON_ENUMS: readonly EventFieldEnumValue[] = [
  { value: "left", description: "鼠标左键" },
  { value: "middle", description: "鼠标中键" },
  { value: "right", description: "鼠标右键" },
];

const SCROLL_ENUMS: readonly EventFieldEnumValue[] = [
  { value: "up", description: "向上滚动" },
  { value: "down", description: "向下滚动" },
  { value: "left", description: "向左滚动" },
  { value: "right", description: "向右滚动" },
];

const KEY_STATE_ENUMS: readonly EventFieldEnumValue[] = [
  { value: "pressed", description: "首次按下" },
  { value: "held", description: "按住持续触发" },
  { value: "released", description: "按键松开" },
];

export const EVENT_TYPE_SCHEMAS: Readonly<Record<string, EventTypeSchema>> = {
  error: {
    type: "error",
    summary: "异步任务失败事件（文件 / 图片 / 国际化异步调用出错时触发）。",
    screensaverSupported: true,
    fields: [
      {
        name: "code",
        type: "integer",
        description: "错误码（类 HTTP 语义状态码）",
        enumValues: [
          { value: 403, description: "禁止访问 / 权限或沙箱校验失败" },
          { value: 404, description: "目标文件、目录或资源不存在" },
          { value: 408, description: "任务执行超时" },
          { value: 409, description: "状态冲突" },
          { value: 413, description: "内容体积超过限制" },
          { value: 415, description: "不支持的文件格式或编码" },
          { value: 422, description: "参数或数据内容语义不合法" },
          { value: 429, description: "并发或频率超过上限" },
          { value: 499, description: "任务被取消" },
          { value: 500, description: "内部错误" },
          { value: 503, description: "服务暂不可用" },
        ],
      },
      {
        name: "type",
        type: '"file" | "image" | "i18n"',
        description: "触发错误的异步子系统类型",
        enumValues: [
          { value: "file", description: "文件异步操作错误" },
          { value: "image", description: "图片加载转换错误" },
          { value: "i18n", description: "国际化加载/重载错误" },
        ],
      },
      { name: "id", type: "string", description: "关联的异步请求 ID（request_id）" },
      { name: "message", type: "string", description: "错误详情说明" },
    ],
  },

  action: {
    type: "action",
    summary: "游戏动作触发事件（对应 `actions.json` 中定义的动作）。",
    screensaverSupported: false,
    fields: [
      {
        name: "action",
        type: "string",
        description: "触发的动作 ID（定义于 `actions.json`）",
        dynamicKind: "actionId",
      },
      {
        name: "state",
        type: '"pressed" | "held" | "released"',
        description: "动作触发状态",
        enumValues: KEY_STATE_ENUMS,
      },
    ],
  },

  key: {
    type: "key",
    summary: "物理按键触发事件。",
    screensaverSupported: false,
    fields: [
      {
        name: "key",
        type: "string",
        description: "物理按键键码（遵循 `KEY.md` 规范）",
        dynamicKind: "keyCode",
      },
      {
        name: "state",
        type: '"pressed" | "held" | "released"',
        description: "按键触发状态",
        enumValues: KEY_STATE_ENUMS,
      },
    ],
  },

  input: {
    type: "input",
    summary: "文本输入事件（来自终端字符输入或 IME 确认提交）。",
    screensaverSupported: false,
    fields: [{ name: "text", type: "string", description: "输入的 UTF-8 文本内容" }],
  },

  mouse: {
    type: "mouse",
    summary: "鼠标交互事件。",
    screensaverSupported: false,
    fields: [
      {
        name: "kind",
        type: '"pressed" | "released" | "moved" | "dragged" | "held" | "scrolled"',
        description: "鼠标事件子类型",
        enumValues: [
          { value: "pressed", description: "鼠标按键按下" },
          { value: "released", description: "鼠标按键松开" },
          { value: "moved", description: "鼠标指针移动" },
          { value: "dragged", description: "按住按键拖动" },
          { value: "held", description: "按住按键持续触发" },
          { value: "scrolled", description: "鼠标滚轮滚动" },
        ],
      },
      {
        name: "button",
        type: '"left" | "middle" | "right" | nil',
        description: "触发事件的鼠标按键（移动或滚轮事件可能为 `nil`）",
        enumValues: BUTTON_ENUMS,
      },
      {
        name: "scroll",
        type: '"up" | "down" | "left" | "right" | nil',
        description: "滚轮滚动方向（仅 `kind == \"scrolled\"` 时存在）",
        enumValues: SCROLL_ENUMS,
      },
      { name: "x", type: "integer", description: "鼠标在画布上的绝对 X 坐标（单元格）" },
      { name: "y", type: "integer", description: "鼠标在画布上的绝对 Y 坐标（单元格）" },
      { name: "relative_x", type: "integer", description: "相对于命中图层切片左上角的 X 坐标" },
      { name: "relative_y", type: "integer", description: "相对于命中图层切片左上角的 Y 坐标" },
      { name: "slice_id", type: "string", description: "命中的图层切片 ID（默认主画布为 `\"base\"`）" },
      { name: "dx", type: "integer | nil", description: "拖动/移动时的 X 方向位移量" },
      { name: "dy", type: "integer | nil", description: "拖动/移动时的 Y 方向位移量" },
    ],
  },

  resize: {
    type: "resize",
    summary: "终端或画布尺寸变化事件。",
    screensaverSupported: true,
    fields: [
      { name: "width", type: "integer", description: "变化后的画布宽度（单元格）" },
      { name: "height", type: "integer", description: "变化后的画布高度（单元格）" },
    ],
  },

  focus: {
    type: "focus",
    summary: "终端窗口焦点变化事件。",
    screensaverSupported: true,
    fields: [
      { name: "gained", type: "boolean", description: "`true` 表示获得焦点，`false` 表示失去焦点" },
    ],
  },

  overlay: {
    type: "overlay",
    summary: "宿主覆盖屏（如暂停菜单 / 提示面板）接管或交还交互事件。",
    screensaverSupported: false,
    fields: [
      { name: "started", type: "boolean", description: "`true` 表示覆盖屏开始接管，`false` 表示覆盖屏关闭" },
    ],
  },

  timer: {
    type: "timer",
    summary: "计时器触发或结束事件。",
    screensaverSupported: true,
    fields: [
      { name: "id", type: "string", description: "触发事件的计时器 ID" },
      {
        name: "timer_kind",
        type: '"timer"',
        description: "计时器来源类别",
        enumValues: [{ value: "timer", description: "标准计时器（`timer.create`）" }],
      },
      {
        name: "kind",
        type: '"ticked" | "finished"',
        description: "计时器事件子类型",
        enumValues: [
          { value: "ticked", description: "单轮计时完成（循环计时器每次到期触发）" },
          { value: "finished", description: "计时器全部轮次结束" },
        ],
      },
      { name: "executed_count", type: "integer", description: "累计已触发次数" },
    ],
  },

  file: {
    type: "file",
    summary: "文件异步操作完成事件。",
    screensaverSupported: true,
    fields: [
      { name: "request_id", type: "string", description: "对应的异步请求 ID" },
      {
        name: "kind",
        type: '"read_text" | "read_bytes" | "write_text" | "write_bytes" | "list_dir" | "create_dir" | "remove"',
        description: "文件异步操作类型",
        enumValues: [
          { value: "read_text", description: "异步读取 UTF-8 文本", screensaverSupported: true },
          { value: "read_bytes", description: "异步读取二进制字节", screensaverSupported: true },
          { value: "write_text", description: "异步写入 UTF-8 文本（仅游戏会话）", screensaverSupported: false },
          { value: "write_bytes", description: "异步写入二进制字节（仅游戏会话）", screensaverSupported: false },
          { value: "list_dir", description: "异步枚举目录项（仅游戏会话）", screensaverSupported: false },
          { value: "create_dir", description: "异步创建目录（仅游戏会话）", screensaverSupported: false },
          { value: "remove", description: "异步删除文件或目录（仅游戏会话）", screensaverSupported: false },
        ],
      },
      { name: "path", type: "string", description: "操作的目标相对路径" },
      { name: "text", type: "string | nil", description: "读取到的文本内容（仅 `read_text` 存在）" },
      { name: "bytes", type: "string | nil", description: "读取到的原始字节串（仅 `read_bytes` 存在）" },
      { name: "entries", type: "table | nil", description: "目录项混合表（仅 `list_dir` 存在）" },
    ],
  },

  i18n: {
    type: "i18n",
    summary: "国际化语言加载或重载完成事件。",
    screensaverSupported: true,
    fields: [
      { name: "request_id", type: "string", description: "对应的异步请求 ID" },
      {
        name: "kind",
        type: '"created" | "reloaded"',
        description: "国际化事件子类型",
        enumValues: [
          { value: "created", description: "首次加载语言包完成（`i18n.load`）" },
          { value: "reloaded", description: "切换或重载语言包完成（`i18n.reload`）" },
        ],
      },
      { name: "language_code", type: "string", description: "当前生效的主语言代码" },
      { name: "callback_language_code", type: "string", description: "当前生效的回退语言代码" },
    ],
  },

  image: {
    type: "image",
    summary: "图片异步加载与终端块字符转换完成事件。",
    screensaverSupported: true,
    fields: [
      { name: "request_id", type: "string", description: "对应的异步请求 ID" },
      { name: "output", type: "string", description: "转换完成的富文本/块字符渲染字符串" },
    ],
  },

  hitbox: {
    type: "hitbox",
    summary: "鼠标响应区域（`widget.hitbox`）交互事件。",
    screensaverSupported: false,
    fields: [
      { name: "id", type: "string", description: "命中的鼠标响应区域 ID" },
      {
        name: "kind",
        type: '"hover_entered" | "hover_moved" | "hover_left" | "pressed" | "released" | "held" | "dragged" | "scrolled"',
        description: "交互子类型",
        enumValues: [
          { value: "hover_entered", description: "鼠标指针进入区域" },
          { value: "hover_moved", description: "鼠标指针在区域内移动" },
          { value: "hover_left", description: "鼠标指针离开区域" },
          { value: "pressed", description: "鼠标按键在区域内按下" },
          { value: "released", description: "鼠标按键在区域内松开" },
          { value: "held", description: "鼠标按键在区域内持续按住" },
          { value: "dragged", description: "按住鼠标在区域内拖动" },
          { value: "scrolled", description: "鼠标滚轮在区域内滚动" },
        ],
      },
      { name: "x", type: "integer", description: "鼠标绝对 X 坐标" },
      { name: "y", type: "integer", description: "鼠标绝对 Y 坐标" },
      { name: "relative_x", type: "integer", description: "相对于响应区域左上角的 X 坐标" },
      { name: "relative_y", type: "integer", description: "相对于响应区域左上角的 Y 坐标" },
      {
        name: "button",
        type: '"left" | "middle" | "right" | nil',
        description: "触发事件的鼠标按键",
        enumValues: BUTTON_ENUMS,
      },
      {
        name: "scroll",
        type: '"up" | "down" | "left" | "right" | nil',
        description: "滚轮滚动方向",
        enumValues: SCROLL_ENUMS,
      },
      { name: "dx", type: "integer | nil", description: "X 方向拖动位移" },
      { name: "dy", type: "integer | nil", description: "Y 方向拖动位移" },
    ],
  },

  link: {
    type: "link",
    summary: "链接组件（`widget.link`）点击事件。",
    screensaverSupported: false,
    fields: [
      { name: "id", type: "string", description: "链接组件 ID" },
      {
        name: "kind",
        type: '"clicked" | "simulated_click"',
        description: "触发方式",
        enumValues: [
          { value: "clicked", description: "用户鼠标点击触发" },
          { value: "simulated_click", description: "代码模拟点击触发" },
        ],
      },
      { name: "link", type: "string", description: "链接目标地址或路径" },
      { name: "text", type: "string", description: "链接展示文本" },
    ],
  },

  markdown: {
    type: "markdown",
    summary: "Markdown 文档组件（`widget.markdown`）交互事件。",
    screensaverSupported: false,
    fields: [
      { name: "id", type: "string", description: "Markdown 组件 ID" },
      {
        name: "kind",
        type: '"clicked" | "scrolled"',
        description: "交互子类型",
        enumValues: [
          { value: "clicked", description: "点击了文档中的链接" },
          { value: "scrolled", description: "滚动了文档视图" },
        ],
      },
      { name: "link", type: "string | nil", description: "点击的链接目标（仅 `clicked` 存在）" },
      { name: "text", type: "string | nil", description: "点击的链接文本（仅 `clicked` 存在）" },
      {
        name: "scroll_offset_horizontal",
        type: "integer | nil",
        description: "当前水平滚动偏移量（仅 `scrolled` 存在）",
      },
      {
        name: "scroll_offset_vertical",
        type: "integer | nil",
        description: "当前垂直滚动偏移量（仅 `scrolled` 存在）",
      },
    ],
  },

  widget_input: {
    type: "widget_input",
    summary: "输入框组件（`widget.input`）交互事件。",
    screensaverSupported: false,
    fields: [
      { name: "id", type: "string", description: "输入框组件 ID" },
      {
        name: "kind",
        type: '"focus_requested" | "blur_requested" | "focused" | "blurred" | "changed" | "submitted" | "cancelled"',
        description: "输入框事件子类型",
        enumValues: [
          { value: "focus_requested", description: "请求获得焦点" },
          { value: "blur_requested", description: "请求失去焦点" },
          { value: "focused", description: "已获得输入焦点" },
          { value: "blurred", description: "已失去输入焦点" },
          { value: "changed", description: "输入文本内容发生变化" },
          { value: "submitted", description: "用户提交输入内容" },
          { value: "cancelled", description: "用户取消输入" },
        ],
      },
      { name: "text", type: "string", description: "当前输入框内的文本内容" },
    ],
  },

  scrollbox: {
    type: "scrollbox",
    summary: "滚动框组件（`widget.scrollbox`）滚动事件。",
    screensaverSupported: false,
    fields: [
      { name: "id", type: "string", description: "滚动框图层切片 ID" },
      { name: "scroll_offset_horizontal", type: "integer", description: "当前水平已滚动距离" },
      { name: "scroll_offset_vertical", type: "integer", description: "当前垂直已滚动距离" },
    ],
  },
};

export function getEventTypeSchema(eventType: string): EventTypeSchema | undefined {
  return EVENT_TYPE_SCHEMAS[eventType];
}

export function isEventSupportedInScreensaver(eventType: string): boolean {
  return EVENT_TYPE_SCHEMAS[eventType]?.screensaverSupported === true;
}

export function getEventSchemasForPackage(
  packageType: "game" | "screensaver" | undefined
): readonly EventTypeSchema[] {
  const all = Object.values(EVENT_TYPE_SCHEMAS);
  if (packageType === "screensaver") {
    return all.filter((s) => s.screensaverSupported);
  }
  return all;
}
