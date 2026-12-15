/** Official TUI GAME lifecycle callback names (see `format/LIFECYCLE.md`). */
export type LifecycleCallbackName =
  | "Init"
  | "HandleEvent"
  | "Update"
  | "UpdateFrame"
  | "Render"
  | "SaveGame"
  | "SaveBest";

export type CallbackReturnMode = "ignored" | "save-game" | "save-best";

/** Declarative signature & return-value specification for one lifecycle callback. */
export interface LifecycleCallbackSpec {
  readonly name: LifecycleCallbackName;
  /** Canonical parameter names passed by the engine. */
  readonly params: readonly string[];
  /** Return-value semantics enforced by the engine. */
  readonly returnMode: CallbackReturnMode;
  /** Short Chinese summary used in completion snippets. */
  readonly summary: string;
}

/** Complete specification table for all 7 lifecycle callbacks in `format/LIFECYCLE.md`. */
export const LIFECYCLE_CALLBACK_SPECS: Readonly<Record<LifecycleCallbackName, LifecycleCallbackSpec>> =
  Object.freeze({
    Init: {
      name: "Init",
      params: ["ctx"],
      returnMode: "ignored",
      summary: "初始化脚本状态（接收启动上下文表 ctx）",
    },
    HandleEvent: {
      name: "HandleEvent",
      params: ["event"],
      returnMode: "ignored",
      summary: "接收并处理引擎投递的事件表 event",
    },
    Update: {
      name: "Update",
      params: ["dt"],
      returnMode: "ignored",
      summary: "按固定 60 Hz 步长更新确定性逻辑（接收步长秒数 dt）",
    },
    UpdateFrame: {
      name: "UpdateFrame",
      params: ["dt", "alpha"],
      returnMode: "ignored",
      summary: "按真实帧间隔 dt 与插值进度 alpha 更新画面状态",
    },
    Render: {
      name: "Render",
      params: [],
      returnMode: "ignored",
      summary: "提交当前可见画面的绘制命令（无参数）",
    },
    SaveGame: {
      name: "SaveGame",
      params: [],
      returnMode: "save-game",
      summary: "返回可 JSON 序列化的非 nil 存档数据（需 game.json 启用 save_game）",
    },
    SaveBest: {
      name: "SaveBest",
      params: [],
      returnMode: "save-best",
      summary: "返回包含 best_string 字段的最佳记录对象表（需 game.json 启用 best_score.enable）",
    },
  });

export const ALL_LIFECYCLE_CALLBACK_NAMES: readonly LifecycleCallbackName[] = Object.freeze([
  "Init",
  "HandleEvent",
  "Update",
  "UpdateFrame",
  "Render",
  "SaveGame",
  "SaveBest",
]);

const CALLBACK_NAME_SET = new Set<string>(ALL_LIFECYCLE_CALLBACK_NAMES);

export function isLifecycleCallbackName(name: string): name is LifecycleCallbackName {
  return CALLBACK_NAME_SET.has(name);
}

/**
 * All Lua API methods that submit frame drawing commands (verified against
 * `crates/service/lua/src/api/libraries/` `enqueue_draw` / `effect::enqueue`).
 *
 * Object management methods (`create`, `set`, `delete`, `scroll`, etc.) are intentionally
 * excluded because they are legitimately called during `Init`, `HandleEvent`, and `Update`.
 */
export const DRAW_SUBMISSION_APIS: ReadonlySet<string> = new Set<string>([
  // draw library
  "draw.text",
  "draw.fill_rect",
  "draw.stroke_rect",
  "draw.erase_rect",
  // slice library
  "slice.draw",
  // effect library
  "effect.effect",
  "effect.apply",
  // widget.* libraries
  "widget.hitbox.draw",
  "widget.input.draw",
  "widget.link.draw",
  "widget.markdown.draw",
  "widget.progressbar.draw",
  "widget.scrollbox.draw",
  "widget.table.draw",
]);

/**
 * APIs forbidden inside specific lifecycle callbacks (see `format/LIFECYCLE.md`,
 * `format/SAFE.md`, `crates/service/lua/src/api/libraries/game.rs`, and `frame.rs`).
 */
export const PHASE_FORBIDDEN_APIS: Readonly<
  Partial<Record<LifecycleCallbackName, ReadonlySet<string>>>
> = Object.freeze({
  Init: new Set(["game.exit_game"]),
  SaveGame: new Set([
    "game.exit_game",
    "game.save_game",
    "frame.set_target_fps",
    "frame.reset_target_fps",
  ]),
  SaveBest: new Set([
    "game.exit_game",
    "game.save_best",
    "frame.set_target_fps",
    "frame.reset_target_fps",
  ]),
});

/**
 * APIs that require an active callback and raise `E_PHASE` when invoked during top-level
 * script loading (`LuaCallPhase::Loading` / `Idle`), verified from `debug.rs` & `frame.rs`.
 */
export const ACTIVE_CALLBACK_REQUIRED_APIS: ReadonlySet<string> = new Set<string>([
  "debug.get_callback_time",
  "debug.get_callback_time_limit",
  "debug.get_callback_instructions",
  "debug.get_callback_instruction_limit",
  "frame.set_target_fps",
  "frame.reset_target_fps",
  "frame.get_target_fps",
  "frame.get_effective_fps_limit",
  "frame.get_fps",
]);

/** APIs forbidden inside `effect` shader `process` callbacks (verified from `frame.rs`). */
export const EFFECT_SHADER_FORBIDDEN_APIS: ReadonlySet<string> = new Set<string>([
  "frame.set_target_fps",
  "frame.reset_target_fps",
]);

/**
 * All Lua APIs restricted exclusively to game sessions (`require_game` in Rust
 * `crates/service/lua/src/api/libraries/`), disallowed in screensaver packages.
 */
export const GAME_ONLY_APIS: ReadonlySet<string> = new Set<string>([
  // game library
  "game.exit_game",
  "game.save_game",
  "game.save_best",
  // events library
  "events.skip_actions",
  "events.clear_actions",
  "events.enable_focus_release_events",
  "events.disable_focus_release_events",
  // keyboard library
  "keyboard.enable_action_event",
  "keyboard.disable_action_event",
  "keyboard.enable_key_event",
  "keyboard.disable_key_event",
  // mouse library
  "mouse.enable_mouse_event",
  "mouse.disable_mouse_event",
  // ime library
  "ime.write_clipboard",
  "ime.lock",
  "ime.unlock",
  "ime.enable_input_event",
  "ime.disable_input_event",
  // file write/dir/remove operations (file.read & file.exists remain allowed)
  "file.write",
  "file.create_dir",
  "file.remove",
  "file.list_dir",
]);

/** Union of all APIs that have any callback-phase or session-type restriction. */
export const PHASE_TRACKED_APIS: ReadonlySet<string> = new Set<string>([
  ...GAME_ONLY_APIS,
  ...ACTIVE_CALLBACK_REQUIRED_APIS,
  ...EFFECT_SHADER_FORBIDDEN_APIS,
]);
