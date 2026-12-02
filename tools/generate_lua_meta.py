#!/usr/bin/env python3
"""Generate LuaLS (LuaCATS) meta library files for TUI GAME from dev_docs/zh_cn/api/*.md."""

from __future__ import annotations

import argparse
import os
import re
from dataclasses import dataclass, field
from pathlib import Path

LUA_KEYWORDS = {
    "and", "break", "do", "else", "elseif", "end", "false", "for",
    "function", "goto", "if", "in", "local", "nil", "not", "or",
    "repeat", "return", "then", "true", "until", "while",
}

SKIP_FILES = {
    "api文档格式规范.md",
    "audio.md",
    "http.md",
    "lifecycle.md",
}

# Constants that exist in Rust bindings as aliases or with special Lua value types
CONST_TYPE_OVERRIDES: dict[str, str] = {
    "align": "string",
    "animation": "string",
    "char": "table",
    "color": "string",
    "date": "string",
    "debug": "string",
    "effect": "string",
    "file": "string",
    "image": "string",
    "input": "string",
    "math": "number",
    "random": "string",
    "scrollbox": "string",
    "string": "string",
}

EXTRA_CONSTANTS: dict[str, list[tuple[str, str, str, str]]] = {
    "color": [
        ("GREY", "灰色（`color.GRAY` 别名）。", '"gray"', "tg.const.color"),
        ("BRIGHT_GREY", "亮灰（`color.BRIGHT_GRAY` 别名）。", '"bright_gray"', "tg.const.color"),
    ],
    "math": [
        ("INFINITE", "正无穷（`math.POSITIVE_INFINITE` 别名）。", "inf", "tg.const.math"),
    ],
}

# Libraries whose global functions also exist as top-level globals
GLOBAL_BASE_METHODS = [
    "ipairs", "pairs", "next", "select",
    "rawequal", "rawget", "rawset", "rawlen",
    "tonumber", "tostring", "type",
    "setmetatable", "getmetatable",
]


@dataclass
class ParamSpec:
    name: str
    raw_type: str
    description: str
    default: str | None = None


@dataclass
class ReturnSpec:
    name: str | None
    raw_type: str
    description: str


@dataclass
class ReturnBranch:
    condition: str | None
    values: list[ReturnSpec] = field(default_factory=list)


@dataclass
class ConstantSpec:
    name: str
    summary: str
    value: str | None = None
    usable_in: list[str] = field(default_factory=list)


@dataclass
class MethodSpec:
    name: str
    summary: str
    required: list[ParamSpec] = field(default_factory=list)
    optional: list[ParamSpec] = field(default_factory=list)
    returns: list[ReturnBranch] = field(default_factory=list)
    redirect: str | None = None
    restrictions: list[str] = field(default_factory=list)


@dataclass
class LibraryDoc:
    lib_name: str
    rel_path: str
    summary: str
    constants: list[ConstantSpec] = field(default_factory=list)
    methods: list[MethodSpec] = field(default_factory=list)


def strip_md_ticks(text: str) -> str:
    text = text.strip()
    if len(text) >= 2 and text.startswith("`") and text.endswith("`"):
        return text[1:-1].strip()
    return text


def parse_md_table(lines: list[str]) -> list[list[str]]:
    rows: list[list[str]] = []
    for line in lines:
        s = line.strip()
        if not s.startswith("|"):
            continue
        cells = [c.strip() for c in s.strip("|").split("|")]
        if all(re.fullmatch(r":?-{2,}:?", c.replace(" ", "")) for c in cells if c):
            continue
        rows.append(cells)
    return rows


def map_type_token(token: str) -> str:
    t = token.strip()
    if not t:
        return "any"
    if t.endswith("..."):
        t = t[:-3].strip()
    # Exact string literal in backticks e.g. `"#"` or `"integer"`
    m = re.fullmatch(r'`("[^"]*"|\'[^\']*\')`', t)
    if m:
        return m.group(1)
    m2 = re.fullmatch(r'("[^"]*"|\'[^\']*\')', t)
    if m2:
        return m2.group(1)
    t_clean = strip_md_ticks(t)
    if t_clean in ("string", "integer", "number", "boolean", "table", "function", "nil", "any"):
        return t_clean
    if t_clean == "float":
        return "number"
    if t_clean.startswith("const-"):
        suffix = t_clean[len("const-"):].replace("-", "_")
        if suffix in CONST_TYPE_OVERRIDES:
            return f"tg.const.{suffix}"
        return "any"
    return "any"


def map_type_expr(raw_type: str) -> tuple[str, bool]:
    is_vararg = raw_type.strip().endswith("...")
    parts = [p.strip() for p in re.split(r"\s*/\s*", raw_type.strip()) if p.strip()]
    mapped: list[str] = []
    for p in parts:
        mt = map_type_token(p)
        if mt not in mapped:
            mapped.append(mt)
    if not mapped:
        return "any", is_vararg
    if "any" in mapped and len(mapped) > 1:
        # Preserve explicit nil if present alongside any
        if "nil" in mapped:
            return "any|nil", is_vararg
        return "any", is_vararg
    return "|".join(mapped), is_vararg


def pascal_case(name: str) -> str:
    parts = re.split(r"[._-]+", name)
    return "".join(p[:1].upper() + p[1:] for p in parts if p)


def format_field_key(name: str) -> str:
    if name in LUA_KEYWORDS or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name):
        return f'["{name}"]'
    return name


def split_sections(text: str, prefix: str) -> list[tuple[str, str]]:
    pattern = re.compile(rf"^{re.escape(prefix)}\s+(.+)$", re.MULTILINE)
    matches = list(pattern.finditer(text))
    result: list[tuple[str, str]] = []
    for idx, m in enumerate(matches):
        title = m.group(1).strip()
        start = m.end()
        end = matches[idx + 1].start() if idx + 1 < len(matches) else len(text)
        result.append((title, text[start:end].strip()))
    return result


def extract_first_paragraph(body: str) -> str:
    lines: list[str] = []
    for line in body.splitlines():
        s = line.strip()
        if not s:
            if lines:
                break
            continue
        if s.startswith(("#", ">", "---", "```", "|", "- ")):
            if lines:
                break
            continue
        lines.append(s)
    return " ".join(lines).strip()


def extract_code_block(body: str) -> str | None:
    m = re.search(r"```[a-zA-Z0-9_-]*\n(.*?)\n```", body, re.DOTALL)
    if m:
        return m.group(1).strip()
    return None


def parse_return_section(body: str) -> list[ReturnBranch]:
    if not body or body.startswith("无返回值") or body.startswith("无。"):
        return []
    branches: list[ReturnBranch] = []
    current_cond: str | None = None
    table_buf: list[str] = []

    def flush() -> None:
        nonlocal table_buf
        if not table_buf:
            return
        rows = parse_md_table(table_buf)
        table_buf = []
        if len(rows) < 2:
            return
        header = [h.strip() for h in rows[0]]
        has_name = header[0] == "值名"
        specs: list[ReturnSpec] = []
        for row in rows[1:]:
            if has_name and len(row) >= 3:
                specs.append(ReturnSpec(
                    name=strip_md_ticks(row[0]),
                    raw_type=row[1].strip(),
                    description=row[2].strip(),
                ))
            elif not has_name and len(row) >= 2:
                specs.append(ReturnSpec(
                    name=None,
                    raw_type=row[0].strip(),
                    description=row[1].strip(),
                ))
        if specs:
            branches.append(ReturnBranch(condition=current_cond, values=specs))

    for line in body.splitlines():
        s = line.strip()
        if s.startswith("|"):
            table_buf.append(line)
        else:
            flush()
            m = re.match(r"^\*\*(.+?)\*\*", s)
            if m:
                current_cond = m.group(1).strip()
    flush()
    return branches


def parse_library_doc(path: Path, api_root: Path) -> LibraryDoc:
    rel = path.relative_to(api_root).as_posix()
    text = path.read_text(encoding="utf-8")

    # Determine library name from H1 or path
    h1_match = re.search(r"^#\s+([^\n]+)$", text, re.MULTILINE)
    if rel.startswith("widget/"):
        lib_name = f"widget.{path.stem}"
    else:
        lib_name = path.stem

    top_sections = split_sections(text, "#")
    lib_summary = ""
    if top_sections:
        lib_summary = extract_first_paragraph(top_sections[0][1])

    doc = LibraryDoc(lib_name=lib_name, rel_path=rel, summary=lib_summary)

    for sec_title, sec_body in top_sections:
        if sec_title == "常量":
            for h2_title, h2_body in split_sections(sec_body, "##"):
                cname = strip_md_ticks(h2_title)
                summary = extract_first_paragraph(h2_body)
                subsecs = dict(split_sections(h2_body, "###"))
                val = extract_code_block(subsecs.get("等值", "")) if "等值" in subsecs else None
                usable: list[str] = []
                if "可用于" in subsecs:
                    for line in subsecs["可用于"].splitlines():
                        s = line.strip()
                        if s.startswith("- "):
                            usable.append(s[2:].strip())
                doc.constants.append(ConstantSpec(
                    name=cname,
                    summary=summary,
                    value=val,
                    usable_in=usable,
                ))
        elif sec_title == "方法":
            for h2_title, h2_body in split_sections(sec_body, "##"):
                mname = strip_md_ticks(h2_title)
                summary = extract_first_paragraph(h2_body)
                subsecs = dict(split_sections(h2_body, "###"))

                restrictions: list[str] = []
                if "限制" in subsecs:
                    for line in subsecs["限制"].splitlines():
                        s = line.strip()
                        if s.startswith("- "):
                            restrictions.append(s[2:].strip())

                req_params: list[ParamSpec] = []
                opt_params: list[ParamSpec] = []
                if "参数" in subsecs:
                    p_subsecs = dict(split_sections(subsecs["参数"], "####"))
                    for key in ("必填参数", "接收参数"):
                        if key in p_subsecs:
                            rows = parse_md_table(p_subsecs[key].splitlines())
                            for row in rows[1:]:
                                if len(row) >= 3:
                                    req_params.append(ParamSpec(
                                        name=strip_md_ticks(row[0]),
                                        raw_type=row[1].strip(),
                                        description=row[2].strip(),
                                    ))
                    if "选填参数" in p_subsecs:
                        rows = parse_md_table(p_subsecs["选填参数"].splitlines())
                        for row in rows[1:]:
                            if len(row) >= 4:
                                opt_params.append(ParamSpec(
                                    name=strip_md_ticks(row[0]),
                                    raw_type=row[1].strip(),
                                    default=row[2].strip(),
                                    description=row[3].strip(),
                                ))

                returns = parse_return_section(subsecs.get("返回值", ""))
                redirect = extract_code_block(subsecs.get("重定向", "")) if "重定向" in subsecs else None

                doc.methods.append(MethodSpec(
                    name=mname,
                    summary=summary,
                    required=req_params,
                    optional=opt_params,
                    returns=returns,
                    redirect=redirect,
                    restrictions=restrictions,
                ))

    return doc


def merge_return_branches(branches: list[ReturnBranch]) -> list[tuple[str | None, str, str]]:
    """Combine multiple conditional return branches into unified LuaCATS @return slots."""
    if not branches:
        return []
    # Filter out iteration-function sub-tables in base.ipairs / base.pairs
    usable = [b for b in branches if not (b.condition and "每次调用迭代函数" in b.condition)]
    if not usable:
        usable = branches
    max_len = max(len(b.values) for b in usable)
    slots: list[tuple[str | None, str, str]] = []
    for idx in range(max_len):
        types: list[str] = []
        name: str | None = None
        descs: list[str] = []
        missing_in_some = False
        for b in usable:
            if idx < len(b.values):
                rv = b.values[idx]
                mapped, is_va = map_type_expr(rv.raw_type)
                for part in mapped.split("|"):
                    if part not in types:
                        types.append(part)
                if name is None and rv.name:
                    name = rv.name
                desc_piece = f"{b.condition}: {rv.description}" if (b.condition and len(usable) > 1) else rv.description
                if desc_piece and desc_piece not in descs:
                    descs.append(desc_piece)
            else:
                missing_in_some = True
        if missing_in_some and "nil" not in types:
            types.append("nil")
        type_str = "|".join(types) if types else "any"
        # Clean invalid identifiers for @return name
        if name and (name in LUA_KEYWORDS or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name)):
            name = None
        slots.append((name, type_str, "; ".join(descs)))
    return slots


def const_alias_for_lib(lib_name: str) -> str:
    short = lib_name.split(".")[-1]
    if short in CONST_TYPE_OVERRIDES:
        return f"tg.const.{short}"
    return "any"


def render_method(
    prefix: str,
    lib_name: str,
    method: MethodSpec,
    option_classes: list[str],
) -> list[str]:
    lines: list[str] = []

    opt_class_name: str | None = None
    if method.optional:
        opt_class_name = f"tg.{pascal_case(lib_name)}{pascal_case(method.name)}Options"
        cls_lines = [f"---@class (exact) {opt_class_name}"]
        for opt in method.optional:
            opt_type, _ = map_type_expr(opt.raw_type)
            fkey = format_field_key(opt.name)
            default_info = f"（默认: {opt.default}）" if opt.default else ""
            cls_lines.append(f"---@field {fkey}? {opt_type} {opt.description}{default_info}")
        option_classes.append("\n".join(cls_lines))

    # Doc comments
    if method.summary:
        lines.append(f"---{method.summary}")
    if method.restrictions:
        for r in method.restrictions:
            lines.append(f"---限制: {r}")
    if method.redirect:
        lines.append(f"---重定向自原版 Lua: `{method.redirect}`")

    # Parameters
    sig_params: list[str] = []
    has_vararg = False
    for p in method.required:
        ptype, is_va = map_type_expr(p.raw_type)
        if p.name == "..." or is_va:
            has_vararg = True
            sig_params.append("...")
            lines.append(f"---@param ... {ptype} {p.description}")
        else:
            pname = p.name if (p.name not in LUA_KEYWORDS) else f"{p.name}_"
            sig_params.append(pname)
            lines.append(f"---@param {pname} {ptype} {p.description}")

    if opt_class_name and not has_vararg:
        sig_params.append("options")
        lines.append(f"---@param options? {opt_class_name} 可选配置表（可省略或传入空表 `{{}}`）")

    # Returns
    ret_slots = merge_return_branches(method.returns)
    for rname, rtype, rdesc in ret_slots:
        if rname:
            lines.append(f"---@return {rtype} {rname} {rdesc}")
        else:
            lines.append(f"---@return {rtype} # {rdesc}")

    func_name = f"{prefix}{method.name}" if prefix else method.name
    lines.append(f"function {func_name}({', '.join(sig_params)}) end")
    return lines


def render_library_lua(doc: LibraryDoc) -> str:
    lib_name = doc.lib_name
    class_name = f"tg.{pascal_case(lib_name)}Lib"
    is_widget = lib_name.startswith("widget.")
    meta_name = f"tui_game.{lib_name}"

    out: list[str] = [
        f"---@meta {meta_name}",
        "-- Auto-generated from dev_docs/zh_cn/api/" + doc.rel_path,
        "-- Do not edit manually; regenerate with tools/generate_lua_meta.py.",
        "",
    ]

    option_classes: list[str] = []
    method_blocks: list[list[str]] = []
    for m in doc.methods:
        method_blocks.append(render_method(f"{lib_name}.", lib_name, m, option_classes))

    if option_classes:
        out.extend(option_classes)
        out.append("")

    # Library table declaration
    if doc.summary:
        out.append(f"---{doc.summary}")
    out.append(f"---@class {class_name}")

    const_type = const_alias_for_lib(lib_name)
    for c in doc.constants:
        val_hint = f" 等值: `{c.value}`" if c.value and "\n" not in c.value else ""
        out.append(f"---@field {c.name} {const_type} {c.summary}{val_hint}")
    for extra_name, extra_summary, extra_val, extra_type in EXTRA_CONSTANTS.get(lib_name, []):
        out.append(f"---@field {extra_name} {extra_type} {extra_summary} 等值: `{extra_val}`")

    if is_widget:
        out.append(f"{lib_name} = {{}}")
    else:
        out.append(f"{lib_name} = {{}}")
    out.append("")

    for block in method_blocks:
        out.extend(block)
        out.append("")

    # Special handling for `base`: also export top-level globals matching TUI GAME runtime
    if lib_name == "base":
        out.append("-- Global aliases registered directly into the TUI GAME Lua environment.")
        out.append("")
        method_map = {m.name: m for m in doc.methods}
        for gname in GLOBAL_BASE_METHODS:
            if gname == "ipairs":
                out.extend([
                    "---按从 1 开始的连续整数索引遍历表，遇到第一个 `nil` 值时结束。",
                    "---重定向自原版 Lua: `ipairs`",
                    "---@generic T: table, V",
                    "---@param target T 要遍历的表",
                    "---@return fun(table: V[], i?: integer): integer, V",
                    "---@return T",
                    "---@return integer",
                    "function ipairs(target) end",
                    "",
                ])
            elif gname == "pairs":
                out.extend([
                    "---遍历表中的键值对。",
                    "---重定向自原版 Lua: `pairs`",
                    "---@generic T: table, K, V",
                    "---@param target T 要遍历的表",
                    "---@return fun(table: table<K, V>, index?: K): K, V",
                    "---@return T",
                    "function pairs(target) end",
                    "",
                ])
            elif gname in method_map:
                dummy_opts: list[str] = []
                gblock = render_method("", "base", method_map[gname], dummy_opts)
                out.extend(gblock)
                out.append("")

    return "\n".join(out).rstrip() + "\n"


def render_types_lua() -> str:
    lines = [
        "---@meta tui_game._types",
        "-- Shared constant type aliases for TUI GAME Lua API.",
        "",
    ]
    for key, base_type in sorted(CONST_TYPE_OVERRIDES.items()):
        lines.append(f"---@alias tg.const.{key} {base_type}")
    lines.append("")
    return "\n".join(lines)


def render_widget_init_lua(widget_subs: list[str]) -> str:
    lines = [
        "---@meta tui_game.widget",
        "-- Root `widget` namespace holding all registered TUI GAME widget sub-libraries.",
        "",
        "---TUI GAME 交互与绘制组件命名空间。",
        "---@class tg.WidgetLib",
    ]
    for sub in sorted(widget_subs):
        lines.append(f"---@field {sub} tg.Widget{pascal_case(sub)}Lib")
    lines.append("widget = {}")
    lines.append("")
    return "\n".join(lines)


def render_lifecycle_lua() -> str:
    return '''---@meta tui_game.lifecycle
-- TUI GAME script lifecycle callbacks and runtime context / event structures.

---@class tg.BaseSurfaceInfo
---@field width integer 基础图层切片宽度（终端字符格）
---@field height integer 基础图层切片高度（终端字符格）

---@class tg.InitContext
---@field package_id string 模组包 ID
---@field package_type "game"|"screensaver" 模组包类型
---@field base tg.BaseSurfaceInfo 基础图层切片状态信息
---@field api_version integer API 版本（当前为 1）
---@field start_mode "new"|"continue" 游戏启动模式
---@field continue_data? any 继续游戏数据（来自此前 `SaveGame` 保存的数据）
---@field best_data? table 最佳记录数据（来自此前 `SaveBest` 保存的数据）

---@alias tg.EventType
---| "action"
---| "key"
---| "input"
---| "mouse"
---| "resize"
---| "focus"
---| "overlay_started"
---| "overlay_stopped"
---| "timer"
---| "animation"
---| "file"
---| "image"
---| "i18n"
---| "hitbox"
---| "link"
---| "markdown"
---| "scroll_box"

---@class tg.Event
---@field type tg.EventType 事件类型
---@field sequence integer 事件全局序号
---@field frame integer 运行时系统帧序号
---@field data table<string, any> 事件数据

---@class tg.SaveBestResult
---@field best_string string|table 用于游戏列表展示的最佳记录文本（字符串或 text/i18n 文本对象表）
---@field [string] any 其余需要保存的 JSON 兼容字段

---初始化游戏或屏保（必需生命周期回调）。
---@type nil|fun(ctx: tg.InitContext)
Init = nil

---事件处理（必需生命周期回调）。
---@type nil|fun(event: tg.Event)
HandleEvent = nil

---物理帧更新，固定步长 1/60 秒调用（必需生命周期回调）。
---@type nil|fun(dt: number)
Update = nil

---帧更新，随系统渲染帧调用（必需生命周期回调）。
---@type nil|fun(dt: number, alpha: number)
UpdateFrame = nil

---绘制当前画面（必需生命周期回调）。
---@type nil|fun()
Render = nil

---保存游戏数据，仅当 `game.json` 中 `save_game` 为 `true` 时使用。
---@type nil|fun(): any
SaveGame = nil

---保存最佳记录数据，仅当 `game.json` 中 `best_score.enable` 为 `true` 时使用。
---@type nil|fun(): tg.SaveBestResult|nil
SaveBest = nil
'''


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate TUI GAME LuaLS meta library.")
    parser.add_argument(
        "--api-dir",
        type=Path,
        default=Path(r"e:\Code\tui-game\dev_docs\zh_cn\api"),
        help="Path to dev_docs/zh_cn/api",
    )
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "lua-meta" / "library",
        help="Output directory for generated lua-meta/library files",
    )
    args = parser.parse_args()

    api_dir: Path = args.api_dir
    out_dir: Path = args.out_dir
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "widget").mkdir(parents=True, exist_ok=True)

    # Write shared types & lifecycle
    (out_dir / "_types.lua").write_text(render_types_lua(), encoding="utf-8")
    (out_dir / "lifecycle.lua").write_text(render_lifecycle_lua(), encoding="utf-8")

    widget_subs: list[str] = []
    generated_count = 2

    for md_path in sorted(api_dir.rglob("*.md")):
        rel = md_path.relative_to(api_dir).as_posix()
        if rel in SKIP_FILES:
            continue
        doc = parse_library_doc(md_path, api_dir)
        lua_code = render_library_lua(doc)
        if rel.startswith("widget/"):
            sub = md_path.stem
            widget_subs.append(sub)
            target = out_dir / "widget" / f"{sub}.lua"
        else:
            target = out_dir / f"{md_path.stem}.lua"
        target.write_text(lua_code, encoding="utf-8")
        generated_count += 1

    (out_dir / "widget" / "init.lua").write_text(
        render_widget_init_lua(widget_subs), encoding="utf-8"
    )
    generated_count += 1

    print(f"Generated {generated_count} LuaLS meta files in {out_dir}")


if __name__ == "__main__":
    main()
