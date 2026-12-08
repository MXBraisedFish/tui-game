#!/usr/bin/env python3
"""Generate locale-organized LuaLS (LuaCATS) meta library files for TUI GAME.

Each constant and method embeds its corresponding Markdown section from
`dev_docs/<locale>/api/*.md` directly as LuaLS doc comments so VS Code / Neovim
completion and hover popups display the full formatted documentation while
preserving LuaLS's native function/type header.
"""

from __future__ import annotations

import argparse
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
    "serialization": "any",
    "string": "string",
}

EXTRA_CONSTANTS: dict[str, list[tuple[str, str, str, str]]] = {
    "color": [
        ("GREY", "灰色（`color.GRAY` 别名）。\n\n### 调用\n\n```lua\ncolor.GREY\n```\n\n### 等值\n\n```text\n\"gray\"\n```", '"gray"', "tg.const.color"),
        ("BRIGHT_GREY", "亮灰（`color.BRIGHT_GRAY` 别名）。\n\n### 调用\n\n```lua\ncolor.BRIGHT_GREY\n```\n\n### 等值\n\n```text\n\"bright_gray\"\n```", '"bright_gray"', "tg.const.color"),
    ],
    "math": [
        ("INFINITE", "正无穷（`math.POSITIVE_INFINITE` 别名）。\n\n### 调用\n\n```lua\nmath.INFINITE\n```\n\n### 等值\n\n```text\ninf\n```", "math.huge", "tg.const.math"),
    ],
}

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
    markdown_body: str
    value: str | None = None


@dataclass
class MethodSpec:
    name: str
    summary: str
    markdown_body: str
    required: list[ParamSpec] = field(default_factory=list)
    optional: list[ParamSpec] = field(default_factory=list)
    returns: list[ReturnBranch] = field(default_factory=list)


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


def clean_markdown_section(raw_body: str) -> str:
    """Clean a doc section's Markdown so it renders neatly inside VS Code hover/completion popups."""
    # Remove trailing horizontal rule separators (`---`)
    body = re.sub(r"\n?---\s*$", "", raw_body.strip())

    # Replace Obsidian/local guide links `⌊[label](path)⌉` and relative `.md` links
    body = re.sub(r"⌊\[([^\]]+)\]\([^)]+\)⌉", r"`\1`", body)
    body = re.sub(r"(?<!!)\[([^\]]+)\]\((?!https?://)[^)]+\)", r"`\1`", body)

    # Remove relative image embeds (cannot resolve inside VS Code completion markdown)
    lines = body.splitlines()
    filtered: list[str] = []
    for line in lines:
        if re.match(r"^\s*!\[[^\]]*\]\([^)]*\)\s*$", line):
            continue
        filtered.append(line)

    # Remove orphaned `**输出：**` headers that were only followed by a stripped image
    pruned: list[str] = []
    i = 0
    while i < len(filtered):
        line = filtered[i]
        if line.strip() in ("**输出：**", "**输出:**"):
            # Look ahead past blank lines
            j = i + 1
            while j < len(filtered) and not filtered[j].strip():
                j += 1
            if j >= len(filtered) or filtered[j].strip().startswith("#"):
                i = j
                continue
        pruned.append(line)
        i += 1

    # Collapse consecutive blank lines to at most one
    result: list[str] = []
    prev_blank = False
    for line in pruned:
        is_blank = not line.strip()
        if is_blank:
            if not prev_blank and result:
                result.append("")
            prev_blank = True
        else:
            result.append(line.rstrip())
            prev_blank = False

    while result and not result[-1]:
        result.pop()
    return "\n".join(result)


def emit_markdown_doc_comments(markdown: str) -> list[str]:
    """Convert Markdown text into LuaLS `---` doc comment lines.

    Always separate `---` and content with a single space so Markdown list items
    (`- item`) never become `----` (which LuaLS treats as a non-doc comment).
    """
    if not markdown.strip():
        return []
    lines: list[str] = []
    for line in markdown.splitlines():
        if line:
            lines.append(f"--- {line}")
        else:
            lines.append("---")
    return lines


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
                doc.constants.append(ConstantSpec(
                    name=cname,
                    summary=summary,
                    markdown_body=clean_markdown_section(h2_body),
                    value=val,
                ))
        elif sec_title == "方法":
            for h2_title, h2_body in split_sections(sec_body, "##"):
                mname = strip_md_ticks(h2_title)
                summary = extract_first_paragraph(h2_body)
                subsecs = dict(split_sections(h2_body, "###"))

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

                doc.methods.append(MethodSpec(
                    name=mname,
                    summary=summary,
                    markdown_body=clean_markdown_section(h2_body),
                    required=req_params,
                    optional=opt_params,
                    returns=returns,
                ))

    return doc


def merge_return_branches(branches: list[ReturnBranch]) -> list[tuple[str | None, str]]:
    """Combine multiple conditional return branches into unified LuaCATS @return slots."""
    if not branches:
        return []
    usable = [b for b in branches if not (b.condition and "每次调用迭代函数" in b.condition)]
    if not usable:
        usable = branches
    max_len = max(len(b.values) for b in usable)
    slots: list[tuple[str | None, str]] = []
    for idx in range(max_len):
        types: list[str] = []
        name: str | None = None
        missing_in_some = False
        for b in usable:
            if idx < len(b.values):
                rv = b.values[idx]
                mapped, _ = map_type_expr(rv.raw_type)
                for part in mapped.split("|"):
                    if part not in types:
                        types.append(part)
                if name is None and rv.name:
                    name = rv.name
            else:
                missing_in_some = True
        if missing_in_some and "nil" not in types:
            types.append("nil")
        type_str = "|".join(types) if types else "any"
        if name and (name in LUA_KEYWORDS or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name)):
            name = None
        slots.append((name, type_str))
    return slots


def const_alias_for_lib(lib_name: str) -> str:
    short = lib_name.split(".")[-1]
    if short in CONST_TYPE_OVERRIDES:
        return f"tg.const.{short}"
    return "any"


def const_placeholder_value(const_type: str) -> str:
    if const_type == "tg.const.math":
        return "0"
    if const_type in ("tg.const.char", "tg.const.serialization"):
        return "{}"
    return '""'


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

    # Full cleaned Markdown section from dev_docs
    lines.extend(emit_markdown_doc_comments(method.markdown_body))

    # Concise type-only @param / @return annotations (avoid duplicating Markdown tables)
    sig_params: list[str] = []
    has_vararg = False
    for p in method.required:
        ptype, is_va = map_type_expr(p.raw_type)
        if p.name == "..." or is_va:
            has_vararg = True
            sig_params.append("...")
            lines.append(f"---@param ... {ptype}")
        else:
            pname = p.name if (p.name not in LUA_KEYWORDS) else f"{p.name}_"
            sig_params.append(pname)
            lines.append(f"---@param {pname} {ptype}")

    if opt_class_name and not has_vararg:
        sig_params.append("options")
        lines.append(f"---@param options? {opt_class_name}")

    for rname, rtype in merge_return_branches(method.returns):
        if rname:
            lines.append(f"---@return {rtype} {rname}")
        else:
            lines.append(f"---@return {rtype}")

    func_name = f"{prefix}{method.name}" if prefix else method.name
    lines.append(f"function {func_name}({', '.join(sig_params)}) end")
    return lines


def render_library_lua(doc: LibraryDoc, locale: str) -> str:
    lib_name = doc.lib_name
    class_name = f"tg.{pascal_case(lib_name)}Lib"
    meta_name = f"tui_game.{lib_name}"

    out: list[str] = [
        f"---@meta {meta_name}",
        f"-- Auto-generated from dev_docs/{locale}/api/{doc.rel_path}",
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

    # Library table declaration (keep library summary concise; constants get full Markdown below)
    if doc.summary:
        out.append(f"---{doc.summary}")
    out.append(f"---@class {class_name}")
    out.append(f"{lib_name} = {{}}")
    out.append("")

    # Constants declared as annotated fields with full Markdown sections
    const_type = const_alias_for_lib(lib_name)
    placeholder = const_placeholder_value(const_type)
    for c in doc.constants:
        out.extend(emit_markdown_doc_comments(c.markdown_body))
        out.append(f"---@type {const_type}")
        out.append(f"{lib_name}.{c.name} = {placeholder}")
        out.append("")

    for extra_name, extra_md, _extra_val, extra_type in EXTRA_CONSTANTS.get(lib_name, []):
        out.extend(emit_markdown_doc_comments(extra_md))
        out.append(f"---@type {extra_type}")
        out.append(f"{lib_name}.{extra_name} = {const_placeholder_value(extra_type)}")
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
            if gname == "ipairs" and gname in method_map:
                out.extend(emit_markdown_doc_comments(method_map[gname].markdown_body))
                out.extend([
                    "---@generic T: table, V",
                    "---@param target T",
                    "---@return fun(table: V[], i?: integer): integer, V",
                    "---@return T",
                    "---@return integer",
                    "function ipairs(target) end",
                    "",
                ])
            elif gname == "pairs" and gname in method_map:
                out.extend(emit_markdown_doc_comments(method_map[gname].markdown_body))
                out.extend([
                    "---@generic T: table, K, V",
                    "---@param target T",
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


def render_lifecycle_lua(api_dir: Path) -> str:
    lifecycle_md = api_dir / "lifecycle.md"
    sections: dict[str, str] = {}
    if lifecycle_md.exists():
        text = lifecycle_md.read_text(encoding="utf-8")
        for sec_title, sec_body in split_sections(text, "#"):
            if sec_title == "方法":
                for h2_title, h2_body in split_sections(sec_body, "##"):
                    sections[strip_md_ticks(h2_title)] = clean_markdown_section(h2_body)

    def doc_for(name: str, fallback: str) -> str:
        md = sections.get(name, fallback)
        return "\n".join(emit_markdown_doc_comments(md))

    return f'''---@meta tui_game.lifecycle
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

{doc_for("Init", "初始化游戏或屏保。")}
---@type nil|fun(ctx: tg.InitContext)
Init = nil

{doc_for("HandleEvent", "事件处理。")}
---@type nil|fun(event: tg.Event)
HandleEvent = nil

{doc_for("Update", "物理帧更新。")}
---@type nil|fun(dt: number)
Update = nil

{doc_for("UpdateFrame", "帧更新。")}
---@type nil|fun(dt: number, alpha: number)
UpdateFrame = nil

{doc_for("Render", "绘制当前画面。")}
---@type nil|fun()
Render = nil

{doc_for("SaveGame", "保存游戏数据。")}
---@type nil|fun(): any
SaveGame = nil

{doc_for("SaveBest", "保存最佳记录数据。")}
---@type nil|fun(): tg.SaveBestResult|nil
SaveBest = nil
'''


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate TUI GAME LuaLS meta library.")
    parser.add_argument(
        "--locale",
        default="zh_cn",
        help="Target locale directory under lua-meta/ (e.g. zh_cn, en_us)",
    )
    parser.add_argument(
        "--api-dir",
        type=Path,
        default=None,
        help="Path to dev_docs/<locale>/api",
    )
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=None,
        help="Output directory for generated lua-meta/<locale>/library files",
    )
    args = parser.parse_args()

    locale: str = args.locale
    api_dir: Path = args.api_dir or Path(rf"e:\Code\tui-game\dev_docs\{locale}\api")
    out_dir: Path = args.out_dir or (
        Path(__file__).resolve().parent.parent / "lua-meta" / locale / "library"
    )
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "widget").mkdir(parents=True, exist_ok=True)

    (out_dir / "_types.lua").write_text(render_types_lua(), encoding="utf-8")
    (out_dir / "lifecycle.lua").write_text(render_lifecycle_lua(api_dir), encoding="utf-8")

    widget_subs: list[str] = []
    generated_count = 2

    for md_path in sorted(api_dir.rglob("*.md")):
        rel = md_path.relative_to(api_dir).as_posix()
        if rel in SKIP_FILES:
            continue
        doc = parse_library_doc(md_path, api_dir)
        lua_code = render_library_lua(doc, locale)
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

    print(f"Generated {generated_count} LuaLS meta files ({locale}) in {out_dir}")


if __name__ == "__main__":
    main()
