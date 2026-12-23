# TUI GAME — Agent Guide

适配终端的 Rust + Lua 游戏引擎，支持 Lua 脚本驱动游戏与屏保，面向 Windows、Linux 和 macOS。

本文件约束后续开发、文档与审查。目录现状不代表所有实现已满足约束；修改时按当前任务逐块落实，不自行扩大为全仓库迁移。

## 项目结构与运行路径

```text
src/host_engine/
├── boot/          # Startup lifecycle
├── runtime/       # Runtime lifecycle entry points
├── shutdown/      # Shutdown lifecycle
├── app/           # Application state and business orchestration
├── ui/            # Application presentation
├── core/          # Host lifecycle helpers and core re-exports
└── services/      # Host service adapters and re-exports

crates/
├── core/          # Independent core crates
└── service/       # Service crates
```

核与服务的功能实现必须放在 `crates/core/<name>/` 与 `crates/service/<name>/`，作为 Cargo workspace 成员。`src/host_engine/core/`、`src/host_engine/services/` 用于宿主辅助、适配与重导出，不作为可独立运行的核、服务实现目录。

上线目录：

```text
[root]
├── tg             # Executable (tg.exe on Windows)
├── system/        # External tools, dependencies and configuration
├── assets/        # Official fonts, languages and images
├── data/          # Player settings, saves, logs and cache
└── scripts/       # Official games, screensavers and their assets
```

所有产品路径、资源加载和模块导入都以上线目录为基准，通过现有部署根目录机制定位。禁止硬编码仓库位置、worktree 路径或测试目录。开发环境只提供测试环境，不能改变线上路径语义。

实机测试目录：`E:\Code\tg-test\`。实验、审计报告与源码研究可放在 `temp/`，不得让正式实现依赖该目录。

## 四层架构

| 层     | 职责                                                                                | 边界                                                                                       |
| ------ | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| 主循环 | 管理 `boot → runtime → shutdown` 生命周期；创建、传入和回收应用所需的服务及运行资源 | 只做阶段调度、初始化与退出编排；不实现具体功能的业务规则                                   |
| 应用层 | 对接主循环、核与服务；管理应用状态、事件路由、页面与覆盖屏流程，执行实际业务编排    | 将具体功能交给核与服务；不反向调用生命周期阶段来实现业务                                   |
| 核     | 提供完整、独立的底层功能，是服务的基础；可以存在多个核                              | 不依赖任何其他项目内部 crate，包括其他核、服务、应用或宿主；允许标准库及必要的第三方基础库 |
| 服务层 | 基于核及必要的其他服务实现具体功能，向应用层提供可调用的接口                        | 不依赖应用层或主循环；不读取宿主全局状态来完成自身功能                                     |

应用层负责“何时调用、如何组合、状态如何流转”；核与服务负责各自功能的规则、算法和执行。不要将功能实现堆入主循环，也不要让服务接管整套应用流程。

### 核 vs 服务双标准

- **依赖硬约束**：核严格零内部依赖，`crates/core/*/Cargo.toml` 的常规 `[dependencies]` 不得包含任何项目内部 `path =` 依赖，仅允许标准库及必要的第三方基础库；服务允许依赖核与其他服务，且允许自身零内部依赖。
- **运行性质分水岭**：核不持有硬件设备、不拉起常驻后台线程、无引擎启停回收周期，只提供纯基础模型、规则或算法；服务接管系统设备、常驻线程或终端/剪贴板/输入法等资源，或提供完整的领域运行时状态与能力。
- 零内部依赖是核的**必要条件而非充分条件**；接管系统设备、常驻线程或启停生命周期的模块即使零内部依赖仍属服务。
- 模块归属、公开能力与复用入口以 [核与服务能力记忆目录](plan/CAPABILITY_CATALOG.md) 为唯一权威；新建或调整模块前先查阅目录。

### 依赖、单向分层与统一出入口

- **严格自底向上单向分层**：主循环装配服务并管理生命周期；应用层调用核与服务；服务调用核与更底层服务。对下层服务而言，上层服务本质上就是应用方——**禁止下层为迁就上层或宿主留特例后门、塞兼容包装或引入反向依赖**。
- **统一权威出入口**：同一领域能力必须在对应层次收口为唯一权威入口，禁止在多个服务上暴露功能重叠的多头入口或无信息量的跨层薄转发（例如：样式解析只归富文本、宽字符与位置排布只归排版、视口坐标只归布局、图层与单元格存储只归画布、落格只归统一绘制原语）。
- **服务依赖无环**：服务间依赖保持单向且 Cargo crate 依赖图必须严格无环。优先通过应用层编排、现有接口或事件交接解决协作需求，不为消除一条依赖引入无用抽象。确实需要少量运行时双向交互时，必须记录必要性、数据与资源归属、初始化和退出顺序，并验证无递归失控、死锁或资源泄漏。
- **生命周期阶段隔离**：`boot`、`runtime`、`shutdown` 各自负责本阶段，不相互调用业务实现或依赖另一阶段的私有状态。跨阶段数据通过明确的应用状态或服务实例传递。
- **UI 边界**：UI 属于应用展示职责。展示内容和交互流程由应用决定；画布、布局、渲染、控件等通用功能使用已有核与服务。
- 调整依赖前检查调用方与 `Cargo.toml`，不得通过路径导入宿主源码等方式绕过分层。

### 两类缓存边界

- **运行时内存缓存**：高频重复、输入决定输出的纯计算派生数据（如富文本解析、文本排版、代码高亮、文档布局等），统一复用 `tg-core-cache`（条数与字节双上限、冷热分区动态淘汰抗冲刷、支持按归属/会话整批回收）；禁止各服务各自手写散装内存淘汰队列，禁止在核内拉后台清理线程。
- **长期本地持久缓存**：需跨重启复用的磁盘产物（如图片转字符缓存）统一落盘于上线目录 `data/cache/`，结合原子写盘与格式版本号校验，由存储服务与玩家清理入口管理，与运行时内存缓存严格分家。

## 标准开发与评审流程

开发新模块、重塑核心服务或做较大架构改动时，一律遵守以下顺序：

1. **先评审设计，再写代码**：新增或重塑任何核/服务前，必须先明确并确认四件事——① 解决什么本质问题；② 负责什么与坚决不负责什么；③ 在分层中的单向依赖位置与统一出入口；④ 面向未来的扩展线路。未确认设计前不先斩后奏，不为单一方法随意扩张模块。
2. **自底向上逐层落地**：先做稳底层核与基础服务并通过其独立验收，再让上层服务与应用层向新底座对齐，绝不倒逼下层妥协。
3. **优先复用**：新建模块或引入依赖前，必须先查阅 [核与服务能力记忆目录](plan/CAPABILITY_CATALOG.md)，优先复用已有核与服务及标准库/成熟算法；只有现有实现明确无法支撑需求时才改造或自建。
4. **以当前需求为边界**：只实现当前确认所需内容，不为未经确认的假想需求提前堆框架；遇到归属、边界或需求不确定时立即暂停提问（说明现象、上下文、倾向方案及理由）。已确认的需求与授权不重复询问。
5. **性能改动必须基准先行**：涉及渲染、排版、脚本执行或主循环的性能优化，先在发布版采集可复现基线（耗时、内存分配量、输出校验和），优化后同参复测并确保输出逐位等价，禁止凭感觉盲改。
6. **处理实际边界与提交前精简**：安全边界、用户数据完整性、终端恢复和跨平台资源释放必须处理；极低概率且不影响安全的边界不过度设计。提交前清理重复分支、重复转换、无意义包装和可合并状态，但不得损害命名、错误上下文与可测试性。
7. **能力目录同步**：新增、删除、迁移或调整任何核/服务的公开能力、依赖、归属或冒烟入口时，必须同步更新 `plan/CAPABILITY_CATALOG.md`，并运行 `python tools/check_capability_catalog.py` 验证 0 漂移；未通过校验不得提交。

## 核与服务的独立验收

每个核与服务必须在基础运行环境和必要依赖齐备时，能够脱离完整宿主程序独立运行，并通过冒烟测试。

1. 为 crate 保留或补充最小可运行入口，优先复用已有 `examples/*_smoke.rs`。入口从该 crate 的公开 API 创建实例，执行一条完整的主要功能路径，并用断言检查实际结果。
2. 核仅需基础运行环境及自身允许的第三方库；服务可以显式构造所需核、其他服务和外部资源。禁止通过启动完整游戏引擎、读取应用单例或调用生命周期阶段来完成冒烟测试。
3. 写明运行命令、所需 feature、资源、环境变量以及终端、外部工具等前提。测试资源遵循上线目录结构；独立测试可使用显式传入的临时部署根目录。
4. 冒烟入口必须实际执行。`cargo check`、交叉编译或测试入口仅能编译，都不能替代运行通过。缺少设备或平台时说明未覆盖部分，不标记为已验收。
5. 根据改动验证主要成功路径及相关失败路径；涉及文件、线程、子进程或设备时，检查失败与取消后的清理。替身测试可以验证逻辑，但不能冒充设备或平台实测。
6. 修改 crate 的接口、依赖或生命周期时，先通过其独立测试与冒烟，再验证受影响的应用链路。

以下是已有入口的运行示例；其他 crate 使用自己的实际包名和 example 名称：

```powershell
cargo test -p tg-core-style --locked
cargo run -p tg-core-style --example style_smoke --locked
cargo test -p tg-service-canvas --locked
cargo run -p tg-service-canvas --example canvas_smoke --locked
```

## 构建产物与磁盘占用

`target/` 是本机构建缓存，不进入版本库、备份或迁移，但必须保持可控。

- dev profile 固定为 `debug = "line-tables-only"` 且 `incremental = false`（见根 `Cargo.toml`）。前者避免每个调试二进制膨胀到数百 MB，后者避免每个构建配置生成一份增量会话目录。不要为局部提速长期改回，临时调整后必须恢复。
- 构建入口保持统一：日常使用 `cargo build --workspace --locked`、`cargo test --workspace --locked`。零散 `-p`、额外 `--features`、build/test/check 混用会让同一 crate 产生多份不同 hash 的产物，且 Cargo 不会自动回收。
- 依赖升级、`Cargo.lock` 或 profile 变化会产生新的 artifact hash，旧产物不会被自动删除。`target/` 明显增长（例如超过 20 GB）时，先确认没有 cargo/rustc 进程，再执行 `cargo clean` 重编。
- 排查占用先看 `target/debug/deps`、`target/debug/examples`、`target/debug/incremental`；`target/release` 通常保留用于部署验证。
- 每个 git worktree 有独立的 `target/`；不要在 `temp/` 下的临时 worktree 中长期构建。

## 多智能体协作与任务调度

多智能体分工、权限边界、子代理限制与异常回执机制见 [多智能体协作协议](plan/PROTOCOL.md)；Git 提交与分支操作见 [Git 任务指南](plan/GIT_TASK_GUIDE.md)。

## 面向开发者与用户的文档规范（`dev_docs/`）

面向玩家与 Lua 开发者编写中文文档时，严格遵守以下红线（与源码英文注释规范分离）：

- **首发前零历史原则**：v1.0 正式发布前，文档只描述当前唯一正确用法；**严禁出现**“旧版”“原方法”“迁移说明”“已改为”“已替换为”“兼容之前版本”等历史变迁表述。
- **零废话原则**：只保留调用方仅凭名称与参数表无法自行推断的行为、限制或反直觉边界；严禁擅自增补套话、重复解释或无信息量的“额外说明”小节。
- **三目录职责严格分离，禁止串台**：
  - `education/`（教程）：只讲白话、场景与最小上手步骤，隐藏非必要的底层概念；
  - `api/`（接口参考）：同类型条目格式 100% 统一、极度精简（一句用途 + 参数/返回表 + 最小可运行示例 + 仅写反直觉边界），不做教学展开；
  - `format/`（规范与协议）：唯一集中承载专业术语、数据契约、格式定义与系统边界的目录。
- **先定样板再批量写**：批量新建或重写开发文档前，先以统一模板与样板对齐结构、表格格式与用词，再按模板严格执行，不放任自由发挥。
- **无源码实现泄漏**：面向开发者与玩家的文档不得泄漏内部 Rust 实现细节、源码路径或宿主私有机制。

## 可读性与命名

- 命名必须语义清晰、符合规范，让读者能判断对象含义、单位和职责。避免含义不明的缩写和临时变量。
- 链式调用是否拆分，以“给中间结果命名后，下一步是否更清晰”为标准；不要机械地将每一步拆成变量，也不要保留难以理解的长链。
- 只为消除重复，或为难以理解的逻辑赋予有信息量的名字而封装。单次使用不一定禁止，但禁止没有信息量、仅转发或仅为缩短文件的封装。主循环的阶段入口属于明确的架构职责。
- 拆分承担多个独立职责的函数时，每个部分应有清晰含义并便于验证；不要产生只能不断跳转才能理解的调用链。
- 可读性优先于压缩代码量和不必要的优化。

### Rust 命名规范

| 规则                                     | 使用对象                            | 示例                                |
| ---------------------------------------- | ----------------------------------- | ----------------------------------- |
| `snake_case`：小写，下划线分隔           | 变量、函数、方法、模块、文件名、宏  | `user_age`、`get_name`、`net_utils` |
| `SCREAMING_SNAKE_CASE`：大写，下划线分隔 | 常量、静态变量                      | `MAX_SIZE`                          |
| `UpperCamelCase`：单词首字母大写         | 类型、结构体、枚举、trait、枚举变体 | `HttpClient`、`Color::Red`          |
| `UpperCamelCase`                         | 泛型类型参数                        | `T`、`Item`                         |
| 简短小写字母                             | 生命周期参数                        | `'a`、`'ctx`                        |

## 英文注释与统一文档结构

源码中的普通注释、文档注释和示例注释全部使用英文。本指南及面向用户的中文文档不受此限制。注释解释必要的行为、约束和原因，不重复逐行翻译代码。

新增或修改接口时同步维护文档；不借当前任务批量重写无关代码。公开 API 应有文档；内部代码在逻辑、边界或调用前提不明显时补充说明。

### 函数与方法

按下表顺序组织文档，仅加入适用部分；不要为了凑结构添加空标题或无信息量描述。

| 部分          | 统一写法                                                                                                     |
| ------------- | ------------------------------------------------------------------------------------------------------------ |
| 首行摘要      | 用祈使句直接描述行为，如 `Return the length of the buffer.`；禁止 `This function...` 或 `A function that...` |
| 详细描述      | 按需要解释行为、原理、边界与调用前提；返回值含义统一写在摘要或正文中，不机械添加 `# Returns`                 |
| `# Arguments` | 有三个及以上显式参数时使用，不计 `self`；每项写为 ``* `name` - Description.``                                |
| `# Errors`    | 返回 `Result` 时必须写，说明实际错误条件与对应错误；不要只写“可能失败”                                       |
| `# Panics`    | 可能 panic 时写明触发条件；没有则省略                                                                        |
| `# Safety`    | `unsafe fn` 必须写，明确调用者应保证的前提，不能只重复函数行为                                               |
| `# Examples`  | 公开 API 强烈建议提供使用示例；用 `rust` 代码块，示例必须可编译、可运行并验证关键结果                        |

以下示例展示摘要、返回值说明、参数和错误结构：

```rust
/// Return the exclusive end of a range within the given limit.
///
/// The returned index equals `start + length` and never exceeds `limit`.
///
/// # Arguments
///
/// * `start` - The first index of the range.
/// * `length` - The number of elements in the range.
/// * `limit` - The maximum allowed exclusive end.
///
/// # Errors
///
/// Return an error if the addition overflows or the end exceeds `limit`.
pub fn checked_end(start: usize, length: usize, limit: usize) -> Result<usize, &'static str> {
    let end = start.checked_add(length).ok_or("range overflow")?;
    if end > limit {
        return Err("range exceeds limit");
    }
    Ok(end)
}
```

### 结构体与枚举

首行说明类型“是什么”，后续按需解释语义、约束或生命周期。结构体用 `# Fields` 描述字段含义；公开字段同时提供字段上的 `///`，便于单独查阅，避免重复展开同一说明。

```rust
/// A rectangular size measured in terminal cells.
///
/// # Fields
///
/// * `width` - The number of columns.
/// * `height` - The number of rows.
pub struct Size {
    /// The number of columns.
    pub width: u16,
    /// The number of rows.
    pub height: u16,
}
```

枚举的每个变体直接在声明上方写 `///`，不使用 `# Fields`。带数据的变体应说明数据含义。trait 文档说明用途与实现者必须遵守的契约；方法按函数规则书写。

### 模块与 crate

`lib.rs`、`mod.rs` 文件开头使用 `//!` 写模块或 crate 文档，不能用 `///` 代替。先写一句摘要，再按需说明用途、边界和示例：

````rust
//! Terminal text styling primitives.
//!
//! Use these types to describe colors and text styles for terminal cells.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_style::{TextStyle, parse_text_color};
//!
//! let color = parse_text_color("#ff8000").expect("valid RGB color");
//! let mut style = TextStyle::default();
//! style.set_foreground(color);
//! assert!(style.enable_style("bold"));
//! ```
````

### rustdoc 与验证

- 特殊 section 使用一级 Markdown 标题，如 `# Errors`、`# Safety`，不得改成二级或更深标题。
- 引用项目中的类型、函数和方法使用 rustdoc 链接，如 ``[`TextStyle`]``、``[`TextStyle::set_foreground`]``，并确认链接目标有效。
- 示例使用真实 crate 路径与 API，不留无法执行的占位符。需要辅助初始化时可用 rustdoc 的隐藏行，但不能掩盖示例实际依赖。
- 文档注释随代码一起验证：`cargo test -p <package> --locked`；需要单独核对 doctest 时运行 `cargo test -p <package> --doc --locked`。不要通过 `ignore` 或 `no_run` 掩盖本应可执行的示例；确需运行环境的示例应说明限制，并有实际运行验收。
- 提交代码前运行 `cargo fmt --all --check`，完成受影响 crate 的测试、文档测试和独立冒烟，并检查受影响的应用链路。仅修改指南等非代码文档时，核对格式、路径及命令即可，无需重跑无关测试。
