# TUI GAME 核与服务能力记忆目录

> 人与 AI 共用的唯一权威能力记忆目录。覆盖当前 51 个底层模块（16 核 + 35 服务），供开发、评审与 AI 代理在新建模块、引入依赖或修改公开能力前先查复用。
>
> 维护校验：修改本目录或任何 crate 的公开能力/依赖后，必须运行 `python tools/check_capability_catalog.py`，通过 5 项防漂移硬校验。

## 0. 核 vs 服务双标准

① **依赖硬约束**：核严格零内部依赖（`crates/core/*/Cargo.toml` 的常规 `[dependencies]` 不得出现任何项目内部 `path =` 依赖，仅允许标准库与必要第三方基础库）；服务允许依赖核与其他服务，且允许自身零内部依赖。

② **运行性质分水岭**：核不持有硬件设备、不拉起常驻后台线程、无引擎启停回收周期，只提供纯基础模型、规则或算法；服务接管系统设备/常驻线程/终端/剪贴板/输入法/异步线程等资源，或提供完整的领域运行时状态与能力。

判定规则：

- 零内部依赖是核的**必要条件而非充分条件**；接管系统设备、常驻线程或启停生命周期的模块即使零内部依赖仍属服务（如 `tg-service-async`、`tg-service-clipboard`、`tg-service-input-method`、`tg-service-terminal`）。
- `tg-core-fault` 仅操作进程内 panic hook/崩溃记录规则，无自有线程/设备句柄，保持核层；`tg-core-random` 仅依赖 `rand`/`rand_chacha`，无设备/线程/启停生命周期，由服务下沉为核。
- 新建模块先过两问：是否依赖其他内部 crate？是否持有设备/线程/启停生命周期？两者皆无才是核，否则归服务。

### 0.1 归属判定矩阵

| 内部依赖 | 设备/常驻线程/启停生命周期 | 归属 | 示例 |
| --- | --- | --- | --- |
| 无 | 无 | 核（`crates/core/*`） | `tg-core-arena`、`tg-core-style`、`tg-core-random` |
| 无 | 有 | 服务（`crates/service/*`） | `tg-service-async`、`tg-service-clipboard`、`tg-service-input-method`、`tg-service-terminal` |
| 有 | 无 | 服务 | `tg-service-layout`、`tg-service-rich-text`、`tg-service-popup` |
| 有 | 有 | 服务 | `tg-service-package`、`tg-service-lua`、`tg-service-storage` |

### 0.2 边界判定示例

- `tg-service-random` 旧归属是服务，但它只依赖 `rand`/`rand_chacha`，不持有设备/线程/启停资源，已下沉为 `tg-core-random`；使用方 `tg-service-lua`、`tg-service-widget` 的内部依赖写 `tg-core-random`。
- `tg-service-async` 没有内部依赖，但拥有工作线程/事件通道/关停等待，仍为服务。
- `tg-service-terminal` 没有内部依赖，但接管进程 raw mode/备用屏/光标等全局终端资源并负责恢复，仍为服务。
- `tg-service-host-object` 仅登记宿主 top bar/分隔区/开发者视口等薄区域，无独立领域运行时价值，已撤并回宿主，不计入 41 个底层模块。
- `tg-core-fault` 零内部依赖且无自有线程/设备句柄，仅提供故障分类/panic 监督/崩溃记录规则，保持核层。

## 1. 六大功能域一屏速查总表

| 功能域 | 模块（51 个，互不重复） | 何时先查 |
| --- | --- | --- |
| 基础原语（13） | `tg-core-arena`、`tg-core-cache`、`tg-core-date`、`tg-core-frame`、`tg-core-geometry`、`tg-core-input`、`tg-core-log`、`tg-core-package-id`、`tg-core-random`、`tg-core-style`、`tg-core-ui-nav`、`tg-core-unicode`、`tg-core-version` | 需要纯数据结构、有界运行时缓存、双时钟帧率节拍、动态优先级遮蔽与导航数学、颜色样式、文本宽度、按键令牌、版本匹配、确定性随机等无资源算法时 |
| 系统与硬件（10） | `tg-core-fault`、`tg-service-action`、`tg-service-async`、`tg-service-clipboard`、`tg-service-input`、`tg-service-input-capture`、`tg-service-input-method`、`tg-service-log`、`tg-service-system-open`、`tg-service-terminal` | 需要线程池、终端 raw mode/事件读/尺寸、硬件输入采集与降级、纯逻辑输入状态机、作用域动作映射、剪贴板、输入法限制、系统默认程序打开链接、日志输出或故障记录时 |
| 文件与数据（7） | `tg-core-atomic-fs`、`tg-core-sandbox-path`、`tg-service-file`、`tg-service-storage`、`tg-service-export`、`tg-service-package`、`tg-service-i18n` | 需要安全路径、原子替换、异步文件操作、存档/档案、导出归档、包扫描或语言资源时 |
| 视觉与渲染（11） | `tg-service-canvas`、`tg-service-layer`、`tg-service-layout`、`tg-service-render`、`tg-service-effect`、`tg-service-compositor`、`tg-service-presenter`、`tg-service-rich-text`、`tg-service-text-layout`、`tg-service-code-highlight`、`tg-service-image` | 需要基础画布网格、图层切片树、视口坐标、文本排版/富文本、绘制原语、线性字符后处理/着色器、帧合成、终端呈现或图片终端化时 |
| 界面控件（6） | `tg-service-hit-area`、`tg-service-ui`、`tg-service-widget`、`tg-service-popup`、`tg-service-animation`、`tg-service-copy-mode` | 需要轻量图层鼠标热区、统一组件宿主与新复合控件、旧版 Lua 兼容控件、弹窗队列、关键帧数值动画或帧选区复制时 |
| 脚本运行时（4） | `tg-service-app-shell`、`tg-service-frame`、`tg-service-lua`、`tg-service-time` | 需要平等应用单元生命周期与多区域动态调度、多会话固定/动态双时钟帧调度、Lua VM/脚本 API/绘制回放，或计时器/延迟/计划定时器时 |

合计：16 核 + 35 服务 = 51 个模块。

### 1.1 功能域边界与跨域协作

- 基础原语只能提供无状态/纯数据算法；需要文件、线程、设备或生命周期时归对应服务，不得在核内引入内部依赖。
- 系统与硬件域负责资源接管和线程生命周期（异步、终端、输入、剪贴板、输入法、日志输出、故障监督）；上层只调用其接口，不直接复制系统调用。
- 文件与数据域负责安全路径、原子替换、档案/存档、导出、包扫描与语言资源；业务路径规则集中在 `tg-service-storage`，沙箱校验集中在 `tg-core-sandbox-path`。
- 视觉与渲染域按“基础网格→图层切片→绘制原语→帧合成→终端呈现”原子分工：`tg-service-canvas` 持有纯二维单元格网格与来源投影基元，`tg-service-layer` 持有视觉图层树与裁剪，`tg-service-render` 为唯一绘制落格通道，`tg-service-compositor` 为唯一多 band/子树合成与展平通道，`tg-service-presenter` 为唯一差分 ANSI 终端呈现通道。
- 界面控件域只维护组件状态、交互几何与绘制调用，不反向接管宿主画布合成或页面导航。
- 脚本运行时域负责 Lua VM/API/对象池/绘制回放与计时器调度，通过服务接口使用上述能力，不把宿主业务逻辑写进 Lua 服务。

## 2. 按任务关键词找模块

| 需求关键词 | 首选模块 | 说明 |
| --- | --- | --- |
| 槽位句柄/世代回收 | `tg-core-arena` | 泛型世代 `Arena<T>`，不负责并发 |
| 原子写文件/中断恢复 | `tg-core-atomic-fs` | 同目录临时文件 + `.bak` 恢复 |
| 时间戳/时区/日历换算 | `tg-core-date` | Unix 毫秒与本地/UTC/固定偏移 |
| 固定步长/动态帧率/FPS/唤醒截止 | `tg-core-frame` | `FixedRate`、`TargetFps`、`FixedStepClock`、`FramePacer`、`FpsMeter` |
| panic 捕获/退出码/崩溃日志 | `tg-core-fault` | 故障域、生命周期阶段、崩溃记录 |
| 矩形/坐标/尺寸 | `tg-core-geometry` | `Rect`/`Size`/`Position` |
| 键位令牌/动作映射/后端能力画像 | `tg-core-input` | 可移植输入事件、后端能力画像与动作校验 |
| 包标识/存储键 | `tg-core-package-id` | 校验后的来源/类型/名称与 serde |
| 确定性随机/种子序列 | `tg-core-random` | ChaCha8 流、配置序列、快照 |
| 颜色/样式/单元格/合成帧 | `tg-core-style` | `CellText`、`CanvasCell`、`TextStyle`、`ComposedFrame` |
| 动态优先级遮蔽/路由栈/焦点列表分页网格/连发 | `tg-core-ui-nav` | `PriorityStack`、`RouteStack`、`FocusRing`、`ListSelection`、`PageWindow`、`GridSelection`、`RepeatClock` |
| grapheme 分段/列宽/书写方向与 BiDi 重排 | `tg-core-unicode` | 依赖 `unicode-segmentation`/`unicode-width`/`unicode-bidi`，提供 `TextDirection`、视觉重排与字符镜像 |
| 有界运行时缓存/SLRU/会话回收 | `tg-core-cache` | `RuntimeCache`、条数与字节上限、受保护热区、owner 批量回收 |
| 版本常量/API 需求表达式 | `tg-core-version` | 版本常量与 `ApiVersion::matches` |
| 安全相对路径/根目录约束 | `tg-core-sandbox-path` | `SafeRelativePath`、`resolve_sandbox_path` |
| 后台线程池/跨源唤醒/取消/写屏障 | `tg-service-async` | `AsyncRuntime`、`WakeHandle`、`WakeChannel`、`TaskHandle` 与 `WriteBarrier` |
| 系统剪贴板 | `tg-service-clipboard` | `ClipboardService`，不可用降级与受控重连 |
| 系统默认程序打开链接/资产 | `tg-service-system-open` | `SystemOpenService`、`is_valid_link_target`、`resolve_link_target`、`open_link_target`、`open_link_async` |
| 硬件键鼠/终端采集与多级降级 | `tg-service-input-capture` | `InputCaptureService`、`GlobalHookPolicy`、键盘原生优先与鼠标 L3–L0 侧键补强、有序 `Sequenced<FunnelInputEvent>` |
| 纯逻辑单队列输入状态机/原始录制 | `tg-service-input` | `InputService`（零硬件/线程/动作映射）、`InputFrameEvent`、控制键与文本轨隔离、`TriggerTransition` / 权威 `TriggerEdge` 输出 |
| 设备无关作用域动作映射/组合抢占 | `tg-service-action` | `ActionService`、`ActionScope`（`System > Overlay > Page`）、1–3 触发组合/侧键绑定、防粘键与组合松开防幻影触发 |
| 系统输入法/IME 三级降级与限制恢复 | `tg-service-input-method` | `InputMethodService`、`ImPolicy`、`ImCapabilityTier`（L2/L1/L0）、`next_retry_in` |
| 终端尺寸/前景焦点探针/raw mode/增强协议/独占事件读 | `tg-service-terminal` | `TerminalService`、`ForegroundFocusState`、`probe_foreground_focus`、`TerminalEventReader`、`KeyboardEnhancementStatus` 与 1:1 恢复 |
| 日志会话/文件输出 | `tg-service-log` | `LogService`、`LogSessionKind` |
| 异步文件读写/目录 | `tg-service-file` | `FileService`、`FileTask` |
| 存档/设置档案/用量扫描 | `tg-service-storage` | `StorageService`、各 Profile |
| 玩家数据导出归档 | `tg-service-export` | ZIP/TAR/TAR.GZ |
| 包扫描/校验/资源/watcher | `tg-service-package` | `PackageService`、`PackageSnapshot` |
| 语言注册表/强制富文本校验/预览与回退 | `tg-service-i18n` | `I18nService`、`LanguageInfo`、`LanguageLoadReport`、`TextDirection`、`preview_namespace` |
| 基础画布网格/宽字符/单元格效果 | `tg-service-canvas` | `CanvasBuffer`、`CellSource`、`CellSurface`、`CellEffectRegion` |
| 视觉图层切片/父子裁剪/分组排序 | `tg-service-layer` | `LayerService`、`LayerGroupId`、`LayerBand`、`LayerId`、`LayerSpec` |
| 视口注册/对齐坐标解析 | `tg-service-layout` | `LayoutService`、`ViewportId` |
| 文本排版/换行/溢出标记 | `tg-service-text-layout` | `DrawTextParams`、`layout_text_lines` |
| 富文本标签/参数替换 | `tg-service-rich-text` | `RichTextService`、`TextMode` |
| 统一绘制原语/边框/填充/擦除 | `tg-service-render` | `RenderService` 面向 `LayerService` 与 `CanvasBuffer` |
| 线性字符后处理/空间快照特效/Cell Shader | `tg-service-effect` | `EffectService`、`EffectPipeline`、唯一本地坐标 L1/L2/L3 三层引擎 |
| 多 band 帧合成/子树合成/展平/脏行 | `tg-service-compositor` | `FrameCompositor`、`ComposedFrame`、`ComposedCell` |
| 差分终端 ANSI 呈现/色域量化 | `tg-service-presenter` | `FramePresenter`、`present`、`present_to_writer` |
| 代码语法高亮 | `tg-service-code-highlight` | `CodeHighlightService`、tree-sitter |
| 图片转终端字符/缓存 | `tg-service-image` | `ImageService`、`ImageTask` |
| 轻量图层鼠标热区与指针状态机 | `tg-service-hit-area` | `HitAreaRegistry`、`HitAreaEvent`、`HitAreaOptions`、`PointerDispatchOutcome`、`dispatch_pointer`/`point_is_absorbed` 与按组阻挡隔离（直读 `LayerService` 裁剪、`LayerPointerPolicy` 与 Z 序） |
| 统一组件出入口/页面骨架/菜单/轻控件/文本输入/滚动视口/表格分页/弹窗 | `tg-service-ui` | `UiHost`、`UiRenderContext`、`ChildSliceSpec`、`PageScaffold`、`MenuList`、`ProgressBar`、`ButtonRow`、`TabBar`、`TextInput`、`ScrollView`、`DataTable`、`PaginationBar`、`PopupOverlay` |
| 控件/hitbox/输入框/表格/Markdown（旧 Lua 兼容） | `tg-service-widget` | 8 类控件与 `UiObjectPool` |
| 弹窗队列/方向化分页/防重叠 | `tg-service-popup` | `PopupService`（含 `layout_with_direction`）、`PopupSpec`（含 `text_direction`）、`TextDirection` |
| 关键帧动画/缓动/回调 | `tg-service-animation` | `AnimationService`、`AnimationClip` |
| 帧选区复制/富文本提取 | `tg-service-copy-mode` | `CopyModeService`、`CopyRect` |
| 平等应用单元生命周期/多区域路由/动态遮蔽调度 | `tg-service-app-shell` | `AppShell`、`AppUnit`、`UnitContext`、`UnitSpec`、`InputSubscription`、逐边沿 `sync_input_actions`、多区域焦点与 `NavRepeater`/`TriggerRecorder` |
| 多会话帧时钟/动态帧率协调/精准唤醒 | `tg-service-frame` | `FrameService`、`FrameClockId`、`TickPlan`、`ClockTickPlan` |
| Lua VM/脚本 API/绘制回放 | `tg-service-lua` | `LuaService`、`LuaSession`、Lua 库与对象池 |
| 计时器/延迟/循环/计划任务 | `tg-service-time` | `TimeService`、各类 Timer ID |

## 2.1 重复实现避坑速查（51 条）

- `tg-core-arena`：需要世代句柄/槽位复用查它；不要在服务内重复写世代索引回收表。
- `tg-core-cache`：需要有界内存缓存/SLRU/按归属回收/命中率统计查它；不要在解析或布局服务各自复制缓存账本与淘汰器。
- `tg-core-date`：需要 Unix 毫秒/时区日历换算查它；不要手写系统时间与日历转换。
- `tg-core-frame`：需要固定步长累加器、动态帧率节拍、EMA FPS 统计与精准唤醒截止时间计算查它；不要在宿主或脚本服务重复写定时累加器。
- `tg-core-geometry`：需要 `Rect`/`Size`/`Position` 查它；不要在 UI/图层重复定义矩形类型。
- `tg-core-input`：需要可移植键码/键令牌/动作映射校验查它；不要在各服务重复解析快捷键字符串。
- `tg-core-log`：需要日志数据模型/等级/来源/消息模板查它；不要在服务另起等级枚举与模板结构。
- `tg-core-package-id`：需要包标识/存储键查它；不要用裸字符串拼接包身份。
- `tg-core-random`：需要确定性随机流/种子序列/快照查它；不要在组件或 Lua 自建 RNG。
- `tg-core-style`：需要颜色/样式/单元格/合成帧数据查它；不要在 canvas/render 重复定义 TextStyle/CanvasCell。
- `tg-core-ui-nav`：需要动态优先级堆叠与遮蔽求解、泛型路由历史栈、焦点环、列表选区滚动、分页、网格选区与固定步长连发节拍查它；不要在页面或服务内手写重复导航与遮蔽逻辑。
- `tg-core-unicode`：需要 grapheme 分段、终端列宽、`TextDirection`、单行 BiDi 视觉重排与成对字符镜像查它；不要在文本或布局服务另写宽度、方向枚举或反转规则。
- `tg-core-version`：需要版本常量/API 需求匹配查它；不要在 CLI/包服务硬编码版本或重写比较器。
- `tg-core-fault`：需要故障域/panic 监督/退出码/崩溃记录查它；不要在宿主各阶段另装 panic 钩子或自定退出码。
- `tg-service-action`：需要设备无关的 3 层作用域动作映射、1–3 触发组合抢占、Overlay 遮蔽与防粘键查它；不要把动作映射耦合回 `tg-service-input` 或在页面层手写组合键判定。
- `tg-service-async`：需要线程池/准入/取消/写屏障查它；不要在各服务直接起线程或绕过准入关停。
- `tg-service-clipboard`：需要系统文本剪贴板查它；不要在 Lua/控件直接依赖 arboard。
- `tg-service-input`：需要纯逻辑单队列键鼠/窗口/焦点/文本状态机、鼠标 Hold 合成与原始录制查它；不要把硬件线程、日志或动作映射耦合回逻辑输入服务。
- `tg-service-input-capture`：需要终端独占读线程、无窗口全局钩子补强、键鼠多级自动降级与带单调序号的标准化漏斗流查它；不要在宿主或逻辑输入服务私起采集线程。
- `tg-service-input-method`：需要系统输入法与 IME 限制恢复查它；不要在 Lua/宿主直接调 im-switch。
- `tg-service-log`：需要日志会话/文件输出/格式化查它；不要在业务模块直接写日志文件。
- `tg-service-system-open`：需要链接语法校验、沙箱解析与系统默认应用打开查它；不要在控件或宿主直接依赖 open/windows-sys。
- `tg-service-terminal`：需要物理终端尺寸、raw mode/备用屏/标题、安全限时键盘增强协议与独占终端事件读取查它；不要在布局/CLI/boot 直接调 crossterm。
- `tg-core-atomic-fs`：需要原子替换与备份恢复查它；不要手写临时文件加重命名流程。
- `tg-core-sandbox-path`：需要相对路径校验与安全根解析查它；不要在服务手写 `..` 过滤与根检查。
- `tg-service-file`：需要受沙箱限制的异步文件操作查它；不要在 UI/Lua 直接读写用户目录。
- `tg-service-storage`：需要部署目录/档案/存档/用量扫描查它；不要在宿主或 Lua 直接拼玩家数据路径。
- `tg-service-export`：需要玩家数据 ZIP/TAR/TAR.GZ 归档查它；不要在宿主或 UI 手写打包流程。
- `tg-service-package`：需要包扫描/校验/watcher/快照查它；不要在 CLI 或 Lua 重复扫描包目录。
- `tg-service-i18n`：需要语言注册表/翻译/回退查它；不要在 UI/Lua 硬编码语言表或直读语言文件。
- `tg-service-canvas`：需要纯二维单元格网格缓冲、宽字符续格、脏行位图、来源快照与单元格变换查它；不要在 render/layer/widget 另建底层网格模型。
- `tg-service-layer`：需要视觉图层切片树、分组视口、父子裁剪与来源回写投影查它；不要把鼠标命中或文本解析塞进图层服务。
- `tg-service-layout`：需要物理终端尺寸、视口注册与对齐坐标解析查它；不要在 UI 重复实现居中/边距与视口状态，也不要把文本测量挂到布局层。
- `tg-service-render`：需要文本/字面量单行/排版行/填充/边框/擦除绘制原语查它；不要在控件、图层或画布直接重复实现落格与边框填充。
- `tg-service-effect`：需要唯一本地坐标的线性 `O(W×H)` 字符后处理（L1 原位流光/染色/矩阵、L2 快照行移/RGB 色散/两趟距离波浪/选框显影/错误扰动、L3 编译型 Cell Shader DSL/VM）查它；不要每帧拼接富文本或手写 `O(n²)` 回调与双坐标优先级。
- `tg-service-compositor`：需要多 band 帧合成、弹窗无弹窗单次捕获、分组/子树合成、子层展平与脏行位图查它；不要在宿主或服务内重复逐格合成。
- `tg-service-presenter`：需要差分 ANSI 编码、样式增量、CIEDE2000 色域量化、脏行过滤与终端 writer 呈现查它；不要在其他服务直接拼装终端控制序列。
- `tg-service-rich-text`：需要 Plain/Rich/Auto 解析/样式标签/参数替换查它；不要在 canvas/measurement 重复判定 `f%`/`\f` 或解析标签。
- `tg-service-text-layout`：需要换行/对齐/截断/溢出标记/测量查它；不要在表格/控件/Markdown 另写断行算法。
- `tg-service-code-highlight`：需要语法高亮/语言识别查它；不要在 Markdown 或 UI 新接 tree-sitter。
- `tg-service-image`：需要图片转终端富文本与版本缓存查它；不要在 Lua/UI 自写图片解码与缓存。
- `tg-service-hit-area`：需要基于 `LayerService` 真实裁剪与权威 Z 序、原生消费 `EventEnvelope<PointerEvent>` 的轻量鼠标热区状态机查它；不要在页面手写矩形碰撞或维护影子 `LayerPointerMeta`。
- `tg-service-ui`：需要在新 `AppShell` 体系下以统一入口组合图层切片、绘制/特效、数值动画、鼠标热区、弹窗与焦点导航，或使用标准新架构组件（`UiHost`、`UiRenderContext`、`PageScaffold`、`MenuList`、`ProgressBar`、`ButtonRow`、`TabBar`、`TextInput`、`ScrollView`、`DataTable`、`PaginationBar`、`PopupOverlay`）查它；不要在宿主页面重复拼装底座胶水代码或新建散装控件。
- `tg-service-widget`：需要旧版兼容的 hitbox/输入框/链接/Markdown/滚动框/切片/进度条/表格控件查它；新正式 UI 优先走 `tg-service-hit-area` + `tg-service-ui`。
- `tg-service-popup`：需要弹窗队列/优先级/分页/来源挂起/防重叠定位查它；不要在宿主各模块自建提示队列。
- `tg-service-animation`：需要关键帧/缓动/循环/回调/属性写入查它；不要在 UI/控件自写补间定时器。
- `tg-service-copy-mode`：需要已呈现帧冻结/选区文本与富文本提取查它；不要在宿主或 Lua 重新遍历帧提取选区。
- `tg-service-app-shell`：需要平等应用单元六阶段生命周期托管、多区域路由栈、动态优先级三栈联动（堆叠/动作/图层）、精确遮蔽事件与渲染过滤、异步任务退出回收及通用连发/录制工具查它；不要在宿主手写散装会话表或为 UI 保留动作注册特权豁免。
- `tg-service-frame`：需要多应用单元并发固定步长与动态帧率协调、全局玩家 FPS 上限与精准休眠唤醒截止时间计算查它；不要在宿主主循环或各业务模块重复维护帧时钟集合。
- `tg-service-lua`：需要 Lua VM/脚本 API/事件 broker/对象池/绘制回放查它；不要在宿主重建 Lua API 或脚本对象模型。
- `tg-service-time`：需要计时器/延迟/循环/计划定时器/睡眠任务查它；不要在组件或宿主另建计时器状态机。

## 3. 模块标准卡片（51/51）

## 3.1 基础原语（13）

### `tg-core-arena`
- **类型**：core
- **路径**：crates/core/arena
- **内部依赖**：无
- **独立冒烟**：arena_smoke
- **定位**：世代槽位容器，句柄在移除后自动失效并可安全复用槽位。
- **核心公开能力**：`Arena<T>`、`new`、`insert`、`get`、`get_mut`、`remove`、`keys`、`Default`。
- **明确不负责**：线程安全、容量上限、弱引用、并发迭代与元素 Drop 之外的资源管理。

### `tg-core-cache`
- **类型**：core
- **路径**：crates/core/cache
- **内部依赖**：无
- **独立冒烟**：cache_smoke
- **定位**：基于槽位索引双链与哈希索引的有界运行时内存缓存，支持 Probation/Protected SLRU、条数/字节限制和按归属批量回收。
- **核心公开能力**：`CacheOwnerId`、`CacheConfig`、`CacheStats`、`CacheStats::hit_rate`、`RuntimeCache`、借用查询、惰性插入、owner 回收与清理。
- **明确不负责**：线程同步、文件/磁盘缓存、TTL/过期时钟、自动估算值大小、缓存外部资源生命周期。

### `tg-core-date`
- **类型**：core
- **路径**：crates/core/date
- **内部依赖**：无
- **独立冒烟**：date_smoke
- **定位**：Unix 毫秒时间戳与公历日期在本地/UTC/固定时区间换算及时间差计算。
- **核心公开能力**：`DateTimeZone`、`DateFields`、`DateError`、`now_timestamp`、`timestamp_diff`、`date_to_timestamp`、`timestamp_to_date`。
- **明确不负责**：单调时钟、闰秒输入、时区数据库更新、本地化日期格式化。

### `tg-core-frame`
- **类型**：core
- **路径**：crates/core/frame
- **内部依赖**：无
- **独立冒烟**：frame_smoke
- **定位**：确定性固定步长模拟时钟、动态可变帧率节拍器、指数平滑 FPS 采样与唤醒截止时间聚合纯原语。
- **核心公开能力**：`FrameTimingError`、`FixedRate`、`TargetFps`、`SessionTimingPolicy`、`FixedStepOutcome`、`FixedStepClock`、`FramePacer`、`FpsMeter`、`earliest_deadline`、`wait_duration`。
- **明确不负责**：线程休眠阻塞、系统挂钟读取、多会话运行时存储与业务回调执行。

### `tg-core-geometry`
- **类型**：core
- **路径**：crates/core/geometry
- **内部依赖**：无
- **独立冒烟**：geometry_smoke
- **定位**：终端单元格坐标的尺寸、位置与半开矩形判定。
- **核心公开能力**：`Size`、`Position`、`Rect`、`Rect::contains`。
- **明确不负责**：浮点坐标、矩形求交/裁剪集合运算、序列化。

### `tg-core-input`
- **类型**：core
- **路径**：crates/core/input
- **内部依赖**：无
- **独立冒烟**：core_input_smoke
- **定位**：可移植窗口/键鼠/文本四域统一入向漏斗事件、键鼠多级能力画像、设备无关触发组合与动作作用域模型。
- **核心公开能力**：`EventSeq`、`Sequenced`、`EventEnvelope`、`WindowEvent`、`ModifiersState`、`KeyTransitionKind`、`KeyTransition`、`PointerEvent`、`EditCommand`、`TextInputEvent`、`FunnelInputEvent`、`PointerTier`、`PointerCapabilities`、`InputBackendKind`、`InputCapabilities`、`InputBackendStatus`、`MouseButton`（含 `Back`/`Forward`/`Extra`）、`InputTrigger`、`TriggerTransition`、`TriggerEdge`（含 `seq`/`modifiers`/`pointer_position`）、`TriggerPattern`（含 `has_primary_mouse_button`）、`ActionScope`、`ActionLayerId`、`ActionMaskPolicy`、`ActionTransitionReason`、`ActionBinding`、`ActionEvent`、`LayeredActionEvent`（含 `pattern`/`modifiers`/`reason`）、`InputEventType`（含 `Pointer`/`Mixed`）、`translate_action_bindings`、`parse_trigger_token`、`trigger_token`、`display_trigger_token`、`format_trigger_display` 及既有键令牌与兼容事件模型。
- **明确不负责**：平台事件采集、键盘状态机、作用域动作调度、IME。

### `tg-core-log`
- **类型**：core
- **路径**：crates/core/log
- **内部依赖**：无
- **独立冒烟**：log_smoke
- **定位**：日志等级、阶段、来源、记录条目与参数化消息模板等基础数据模型。
- **核心公开能力**：`LogEntry`、`LogPrintOptions`、`LogLevel`、`format_log_level`、`LogPhase`、`LogSource`、`HostLogMessage`。
- **明确不负责**：日志文件写入、并发队列、时间戳采集、i18n 资源加载。

### `tg-core-package-id`
- **类型**：core
- **路径**：crates/core/package_id
- **内部依赖**：无
- **独立冒烟**：package_id_smoke
- **定位**：校验后的包来源/类型/名称标识与稳定存储键，支持 serde 往返。
- **核心公开能力**：`PackageSource`、`PackageType`、`PackageId`、`PackageId::new`、`storage_key`、`from_storage_key`、`Display`、`as_str`。
- **明确不负责**：包目录扫描、版本/API 校验、别名解析、路径沙箱。

### `tg-core-random`
- **类型**：core
- **路径**：crates/core/random
- **内部依赖**：无
- **独立冒烟**：random_smoke
- **定位**：拥有独立随机流对象的 ChaCha8 确定性生成、配置序列与快照恢复（由原服务下沉核层）。
- **核心公开能力**：`RandomService`、`RandomGeneratorObjects`、`RandomGeneratorId`、`RandomSeed`、`RandomSnapshot`、`RandomConfiguration`、`RandomConfiguredRange`、`RandomGeneratedValue`、`RandomAlgorithm`。
- **明确不负责**：加密级随机、系统熵源设备、线程/超时调度、概率分布统计校验、跨进程同步。

### `tg-core-style`
- **类型**：core
- **路径**：crates/core/style
- **内部依赖**：无
- **独立冒烟**：style_smoke
- **定位**：终端颜色、文本样式、内联单元格文本、宽字符续格、富文本片段与合成帧数据。
- **核心公开能力**：`CellText`、`CanvasCell`、`TextStyle`、`TextColor`、`TerminalColor`、`RichText`、`RichTextSegment`、`parse_text_color`、`ComposedCell`、`ComposedFrame`。
- **明确不负责**：终端转义输出、颜色能力量化、富文本解析、Unicode 宽度表计算。

### `tg-core-ui-nav`
- **类型**：core
- **路径**：crates/core/ui_nav
- **内部依赖**：无
- **独立冒烟**：ui_nav_smoke
- **定位**：运行时动态优先级与全局/局部遮蔽堆叠求解器、泛型路由历史栈及焦点/列表/分页/网格/固定步长连发纯数学原语。
- **核心公开能力**：`OcclusionPolicy`、`OcclusionScope`、`PriorityEntrySpec`、`EntryOcclusion`、`OcclusionChange`、`StackDiff`、`PriorityStack`（含同优先级焦点置顶 `bump`）、`RouteStack`、`FocusRing`、`ListSelection`、`PageWindow`、`GridSelection`、`RepeatClock`。
- **明确不负责**：具体页面枚举、按键解析、图层渲染、控件状态机、线程与宿主状态。

### `tg-core-unicode`
- **类型**：core
- **路径**：crates/core/unicode
- **内部依赖**：无
- **独立冒烟**：unicode_smoke
- **定位**：grapheme 分段、终端列宽测量、书写方向（LTR/RTL）与 UAX #9 单行 BiDi 视觉重排/成对符号镜像适配层。
- **核心公开能力**：`GraphemeInfo`、`TextDirection`（`Ltr`/`Rtl`、`parse`/`as_str`/`is_rtl`/`opposite`）、`VisualGraphemeOrder`、`char_width`、`display_width`、`graphemes`、`grapheme_columns`、`mirror_char`、`contains_rtl_or_bidi_controls`、`reorder_visual_graphemes`。
- **明确不负责**：终端渲染、Unicode 宽度表维护、字体连字、文本换行与测量缓存。

### `tg-core-version`
- **类型**：core
- **路径**：crates/core/version
- **内部依赖**：无
- **独立冒烟**：version_smoke
- **定位**：宿主/包清单/缓存格式版本常量与包 API 版本需求表达式匹配。
- **核心公开能力**：`ApiVersion`、`ApiVersionError`、`HOST_VERSION`、`HOST_API_RELEASE`、`HOST_API_VERSION`、`PACKAGE_MANIFEST_VERSION`、`IMAGE_CACHE_FORMAT_VERSION`、`ApiVersion::matches`、`as_float`。
- **明确不负责**：包清单解析、语义化依赖求解、Lua 版本、发布流程。

## 3.2 系统与硬件（10）

### `tg-core-fault`
- **类型**：core
- **路径**：crates/core/fault
- **内部依赖**：无
- **独立冒烟**：fault_smoke
- **定位**：宿主故障域/种类分类、panic 监督捕获、生命周期阶段与崩溃记录持久化规则。
- **核心公开能力**：`HostFaultDomain`、`HostFaultKind`、`HostFault`、`CapturedPanic`、`catch_host_fault`、`with_fault_domain`、`finalize_host_fault`、`install_panic_hook`、`LifecyclePhase`、`ProcessExitCode`、`set_lifecycle_phase`、`current_lifecycle_phase`。
- **明确不负责**：信号处理、`panic=abort` 场景恢复、日志服务格式化、线程池监督。

### `tg-service-action`
- **类型**：service
- **路径**：crates/service/action
- **内部依赖**：`tg-core-input`
- **独立冒烟**：action_smoke
- **定位**：设备无关的动作映射服务，同时支持既有三层作用域（`System > Overlay > Page`）与任意数量运行时动态优先级作用域层（`ActionLayerId` + `ActionMaskPolicy`），采用纯白名单命中与优先级有序发射，支持 1–3 触发组合与键鼠侧键绑定、空 `Opaque` 遮蔽、同优先级焦点置顶、主三键区域指针资格门控、严格超集抢占与按层防粘键隔离。
- **核心公开能力**：`ActionService`、`new`、`set_modifiers`、`modifiers`、`create_layer`、`remove_layer`、`set_layer_bindings`、`clear_layer`、`layer_bindings`、`set_layer_priority`、`layer_priority`、`bump_layer_order`、`set_layer_enabled`、`set_layer_enabled_with_reason`、`is_layer_enabled`、`set_layer_mask_policy`、`layer_mask_policy`、`set_layer_pointer_eligible`、`is_layer_pointer_eligible`、`is_layer_masked`、`is_layer_action_active`、`layer_events`、`drain_layer_events`、`clear_pending_layer_events`、`set_bindings`、`clear_scope`、`bindings`、`set_scope_enabled`、`is_scope_enabled`、`set_overlay_masks_page`、`overlay_masks_page`、`is_page_masked_by_overlay`、`begin_frame`、`apply_trigger`、`apply_transitions`、`advance_held`、`on_focus_lost`、`on_backend_generation_changed`、`on_trigger_released_while_unfocused`、`events`、`drain_events`、`is_action_active`、`clear_pending`，以及 `EventEnvelope`、`ModifiersState`、`ActionLayerId`、`ActionMaskPolicy`、`ActionTransitionReason`、`LayeredActionEvent`、`TriggerTransition`、`ActionScope`、`ActionBinding`、`ActionEvent`、`translate_action_bindings` 重导出。
- **明确不负责**：输入设备采集、终端事件读取、原始按键/鼠标帧状态机、文本/IME 轨管理、宿主 UI 路由。

### `tg-service-async`
- **类型**：service
- **路径**：crates/service/async
- **内部依赖**：无
- **独立冒烟**：async_smoke
- **定位**：按通用负载隔离的后台工作池、进程级单调事件序号、跨源主循环唤醒、独立实时唤醒通道、有序事件发射、一次性结果句柄、具名受管线程与关机写屏障。
- **核心公开能力**：`next_event_seq`、`AsyncRuntime`（含 `poll_sequenced_events`/`poll_events`）、`AsyncJob`、`TaskLane`、`TaskId`、`ManagedThreadId`、`ManagedThreadPolicy`、`StopSignal`、`TaskCancellation`、`TaskEmitter`、`TaskHandle`、`WakeHandle`、`WakeChannel`、`TaskState`、`TaskStatusEvent`、`Rejection`、`Admission`、`Reservation`、`TaskInfo`、`WriteBarrier`、`WriteBarrierSnapshot`。
- **明确不负责**：异步 I/O 引擎、上层业务语义、任务持久化、跨进程通信、调度公平性保证。

### `tg-service-clipboard`
- **类型**：service
- **路径**：crates/service/clipboard
- **内部依赖**：无
- **独立冒烟**：clipboard_smoke
- **定位**：系统文本剪贴板封装、错误清理与冷却期受控重连降级。
- **核心公开能力**：`ClipboardService`、`new`、`is_available`、`last_error`、`read_text`、`write_text`、`Debug`。
- **明确不负责**：富文本/图片剪贴板、跨进程同步规则、异步调度、权限提升。

### `tg-service-input`
- **类型**：service
- **路径**：crates/service/input
- **内部依赖**：`tg-core-input`
- **独立冒烟**：input_smoke
- **定位**：纯逻辑单队列输入状态机，消费有序 `Sequenced<FunnelInputEvent>` 维护键鼠/修饰键/窗口尺寸/焦点/跨帧 Held 与鼠标 Hold/控制键与文本轨隔离及原始录制，输出 `InputFrameEvent`、`TriggerTransition` 与逐边沿权威 `TriggerEdge`，零硬件、零线程、零日志、零动作映射依赖。
- **核心公开能力**：`InputService`、`InputFrameEvent`、`TriggerEdge` 重导出、`new`、`push_funnel_event`、`ingest_funnel_events`、`begin_frame`、`poll`、`clear`、`is_down`、`was_pressed`、`was_released`、`key_state`、`modifiers`、`mouse_position`、`is_mouse_down`、`backend_status`、`is_focused`、`has_confirmed_focus`、`confirm_initial_focus`、`window_size`、`set_text_input_active`、`is_text_input_active`、`suppress_text_for_current_frame`、`frame_events`、`trigger_transitions`、`trigger_edges`、`unfocused_trigger_releases`、`focus_lost_in_frame`、`backend_generation_changed_in_frame`、原始键鼠录制开关与读取接口。
- **明确不负责**：硬件采集线程、全局键盘钩子、平台事件转换、动作映射与作用域绑定、日志记录、宿主 UI 路由。

### `tg-service-input-capture`
- **类型**：service
- **路径**：crates/service/input_capture
- **内部依赖**：`tg-core-input`、`tg-service-async`、`tg-service-terminal`
- **独立冒烟**：input_capture_smoke
- **定位**：物理键鼠输入采集唯一服务，持有独占终端读线程与可选无窗口全局钩子，实施键盘原生优先与鼠标 L3–L0 多级降级、侧键补强、离焦松开追踪与带进程单调序号的标准化漏斗流传输。
- **核心公开能力**：`InputCaptureService`、`new`、`start`、`start_with_source`、`restrict_terminal_shortcut_repeats`、`set_pointer_enabled`、`set_basic_clicks_only`、`backend_status`、`drain_funnel_events`、`drain_errors`、`stop`、`defer_terminal_restore`、`GlobalHookPolicy`、`CaptureReport`（含 `GlobalMouseButton`）、`InputCaptureError`、`FunnelInputEvent`、`Sequenced`。
- **明确不负责**：动作映射与组合键判定、纯逻辑输入状态机、页面绑定策略、日志输出、宿主 UI 路由。

### `tg-service-input-method`
- **类型**：service
- **路径**：crates/service/input_method
- **内部依赖**：无
- **独立冒烟**：input_method_smoke
- **定位**：按宿主规则通过 `im-switch` 实施三级降级（L2 布局+IME / L1 仅 IME 开关 / L0 不可用安全降级）限制/恢复系统输入法与 IME 状态，支持策略合并、连续失败上限与有界退避唤醒。
- **核心公开能力**：`ImPolicy`、`ImCapabilityTier`（`LayoutAndIme`/`ImeToggleOnly`/`Unavailable`）、`InputMethodService`、`capability_tier`、`set_policy`、`policy`、`restrict_input_method`、`release_input_method`、`unlock_input_method`、`is_input_method_restricted`、`update`、`reconcile_now`、`next_retry_in`、`ascii_input_method`、`last_error`。
- **明确不负责**：键盘事件采集、输入法候选窗 UI、跨用户会话管理、宿主规则决策来源。

### `tg-service-log`
- **类型**：service
- **路径**：crates/service/log
- **内部依赖**：`tg-core-atomic-fs`、`tg-core-log`、`tg-core-package-id`
- **独立冒烟**：log_service_smoke
- **定位**：本地化日志记录、会话日志、内存环形历史、文件与控制台输出的日志服务。
- **核心公开能力**：`LogService`、`LogSessionId`、`LogSessionKind`、`LogLabels`、格式化记录入口与文件输出、错误查询接口。
- **明确不负责**：翻译资源加载（由 i18n 负责）、日志数据模型定义、异步日志线程。

### `tg-service-system-open`
- **类型**：service
- **路径**：crates/service/system_open
- **内部依赖**：`tg-core-sandbox-path`、`tg-service-async`、`tg-service-clipboard`
- **独立冒烟**：system_open_smoke
- **定位**：校验 HTTP/HTTPS 与包资产链接目标、执行沙箱解析，并通过同步或异步 I/O 任务交由系统默认程序打开。
- **核心公开能力**：`SystemOpenService`、`open_link_async`、`is_valid_link_target`、`resolve_link_target`、`open_link_target`。
- **明确不负责**：超链接控件绘制与鼠标悬停点击状态机、剪贴板后端实现、宿主 UI 限频与提示弹窗。

### `tg-service-terminal`
- **类型**：service
- **路径**：crates/service/terminal
- **内部依赖**：无
- **独立冒烟**：terminal_smoke
- **定位**：物理终端唯一权威出入口，负责无备用屏尺寸查询、无状态瞬时前景窗口焦点探测、raw mode/备用屏/捕获开关、安全限时键盘增强协商与 1:1 原子 Push/Pop 恢复、以及独占终端事件读取。
- **核心公开能力**：`TerminalService`、`TerminalCapabilities`、`ForegroundFocusState`（`Focused`/`Unfocused`/`Unknown`）、`KeyboardEnhancementStatus`、`TerminalEventReader`、`TerminalEvent`、`TerminalRawKeyEvent`、`TerminalKeyCode`、`TerminalKeyEventKind`、`TerminalKeyModifiers`、`TerminalMouseEvent`、`query_physical_size`、`probe_foreground_focus`、`query_foreground_focus`、`take_event_reader`、`keyboard_enhancement_status`、`supports_real_key_release`、`is_kitty_enhancement_active`、`enter`、`exit`、`try_exit`、`force_restore`、`writer_mut`、`set_title`、`clear_all_and_home`、`apply_capability_profile`。
- **明确不负责**：视口布局、帧合成、全局键盘钩子、输入状态机与动作映射、窗口/标签页管理。

## 3.3 文件与数据（7）

### `tg-core-atomic-fs`
- **类型**：core
- **路径**：crates/core/atomic_fs
- **内部依赖**：无
- **独立冒烟**：atomic_fs_smoke
- **定位**：基于同目录临时文件与 `.bak` 备份的文件原子替换和中断恢复。
- **核心公开能力**：`recover_backup`、`atomic_write`、`atomic_write_checked`、`atomic_replace_with`、`temporary_path`。
- **明确不负责**：跨进程文件锁、目录级持久化协议、权限/元数据保留、备份轮转。

### `tg-core-sandbox-path`
- **类型**：core
- **路径**：crates/core/sandbox_path
- **内部依赖**：无
- **独立冒烟**：sandbox_path_smoke
- **定位**：可移植相对路径校验与在安全根下的解析/存在性检查。
- **核心公开能力**：`SafeRelativePath`、`SandboxPathKind`、`SandboxPathError`、`resolve_sandbox_path`、`sandbox_path_exists`、`parse`、`virtual_path`、`extension`、`set_extension`、`is_normalized`。
- **明确不负责**：文件读写、权限检查、符号链接规则配置、系统路径长度限制适配。

### `tg-service-file`
- **类型**：service
- **路径**：crates/service/file
- **内部依赖**：`tg-core-atomic-fs`、`tg-core-sandbox-path`、`tg-service-async`
- **独立冒烟**：file_smoke
- **定位**：以异步任务执行受沙箱限制的文本/字节读取、目录创建/列表与删除。
- **核心公开能力**：`FileService`、`FileTask`、`FileEvent`、`FileErrorCode`、`FileListEntry`、`AssetJob`。
- **明确不负责**：部署路径规则、原子写核实现、界面文件浏览。

### `tg-service-storage`
- **类型**：service
- **路径**：crates/service/storage
- **内部依赖**：`tg-core-atomic-fs`、`tg-core-package-id`、`tg-service-async`、`tg-service-log`、`tg-service-package`
- **独立冒烟**：storage_smoke
- **定位**：部署目录、配置档案、玩家存档、系统文件安全解析与可取消使用量扫描。
- **核心公开能力**：`StorageService`、`TerminalProfile`（含 `keyboard_checked` 与完整性判定）、各 Profile 类型（显示/键位/语言/包状态等）、游戏存档与最佳存档类型、`StorageScan`、合法数组默认语言注册表与布局/路径/使用量扫描入口。
- **明确不负责**：UI 展示、业务导航、包扫描解析、日志输出实现。

### `tg-service-export`
- **类型**：service
- **路径**：crates/service/export
- **内部依赖**：`tg-core-atomic-fs`、`tg-core-log`、`tg-core-version`、`tg-service-async`、`tg-service-log`、`tg-service-storage`
- **独立冒烟**：export_smoke
- **定位**：将玩家数据目录安全打包为 ZIP、TAR 或 TAR.GZ，提供格式/范围/任务与进度事件。
- **核心公开能力**：`ExportService`、`ExportFormat`、`ExportScope`、`ExportTask`、`ExportAsyncEvent`。
- **明确不负责**：数据源业务逻辑、UI 进度弹窗、存储档案语义。

### `tg-service-package`
- **类型**：service
- **路径**：crates/service/package
- **内部依赖**：`tg-core-input`、`tg-core-log`、`tg-core-package-id`、`tg-core-version`、`tg-service-async`、`tg-service-log`
- **独立冒烟**：package_smoke
- **定位**：扫描、解析、校验游戏与屏保包，维护快照、诊断、入口、资源与 watcher 事件。
- **核心公开能力**：`PackageService`、`PackageInfo`、`PackageSnapshot`、`PackageListEntry`、`PackageRuntime`、`PackageDiagnostic`、`PackageEvent`、`PackageAsset`、`PackageText`、`ActionConfig`、`GameConfig`。
- **明确不负责**：启动 Lua 会话、包标识校验本体、玩家存档写入。

### `tg-service-i18n`
- **类型**：service
- **路径**：crates/service/i18n
- **内部依赖**：`tg-core-unicode`、`tg-service-log`、`tg-service-storage`
- **独立冒烟**：i18n_smoke
- **定位**：加载语言注册表（含损坏/缺失时的内嵌英文兜底）、语言元数据与书写方向、UI 强制 `f%` 富文本与日志/命令纯文本分治校验、静态零分配内嵌英文回退、按命名空间预览及向日志应用借用翻译。
- **核心公开能力**：`I18nService`（含 `revision`/`text_direction`/`try_get_runtime_text`/`get_runtime_text`/`preview_namespace`/`is_language_package_available`/`load_runtime_language`/`load_language_package_info`/`refresh_language_registry`/`apply_log_translations`）、`LanguageRegistryEntry`（含 `text_direction`）、`LanguageInfo`（含 `TextDirection`）、`LanguageLoadReport`、`embedded_namespace`、`fill_embedded_namespace`、`load_language_registry` 及 `TextDirection` 重导出。
- **明确不负责**：保存语言设置、UI 语言选择页、翻译文本内容创作。

## 3.4 视觉与渲染（11）

### `tg-service-canvas`
- **类型**：service
- **路径**：crates/service/canvas
- **内部依赖**：`tg-core-geometry`、`tg-core-style`、`tg-core-unicode`
- **独立冒烟**：canvas_smoke
- **定位**：纯二维单元格网格缓冲、宽字符续格与边界修补、脏行位图、单元格来源标识与原子单元效果变换。
- **核心公开能力**：`CanvasBuffer`、`CanvasCell`、`CellSource`、`CellSurface`、`CellSurfaceBuffer`、`OwnedCellBuffer`、`CellFrameSnapshot`、`CellEffectRegion`、`CellEffectCell`、`CellEffectChange`。
- **明确不负责**：图层树与分组排序、视口布局、富文本解析、文本排版与绘制、帧合成、终端输出、鼠标命中。

### `tg-service-layer`
- **类型**：service
- **路径**：crates/service/layer
- **内部依赖**：`tg-core-geometry`、`tg-core-style`、`tg-core-unicode`、`tg-service-canvas`、`tg-service-layout`
- **独立冒烟**：layer_smoke
- **定位**：纯视觉图层切片树，管理背景基底、分组视口、稳定层级排序、父子裁剪与有界判环、跨层来源镜像投影、脏状态及与视觉透明度解耦的图层指针策略声明。
- **核心公开能力**：`LayerService`、`BackgroundBase`、`LayerGroupId`、`LayerBand`、`LayerId`、`LayerSpec`（含 `pointer_policy` 与 `blocks_pointer`）、`LayerPointerPolicy`（`Auto`/`Block`/`Passthrough`）、`LayerSlice`、`LayerGeometry`、`create_group`、`remove_group`、`has_group`、`group_order_of`、`set_group_order`、`bind_group_viewport`、`group_viewport_binding`。
- **明确不负责**：富文本解析、文本排版与绘制原语、帧合成、终端输出、鼠标命中状态机与点击派发路由（交由 `tg-service-hit-area` 与 `tg-service-app-shell`）。

### `tg-service-layout`
- **类型**：service
- **路径**：crates/service/layout
- **内部依赖**：`tg-core-geometry`、`tg-core-unicode`
- **独立冒烟**：layout_smoke
- **定位**：纯逻辑物理尺寸持有（脱机默认 95×24、支持外部注入）、默认开发视口与多视口注册、动态停靠分割树与浮动锚定区域求解器及方向感知对齐锚点坐标解析。
- **核心公开能力**：`LayoutService`（含 `ALIGN_START`/`ALIGN_END`/`resolve_x_in_direction`/`resolve_x_with_direction`）、`new`、`with_physical_size`、`ViewportId`、`Position`、`Rect`、`Size`、`SplitAxis`、`RegionSize`、`DockNode`、`FloatingBase`、`FloatingPlacement`、`FloatingRegionSpec`、`RegionChange`、`ALIGN_START`、`ALIGN_END`、`resolve_x_for_direction`、`TextDirection` 重导出、`allocate_viewport`、`set_dock_tree`、`dock_tree`、`set_region_visible`、`set_region_size`、`split_region`、`remove_dock_region`、`upsert_floating_region`、`remove_floating_region`、`is_region_visible`、`recompute_regions`、`take_region_changes` 及视口尺寸/注册/锚点坐标解析接口。
- **明确不负责**：物理终端查询（由 `tg-service-terminal` 负责）、文本测量与断行算法、富文本解析、绘制缓冲、图层管理、终端输出。

### `tg-service-render`
- **类型**：service
- **路径**：crates/service/render
- **内部依赖**：`tg-core-style`、`tg-core-unicode`、`tg-service-canvas`、`tg-service-layer`、`tg-service-text-layout`
- **独立冒烟**：render_smoke
- **定位**：全引擎唯一权威绘制原语服务，面向 `LayerService` 与 `CanvasBuffer` 提供方向感知文本、排版行、字面量单行、填充矩形、边框与擦除落格。
- **核心公开能力**：`RenderService`、`BorderStyle`、`BorderCharacter`、`CustomBorder`、`BoxGridStyle`、`BoxGridGlyphs`、`BoxGridEdge`、`draw_text`、`draw_text_at`、`draw_styled_text`、`draw_layout_lines`、`draw_layout_lines_with_direction`、`draw_filled_rect`、`draw_filled_rect_styled`、`draw_border_rect`、`erase_rect` 及对称 `*_to_buffer`（含 `draw_layout_lines_to_buffer_with_direction`）入口。
- **明确不负责**：图层所有权、富文本语法解析本体、文本排版算法、宿主专属格式后门、帧合成与终端输出。

### `tg-service-effect`
- **类型**：service
- **路径**：crates/service/effect
- **内部依赖**：`tg-core-geometry`、`tg-core-random`、`tg-core-style`、`tg-core-unicode`、`tg-service-canvas`、`tg-service-layer`
- **独立冒烟**：effect_smoke
- **定位**：独立零 Lua 依赖的线性 `O(W×H)` 终端字符后处理与着色器引擎，统一采用裁切后区域本地坐标 `(lx, ly)/(u, v)` 与相对位移 `(dx, dy)`，提供 L1 零分配原位 Pass、L2 单快照空间 Pass 与 L3 编译型无循环 Cell Shader DSL/VM，供宿主 UI 与未来 Lua 共用。
- **核心公开能力**：`EffectService`（`apply_pass_to_buffer`/`apply_pipeline_to_buffer`/`apply_pass_to_layer`/`apply_pipeline_to_layer`/`compile_shader`/`run_shader_on_buffer`/`run_shader_on_layer`）、`EffectPipeline`、`EffectPass`（`Native`/`DiagonalNeon`/`CharMatrix`/`RowShift`/`ChromaticEdge`/`DistanceWave`/`SelectionReveal`/`ErrorCorruption`/`Shader`）、`EffectError`、`ShaderWorkBudget`、`NativeEffectPass`、`NativePattern`、`ShaderCellFilter`、`DiagonalNeonPass`、`CharMatrixPass`（含 `cell_refresh_range`）、`RowShiftPass`、`ChromaticEdgePass`（含 `run_overrides`）、`ChromaticPalette`、`DistanceWavePass`（两趟线性曼哈顿距离变换）、`SelectionBox`、`SelectionRevealPass`（含 `grid_color`/`template_grid`/`top_left_corner`/`bottom_right_corner`/`reveal_opacity_threshold`）、`CorruptionCommand`（含 `WindowBlock`/`BlueBlock`/`CellGlyph`/`SpanTint`/`RowFlicker`/`SegmentTint`/`Noise`/`Cross`/`Fragment`）、`ErrorCorruptionPass`、`CompiledCellShader`、`ShaderPass`、`ShaderUniforms`。
- **明确不负责**：时间轴插值与动画时钟（归 `tg-service-animation`）、Lua 脚本回调、图层树与布局管理、终端呈现。

### `tg-service-compositor`
- **类型**：service
- **路径**：crates/service/compositor
- **内部依赖**：`tg-core-geometry`、`tg-core-style`、`tg-core-unicode`、`tg-service-canvas`、`tg-service-layer`
- **独立冒烟**：compositor_smoke
- **定位**：全引擎唯一帧合成与跨层展平服务，负责多 band 抢占合成、单次弹窗捕获、分组/子树合成、子层展平与脏行位图计算。
- **核心公开能力**：`FrameCompositor`、`ComposedFrame`、`ComposedCell`、`compose`、`compose_with_popup_capture`、`compose_group`、`compose_layer_subtree`、`flatten_layer_into`、`dirty_rows`。
- **明确不负责**：文本排版、绘制原语、终端 ANSI 编码与设备写入、输入命中。

### `tg-service-presenter`
- **类型**：service
- **路径**：crates/service/presenter
- **内部依赖**：`tg-core-style`、`tg-service-terminal`
- **独立冒烟**：presenter_smoke
- **定位**：全引擎唯一差分终端 ANSI 呈现服务，负责脏行过滤、增量样式编码、CIEDE2000 256 色量化、无变更跳过与失败恢复重绘。
- **核心公开能力**：`FramePresenter`、`ComposedFrame`、`ComposedCell`、`new`、`request_render`、`present`、`present_with_dirty_rows`、`redraw_cached`、`present_to_writer`。
- **明确不负责**：画布缓冲、图层管理、帧合成、文本布局与终端模式生命周期。

### `tg-service-rich-text`
- **类型**：service
- **路径**：crates/service/rich_text
- **内部依赖**：`tg-core-cache`、`tg-core-input`、`tg-core-style`
- **独立冒烟**：rich_text_smoke
- **定位**：解析 Auto/Plain/Rich 文本、样式标签、参数与按键替换，并基于运行时内存缓存核提供模板与结果双层缓存，产出带样式文本段。
- **核心公开能力**：`RichTextService`、`TextMode`、`RichTextParams`、`RichTextCacheStats`、`parse`、`parse_mode`、`parse_mode_owned`、`visible_text`、`visible_text_mode`、`literal_markup`、`evict_cache_owner`、`cache_stats`、`from_key_actions`、`from_action_map`。
- **明确不负责**：文本换行/布局、单元格落格、颜色能力量化、终端输出、宿主专属模式判断。

### `tg-service-text-layout`
- **类型**：service
- **路径**：crates/service/text_layout
- **内部依赖**：`tg-core-cache`、`tg-core-unicode`、`tg-service-rich-text`
- **独立冒烟**：text_layout_smoke
- **定位**：消费富文本样式流与宽字符/BiDi 核，完成自动换行、逻辑与物理对齐、行内 RTL/BiDi 视觉重排与字符镜像、截断、溢出标记、宽高测量及基于运行时内存缓存核的有界布局缓存。
- **核心公开能力**：`DrawTextParams`（含 `text_direction`）、`LayoutLine`、`StyledGrapheme`、`TextAlign`（含 `Start`/`End`/`resolve`）、`TextWrapMode`、`TextDirection` 与 `TextMode` 重导出、`layout_text_lines`、`layout_text_lines_owned`、`layout_rich_text_segments`、`layout_rich_text_segments_owned`、`measure_draw_text`、`measure_draw_text_owned`、`measure_rich_text_segments`、`measure_rich_text_segments_owned`、`measure_lines`、`evict_cache_owner`、`cache_stats`。
- **明确不负责**：颜色标签解析本体、画布写入、终端呈现、宿主专属格式包装。

### `tg-service-code-highlight`
- **类型**：service
- **路径**：crates/service/code_highlight
- **内部依赖**：`tg-core-cache`、`tg-core-style`
- **独立冒烟**：code_highlight_smoke
- **定位**：按路径或语言整块解析源码 token 并返回高亮文本/主题，复用解析器并基于运行时内存缓存核做有界缓存。
- **核心公开能力**：`CodeHighlightService`、`CodeLanguage`、`CodeTokenKind`、`CodeHighlightToken`、`CodeHighlightTheme`、`highlight`、`highlight_owned`、`highlight_segments`、`highlight_segments_owned`、`evict_cache_owner`、`cache_stats`、`detect_language_from_path`。
- **明确不负责**：Markdown 布局、文件读取、编辑器交互。

### `tg-service-image`
- **类型**：service
- **路径**：crates/service/image
- **内部依赖**：`tg-core-atomic-fs`、`tg-core-version`、`tg-service-async`
- **独立冒烟**：image_smoke
- **定位**：将图片转换为终端富文本并维护带版本校验的磁盘缓存与异步转换任务。
- **核心公开能力**：`ImageService`、`ImageConvertParams`、`ImageConvertMode`、`ImageEvent`、`ImageTask`、`ImageErrorCode`。
- **明确不负责**：图片 UI 展示、缓存目录布局规则、终端绘制合成。

## 3.5 界面控件（6）

### `tg-service-hit-area`
- **类型**：service
- **路径**：crates/service/hit_area
- **内部依赖**：`tg-core-geometry`、`tg-core-input`、`tg-service-layer`
- **独立冒烟**：hit_area_smoke
- **定位**：三大组件底座之三——极简轻量的图层指针热区与交互状态机，直接读取 `LayerService` 裁剪矩形、`LayerPointerPolicy` 与权威 Z 序，支持按组自动阻挡隔离与 `consumed` 穿透契约，原生消费 `EventEnvelope<PointerEvent>`，零对象池与影子元数据。
- **核心公开能力**：`HitAreaId`、`HitAreaOptions`（`hover_move`/`drag`/`passthrough`）、`HitAreaEvent`（`HoverEnter`/`HoverMove`/`HoverLeave`/`Press`/`Hold`/`Drag`/`Release`/`Click`/`Scroll`）、`PointerDispatchOutcome`（`events`/`consumed`）、`HitAreaRegistry`（`new`/`create`/`remove`/`exists`/`set_options`/`options`/`set_blocker_group`/`blocker_group`/`begin_frame`/`register_rect`/`register_at`/`register_blocker`/`sync_layer_blockers`/`sync_all_layer_blockers`/`end_frame`/`dispatch_pointer`/`point_is_absorbed`/`handle_pointer`/`cancel_interactions`/`is_hovered`/`is_pressed`/`hovered_ids`/`pointer_position`/`local_pointer_position`/`registered_rect`）及几何/输入/图层（含 `LayerPointerPolicy`）类型便捷重导出。
- **明确不负责**：组件绘制与特效、键盘焦点导航、全局硬件输入采集、应用单元生命周期调度。

### `tg-service-ui`
- **类型**：service
- **路径**：crates/service/ui
- **内部依赖**：`tg-core-geometry`、`tg-core-input`、`tg-core-style`、`tg-core-ui-nav`、`tg-core-unicode`、`tg-service-animation`、`tg-service-effect`、`tg-service-hit-area`、`tg-service-layer`、`tg-service-layout`、`tg-service-popup`、`tg-service-render`、`tg-service-rich-text`、`tg-service-text-layout`
- **独立冒烟**：ui_smoke
- **定位**：新 `AppShell` 体系下的统一 UI 组件出入口与标准复合控件库，将图层切片、绘制与字符特效、时间域数值动画、图层鼠标热区、弹窗浮层与导航数学收口为统一每单元宿主协议，提供 LTR/RTL 全链路感知的页面骨架、菜单、轻控件、单多行文本输入、子切片滚动视口、数据表格与分页及弹窗浮层。
- **核心公开能力**：`UiHost`（`new`/`animations`/`hit_areas`/`update_animations`/`has_active_animations`/`begin_render`/`end_render`/`dispatch_pointer`/`point_is_absorbed`/`handle_pointer`/`cancel_interactions`）、`UiRenderContext`（含 `text_direction`、`ensure_primary_layer`/`clear_primary_layer`/`create_slice`/`create_slice_with_policy`/`ensure_child_slice`/`apply_effect_pass`/`apply_effect_pipeline`/`center_x`/`middle_y`/`resolve_x`）、`ChildSliceSpec`、`PageScaffold`（`PageScaffoldSpec`/`PageScaffoldLayout`/`PageScaffoldEvent`）、`MenuList`（`MenuListItem` 含 `rich_params`/`value`、`MenuListStyle` 含值切换箭头、`MenuListAlign::{Left,Center,Right,Start,End}`、`MenuListEvent::{Hovered,Activated,StepPrev,StepNext}`、`step_prev`/`step_next`）、`ProgressBar`（`ProgressBarStyle`/`ProgressFillOrigin`/`ProgressSegmentStyle`）、`ActionButton`/`ButtonRow`（`ActionButtonTone`/`ActionButtonStyle`/`ButtonRowEvent`）、`TabBar`（`TabBarItem`/`TabBarStyle`/`TabBarEvent`）、`TextInput`（`TextInputMode::{SingleLine,MultiLine}`、`TextInputOptions`/`TextInputStyle`/`TextInputAction`/`TextInputOutcome`，零剪贴板依赖）、`ScrollView`（`ScrollViewOptions`/`ScrollViewStyle`/`ScrollbarPolicy`/`ScrollbarVisibility`/`ScrollViewFrame`/`ScrollViewEvent`）、`DataTable`/`PaginationBar`（`ColumnWidth`/`TableOverflow`/`TableSelectionMode::{Row,Cell}`、`DataTableColumn`/`DataTableRow`/`DataTableStyle`/`DataTableEvent`/`PaginationBarStyle`/`PaginationBarEvent`）、`PopupOverlay`/`PopupInteraction` 及基础支柱重导出（含 `BorderStyle`/`EditCommand`/`LayerPointerPolicy`/`PointerDispatchOutcome`/`PopupDismissEvent`/`PopupId`/`PopupService`/`PopupSpec`/`PopupTone`/`RichTextParams`/`TextAlign`/`TextDirection`/`TextInputEvent`/`TextMode`/`TextWrapMode`）。
- **明确不负责**：应用路由与覆盖屏生命周期调度（归 `tg-service-app-shell`）、系统剪贴板访问（归 `tg-service-clipboard`，由调用方响应 `TextInputAction` 桥接）、具体页面业务逻辑与文案存储、旧 `UiObjectPool` 与 Lua VM。

### `tg-service-widget`
- **类型**：service
- **路径**：crates/service/widget
- **内部依赖**：`tg-core-cache`、`tg-core-input`、`tg-core-random`、`tg-core-style`、`tg-core-unicode`、`tg-service-animation`、`tg-service-canvas`、`tg-service-clipboard`、`tg-service-code-highlight`、`tg-service-layer`、`tg-service-layout`、`tg-service-render`、`tg-service-text-layout`、`tg-service-time`
- **独立冒烟**：link_smoke, markdown_smoke, progressbar_smoke, scrollbox_smoke, widget_smoke
- **定位**：聚合交互控件与表面组件（hitbox、input、link、markdown、scrollbox、slice、progressbar、table）、`UiObjectPool` 状态池与图层指针命中元数据，文档排版缓存复用运行时内存缓存核。
- **核心公开能力**：`UiObjectPool`、`LayerPointerMeta`、`set_layer_pointer_meta`、`layer_pointer_meta`、`layer_hit_rect`、`layer_hit_rect_at`、`HitAreaService`、`TextInputService`、`HyperlinkService`、`MarkdownService`、`ScrollBoxService`、`ScrollBoxWidget`、`SliceService`、`ProgressBarService`、`TableService`、`TableGrid`。
- **明确不负责**：系统默认程序打开链接（由 `tg-service-system-open` 负责）、宿主画布合成、终端呈现、应用页面导航、全局输入路由。

### `tg-service-popup`
- **类型**：service
- **路径**：crates/service/popup
- **内部依赖**：`tg-core-geometry`、`tg-core-style`、`tg-service-rich-text`、`tg-service-text-layout`
- **独立冒烟**：popup_smoke
- **定位**：调度多行自动测量边框、语义边框色、双开关覆盖优先级（`allow_preempted > preempt_current`）、方向化 BiDi 排版分页、去重、来源挂起、精准过期唤醒与防重叠定位的弹窗队列。
- **核心公开能力**：`PopupService`（含 `enqueue`/`update`/`update_with_viewport`/`next_deadline_in`/`dismiss`/`dismiss_id`/`dismiss_id_on`/`dismiss_by_key`/`layout`/`layout_with_direction`）、`PopupId`、`PopupSpec`（含 `new`/`info`/`warning`/`error`/`with_tone`/`with_border_color`/`with_duration`/`with_text_direction`/`with_preempt_current`/`with_allow_preempted`/`with_click_passthrough`/`with_dismiss_on`/`with_dismiss_event`/`with_dismiss_delay`）、`PopupTone`（`Default`/`Info`/`Warning`/`Error`）、`TextDirection`（重导出）、`PopupRequest`、`PopupLayout`（含 `click_passthrough`）、`PopupFrameLayout`、`PopupAnchor`、`PopupPriority`、`PopupDismissEvent`（`UiInput`/`ClickSelf`/`ClickOutside`/`MouseMove`/`KeyPress`）、`PopupEnqueueResult`、`PopupView`。
- **明确不负责**：直接绘制弹窗、弹窗图层提交、输入事件处理。

### `tg-service-animation`
- **类型**：service
- **路径**：crates/service/animation
- **内部依赖**：`tg-core-arena`、`tg-core-style`
- **独立冒烟**：animation_smoke
- **定位**：零画布/零线程的时间域数值插值与关键帧动画运行时，仅消费调用方推进的 `Duration`，提供严格轨道边界、显式填充模式、大步长有界多周期结算与活跃态查询。
- **核心公开能力**：`AnimationService`（含 `play`/`update`/`has_active`/`has_any_active`/`value_f64`/`value_i64`/`value_color`/`play_scalar_tween`/`play_color_tween`/`play_looping_phase`）、`AnimationObjects`、`AnimationFillMode`、`AnimationPlaybackOptions`（含 `fill_mode`/`with_fill_mode`）、`AnimationClip`、`AnimationHandle`、`AnimationId`、`AnimationBinding`、`AnimationEasing`、`AnimationClock`、`AnimationEvent`、`AnimationCallbackRequest`、`ParameterTrack`（含 `new_strict`/`sample_segment`）、`ParameterKeyframe`、`ParameterTrackValidationError`、`SampledParameterSegment`。
- **明确不负责**：UI 对象池、画布单元格后处理（归 `tg-service-effect`）、定时/异步线程（归 `tg-service-time`）、Lua 语法解析与控件绘制。

### `tg-service-copy-mode`
- **类型**：service
- **路径**：crates/service/copy_mode
- **内部依赖**：`tg-core-style`
- **独立冒烟**：copy_mode_smoke
- **定位**：冻结已呈现帧并提取选区纯文本或富文本。
- **核心公开能力**：`CopyModeService`、`CopyRect`、帧冻结/选区约束/文本与富文本提取方法。
- **明确不负责**：剪贴板写入、鼠标交互、终端输出、帧合成。

## 3.6 脚本运行时（4）

### `tg-service-app-shell`
- **类型**：service
- **路径**：crates/service/app_shell
- **内部依赖**：`tg-core-arena`、`tg-core-frame`、`tg-core-geometry`、`tg-core-input`、`tg-core-ui-nav`、`tg-service-action`、`tg-service-async`、`tg-service-frame`、`tg-service-input`、`tg-service-layer`、`tg-service-layout`
- **独立冒烟**：app_shell_smoke
- **定位**：全应用层一等公民统一生命周期与多区域动态调度服务，联动动态优先级遮蔽堆叠、动态动作作用域、绑定视口图层组、独立双时钟与异步任务自动回收，确保被覆盖屏遮住的活跃单元仍正常运行非阻断 `HandleEvent`/`Update`/`UpdateFrame` 且仅跳过不透明遮蔽下的 `Render`。
- **核心公开能力**：`AppShell`、`AppUnit`（`handle_event` 接收 `EventEnvelope<UnitEvent<E>>`）、`UnitId`、`UnitSpec`（含 `with_pointer_passthrough`/`with_observe_keys`）、`InputSubscription`（含 `pointer_passthrough`/`observe_keys`）、`UnitContext`（含只读 `layout()`、`layout_and_env_mut()`、`consume_pointer()`、`suppress_text_this_frame()` 及输入订阅与 `ime_lock` 接口）、`UnitEvent`（含 `FocusChanged` 与 `UnitKeyEvent`）、`UnitKeyEvent`、`UnitPointerEvent`、`UnitTarget`、`CursorAnchor`、`RenderSurface`（含 `layers()`/`layers_mut()`）、`ShellServices`、`StepOutcome`（含以单一有效焦点统一裁决的 `text_input_active`/`ime_locked` 与同帧文本抑制标记 `suppress_text_in_frame`）、`NavRepeater`、`TriggerRecorder`，支持 `sync_input_actions`（逐边沿坐标/序号/修饰键同步与主三键区域门控）、透明浮层指针穿透/吞噬与非抢占式按键观察、`focus_unit`、`focus_region`、`focused_region`、`cycle_focus_region`、`spawn_unit`、`despawn_unit`、`despawn_all`、`set_unit_priority`、`set_unit_occlusion`、`set_unit_region`、`push_route`、`pop_route`、`pop_route_keeping_root`、`replace_route`、`step_tick` 及 `EventEnvelope`/`ActionTransitionReason`/`ModifiersState`/`KeyState`/`InputBackendKind`/`EventSeq`/`InputService` 等核心类型重导出。
- **明确不负责**：声明式布局/数据绑定框架、具体页面业务逻辑与文案存储、控件绘制、Lua VM 与终端设备读写。

### `tg-service-frame`
- **类型**：service
- **路径**：crates/service/frame
- **内部依赖**：`tg-core-arena`、`tg-core-frame`
- **独立冒烟**：frame_service_smoke
- **定位**：多应用单元并发固定步长与动态帧率调度服务，统一管理玩家全局 FPS 上限、按单元独立时钟与脏重绘门控及精准唤醒截止时间。
- **核心公开能力**：`FrameService`、`FrameClockId`、`FrameStep`、`ClockTickPlan`、`TickPlan`、`new`、`set_global_fps_cap`、`global_fps_cap`、`register_clock`、`unregister_clock`、`contains_clock`、`clock_count`、`policy`、`set_policy`、`set_fixed_rate`、`reset_fixed_accumulator`、`set_target_fps`、`set_render_eligible`、`is_render_eligible`、`mark_dirty`、`mark_global_dirty`、`begin_tick`、`record_clock_frame`、`clock_fps`、`record_present`、`global_fps`、`present_frame_number`、`next_wakeup_deadline`，以及 `FixedRate`、`FixedStepOutcome`、`FrameTimingError`、`SessionTimingPolicy`、`TargetFps` 重导出。
- **明确不负责**：业务回调执行、线程休眠阻塞、画布合成/终端呈现、遮蔽关系裁决。

### `tg-service-lua`
- **类型**：service
- **路径**：crates/service/lua
- **内部依赖**：`tg-core-date`、`tg-core-input`、`tg-core-package-id`、`tg-core-random`、`tg-core-sandbox-path`、`tg-core-style`、`tg-core-unicode`、`tg-core-version`、`tg-service-animation`、`tg-service-async`、`tg-service-canvas`、`tg-service-clipboard`、`tg-service-code-highlight`、`tg-service-compositor`、`tg-service-file`、`tg-service-image`、`tg-service-input-method`、`tg-service-layer`、`tg-service-layout`、`tg-service-log`、`tg-service-package`、`tg-service-render`、`tg-service-rich-text`、`tg-service-system-open`、`tg-service-text-layout`、`tg-service-time`、`tg-service-widget`
- **独立冒烟**：lua_smoke, lua_effect_smoke, lua_async_smoke, lua_widget_input_smoke, lua_markdown_smoke, lua_scrollbox_smoke, lua_table_smoke, lua_timer_smoke, lua_input_smoke, lua_link_smoke, lua_hitbox_smoke, lua_progressbar_smoke, lua_clipboard_smoke, lua_date_smoke, lua_frame_smoke, lua_i18n_smoke, lua_ime_smoke, lua_animation_smoke, lua_best_save_smoke, lua_options_smoke, lua_official_tetris_smoke
- **定位**：Lua VM 会话装配、脚本库 API、事件 broker、对象池、预算/错误隔离与按图层绘制回放。
- **核心公开能力**：`LuaService`、`LuaSession`、`GameService`、`LuaApiContext`、Lua 库注册（draw/slice/effect/random/widget 等）、`LuaObjectPool`、绘制命令与事件类型、Shader/effect 回放接口。
- **明确不负责**：宿主主循环、应用页面导航、Lua 库之外的服务实现、外部资源部署。

### `tg-service-time`
- **类型**：service
- **路径**：crates/service/time
- **内部依赖**：`tg-service-async`
- **独立冒烟**：time_smoke
- **定位**：计时器、延迟、循环定时器、计划定时器、睡眠任务与回调请求的调度服务。
- **核心公开能力**：`TimeService`、`DelayTimerId`、`RepeatTimerId`、`ScheduledTimerId`、`DelayTimerOptions`、`RepeatTimerOptions`、`ScheduledTimerOptions`、`ScheduledTimerInfo`、`ScheduleError`、`SleepTask`、`TimeAsyncEvent`。
- **明确不负责**：系统墙钟/单调时钟核实现、UI 绘制、Lua 语法解析、异步线程池实现。

## 4. 维护与防漂移硬规则

1. 新建模块、开发新功能或引入依赖前，先按第 1、2 节查阅本目录，优先复用已有核与服务；确需新建时必须先完成归属判定（核 vs 服务双标准）。
2. 新增、删除、迁移或合并任何核/服务，立即同步更新本目录的模块清单、功能域速查表与对应标准卡片；保留互不重复的 6 大功能域覆盖。
3. 修改任何 crate 的公开能力或内部依赖时，同步更新对应卡片的“定位/核心公开能力/明确不负责/内部依赖/独立冒烟/路径/类型”字段。
4. 每次变更后运行 `python tools/check_capability_catalog.py`（可加 `--json`），必须得到 `PASS: 48 crates verified (16 core, 32 service), 0 drift.`；未通过不得提交。
5. 本目录的硬校验覆盖：清单 1:1 对齐、核层零内部依赖、内部依赖无环、目录依赖与实际 `Cargo.toml` 常规内部依赖一致、独立冒烟文件存在。
6. 模块迁移示例：`tg-service-random` 下沉为 `tg-core-random`（路径 `crates/core/random`，冒烟 `random_smoke`），使用方 `tg-service-lua` 与 `tg-service-widget` 的内部依赖必须写 `tg-core-random`；`tg-service-host-object` 撤并回宿主，不再列入 25 个服务。
7. 本目录不复制源码实现细节；需要详细边界、风险与整修建议时，查阅 `temp/stage3-audit/reports/` 下的阶段三审计报告与各 crate 自身冒烟/测试。

### 4.1 校验流程与失败处理

1. 运行 `python tools/check_capability_catalog.py`：脚本读取根 `Cargo.toml` 的 `[workspace].members`，扫描全部 `crates/core/*/Cargo.toml` 与 `crates/service/*/Cargo.toml`，并解析本文件 48 张标准卡片。
2. 校验顺序：清单 1:1 对齐与类型/路径匹配 → 核层零内部依赖 → 内部依赖无环（Kahn 拓扑排序）→ 卡片内部依赖集合与常规 `Cargo.toml` 内部依赖一致 → 独立冒烟文件存在。
3. 失败时脚本以非零退出码打印 `FAIL:` 汇总与逐项 drift 明细；按明细修正目录或 Cargo.toml 后重跑，禁止带漂移提交。
4. 成功时输出 `PASS: <N> crates verified (<C> core, <S> service), 0 drift.`；`--json` 可输出包含 `ok`、`drifts`、`topological_order` 等字段的机器可读结果。
5. 本次并行迁移窗口内，若 `tg-service-random` 尚未落盘为 `tg-core-random` 或 `tg-service-host-object` 尚未移除，脚本会如实拦截；迁移完成后必须重新校验到 0 漂移。

## 5. 审计证据索引

- 12 核 + 5 个底层零内部依赖服务（含 `random` 归属建议与 Top 5 缺陷）：`temp/stage3-audit/reports/track1_cores_and_base_services.md`。
- 21 个业务服务（含 `host_object` 撤并建议、`widget` 三原语整修建议）：`temp/stage3-audit/reports/track23_services_audit.md`。
- Lua 会话/API/对象池/Shader 预算与来源投影：`temp/stage3-audit/reports/track4_lua_hub_audit.md`。
- 结构基线数据（39 个历史 crate 的依赖、行数与零外部引用候选）：`temp/stage3-audit/ground_truth_crates.json`。
- 本目录以当前 48 模块结构为准；上述审计报告保留历史基线证据，整修时以本目录 + 校验脚本 + 实际 Cargo.toml 为准。
