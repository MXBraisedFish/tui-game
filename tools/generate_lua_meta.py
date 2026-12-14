#!/usr/bin/env python3
"""Generate locale-organized LuaLS (LuaCATS) meta files and api-index.json for TUI GAME.

Docs are formatted specifically for narrow VS Code / Neovim completion & hover popups:
- Compact bullet lists instead of wide 4-column Markdown tables (no right-edge clipping)
- Blockquotes (`>`) for restrictions, redirects, and constant values (native accent bar)
- Horizontal rules (`---`) separating sections cleanly
- Emits `api-index.json` alongside `library/` for options-table Signature Help & value completion
"""

from __future__ import annotations

import argparse
import json
import re
from dataclasses import dataclass, field
from pathlib import Path

LUA_KEYWORDS = {
    "and", "break", "do", "else", "elseif", "end", "false", "for",
    "function", "goto", "if", "in", "local", "nil", "not", "or",
    "repeat", "return", "then", "true", "until", "while",
}

# Primitive LuaLS builtin class names we must not collide with
RESERVED_CLASS_NAMES = {
    "any", "unknown", "nil", "boolean", "true", "false",
    "number", "integer", "thread", "table", "string",
    "userdata", "lightuserdata", "function",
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

EXTRA_CONSTANTS: dict[str, list[tuple[str, str, str, str, list[str]]]] = {
    "color": [
        ("GREY", "灰色（`color.GRAY` 别名）。", '"gray"', "tg.const.color",
         ["fg", "bg", "completed_fg", "hover_fg", "placeholder_fg", "preview_fg", "remaining_fg"]),
        ("BRIGHT_GREY", "亮灰（`color.BRIGHT_GRAY` 别名）。", '"bright_gray"', "tg.const.color",
         ["fg", "bg", "completed_fg", "hover_fg", "placeholder_fg", "preview_fg", "remaining_fg"]),
    ],
    "math": [
        ("INFINITE", "正无穷（`math.POSITIVE_INFINITE` 别名）。", "inf", "tg.const.math",
         ["max_chars", "max_height", "max_width", "repeat"]),
    ],
}

# Additional parameter names that reuse another parameter's constant set
PARAM_CONSTANT_ALIASES: dict[str, str] = {
    "reverse_easing": "easing",
    "callback_easing": "easing",
    "callback_reverse_easing": "easing",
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
    value: str | None = None
    usable_in: list[str] = field(default_factory=list)
    usable_params: list[str] = field(default_factory=list)
    restrictions: list[str] = field(default_factory=list)
    redirect: str | None = None
    example_md: str = ""
    extra_notes_md: str = ""


@dataclass
class MethodSpec:
    name: str
    summary: str
    required: list[ParamSpec] = field(default_factory=list)
    optional: list[ParamSpec] = field(default_factory=list)
    returns: list[ReturnBranch] = field(default_factory=list)
    return_notes: list[str] = field(default_factory=list)
    restrictions: list[str] = field(default_factory=list)
    redirect: str | None = None
    example_md: str = ""
    extra_notes_md: str = ""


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


def extract_const_group(raw_type: str) -> str | None:
    for part in re.split(r"\s*/\s*", raw_type.strip()):
        clean = strip_md_ticks(part.strip())
        if clean.startswith("const-"):
            return clean
    return None


def pascal_case(name: str) -> str:
    parts = re.split(r"[._-]+", name)
    return "".join(p[:1].upper() + p[1:] for p in parts if p)


def library_class_name(lib_name: str) -> str:
    """Use clean library path as class name (avoiding collision with Lua primitive types)."""
    if lib_name in RESERVED_CLASS_NAMES:
        return f"tg.{lib_name}_lib"
    return lib_name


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
    return clean_inline_links(" ".join(lines).strip())


def extract_code_block(body: str) -> str | None:
    m = re.search(r"```[a-zA-Z0-9_-]*\n(.*?)\n```", body, re.DOTALL)
    if m:
        return m.group(1).strip()
    return None


def clean_inline_links(text: str) -> str:
    # Convert cross-document references `⌊[Title](path)⌉` into `⌊官方文档-Title⌉`
    text = re.sub(r"⌊\[([^\]]+)\]\([^)]+\)⌉", r"⌊官方文档-\1⌉", text)
    # Also convert plain relative Markdown doc links `[Title](../path/DOC.md)` to `⌊官方文档-Title⌉`
    text = re.sub(
        r"(?<!!)\[([^\]]+)\]\((?!https?://)(?!#)[^)]+\.md(?:#[^)]*)?\)",
        r"⌊官方文档-\1⌉",
        text,
    )
    text = re.sub(r"(?<!!)\[([^\]]+)\]\((?!https?://)[^)]+\)", r"`\1`", text)
    # VS Code completion/hover Markdown does not render KaTeX `$...$`; format inline math cleanly as code
    text = re.sub(r"(?<!\\)\$([^$\r\n]+)\$", r"`\1`", text)
    return text


def clean_inline_links_outside_code(text: str) -> str:
    """Apply `clean_inline_links` only to prose lines outside fenced code blocks."""
    out_lines: list[str] = []
    in_fence = False
    for line in text.splitlines():
        if line.strip().startswith("```"):
            in_fence = not in_fence
            out_lines.append(line)
        elif in_fence:
            out_lines.append(line)
        else:
            out_lines.append(clean_inline_links(line))
    return "\n".join(out_lines)


def clean_markdown_block(raw_body: str) -> str:
    """Clean an example or extra-notes block for VS Code popup rendering."""
    body = re.sub(r"\n?---\s*$", "", raw_body.strip())
    # Strip empty `**输出：**` + empty fenced code block pairs (e.g. `frame.md`, `game.md`)
    body = re.sub(
        r"(?:\r?\n)*\*\*输出[：:]\*\*\s*\r?\n\s*```[a-zA-Z0-9_-]*\s*\r?\n\s*```(?:\s*(?=\r?\n|$))",
        "",
        body,
    )
    body = clean_inline_links_outside_code(body)

    lines = body.splitlines()
    filtered = [line for line in lines if not re.match(r"^\s*!\[[^\]]*\]\([^)]*\)\s*$", line)]

    # Remove orphaned `**输出：**` headers that only preceded a stripped image
    pruned: list[str] = []
    i = 0
    while i < len(filtered):
        line = filtered[i]
        if line.strip() in ("**输出：**", "**输出:**"):
            j = i + 1
            while j < len(filtered) and not filtered[j].strip():
                j += 1
            if j >= len(filtered) or filtered[j].strip().startswith("#"):
                i = j
                continue
        pruned.append(line)
        i += 1

    # Replace Markdown blockquote lines `> ...` inside examples/notes with `▌ ...`
    # because LuaLS renders `>` as plain indented text without a left bar.
    normalized_lines: list[str] = []
    in_fence = False
    for line in pruned:
        if line.strip().startswith("```"):
            in_fence = not in_fence
            normalized_lines.append(line.rstrip())
            continue
        if in_fence:
            normalized_lines.append(line.rstrip())
            continue
        bq = re.match(r"^>\s?(.*)$", line.strip())
        if bq:
            normalized_lines.append(f"▌ {bq.group(1).strip()}" if bq.group(1).strip() else "▌")
        else:
            normalized_lines.append(line.rstrip())

    result: list[str] = []
    prev_blank = False
    for line in normalized_lines:
        is_blank = not line.strip()
        if is_blank:
            if not prev_blank and result:
                result.append("")
            prev_blank = True
        else:
            result.append(line)
            prev_blank = False

    while result and not result[-1]:
        result.pop()
    return "\n".join(result)


def emit_markdown_doc_comments(markdown: str) -> list[str]:
    """Convert Markdown text into LuaLS `--- ` doc comment lines (never producing `----`)."""
    if not markdown.strip():
        return []
    lines: list[str] = []
    for line in markdown.splitlines():
        if line:
            lines.append(f"--- {line}")
        else:
            lines.append("---")
    return lines


def parse_return_section(body: str) -> tuple[list[ReturnBranch], list[str]]:
    if not body or body.startswith("无返回值") or body.startswith("无。"):
        return [], []
    branches: list[ReturnBranch] = []
    notes: list[str] = []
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
                    description=clean_inline_links(row[2].strip()),
                ))
            elif not has_name and len(row) >= 2:
                specs.append(ReturnSpec(
                    name=None,
                    raw_type=row[0].strip(),
                    description=clean_inline_links(row[1].strip()),
                ))
        if specs:
            branches.append(ReturnBranch(condition=current_cond, values=specs))

    for line in body.splitlines():
        s = line.strip()
        if s.startswith("|"):
            table_buf.append(line)
        else:
            flush()
            m = re.match(r"^\*\*(.+?)\*\*(.*)$", s)
            if m:
                cond = m.group(1).strip()
                rest = m.group(2).strip("，。 ")
                current_cond = cond
                if rest and not re.match(r"^返回.+?个?值", rest) and not rest.startswith("返回任意"):
                    notes.append(f"**{cond}**：{clean_inline_links(rest)}")
    flush()
    return branches, notes


def parse_library_doc(path: Path, api_root: Path) -> LibraryDoc:
    rel = path.relative_to(api_root).as_posix()
    text = path.read_text(encoding="utf-8")

    lib_name = f"widget.{path.stem}" if rel.startswith("widget/") else path.stem

    top_sections = split_sections(text, "#")
    lib_summary = extract_first_paragraph(top_sections[0][1]) if top_sections else ""

    doc = LibraryDoc(lib_name=lib_name, rel_path=rel, summary=lib_summary)

    for sec_title, sec_body in top_sections:
        if sec_title == "常量":
            for h2_title, h2_body in split_sections(sec_body, "##"):
                cname = strip_md_ticks(h2_title)
                summary = extract_first_paragraph(h2_body)
                subsecs = dict(split_sections(h2_body, "###"))
                val = extract_code_block(subsecs.get("等值", "")) if "等值" in subsecs else None
                redirect = extract_code_block(subsecs.get("重定向", "")) if "重定向" in subsecs else None

                restrictions: list[str] = []
                if "限制" in subsecs:
                    for line in subsecs["限制"].splitlines():
                        s = line.strip()
                        if s.startswith("- "):
                            restrictions.append(clean_inline_links(s[2:].strip()))

                usable_in: list[str] = []
                usable_params: list[str] = []
                if "可用于" in subsecs:
                    for line in subsecs["可用于"].splitlines():
                        s = line.strip()
                        if s.startswith("- "):
                            item = clean_inline_links(s[2:].strip())
                            usable_in.append(item)
                            pm = re.search(r"参数\s*`([^`]+)`", item)
                            if pm:
                                usable_params.append(pm.group(1).strip())

                example_md = clean_markdown_block(subsecs.get("示例", "")) if "示例" in subsecs else ""
                extra_md = clean_markdown_block(subsecs.get("额外说明", "")) if "额外说明" in subsecs else ""

                doc.constants.append(ConstantSpec(
                    name=cname,
                    summary=summary,
                    value=val,
                    usable_in=usable_in,
                    usable_params=usable_params,
                    restrictions=restrictions,
                    redirect=redirect,
                    example_md=example_md,
                    extra_notes_md=extra_md,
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
                            restrictions.append(clean_inline_links(s[2:].strip()))

                redirect = extract_code_block(subsecs.get("重定向", "")) if "重定向" in subsecs else None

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
                                        description=clean_inline_links(row[2].strip()),
                                    ))
                    if "选填参数" in p_subsecs:
                        rows = parse_md_table(p_subsecs["选填参数"].splitlines())
                        for row in rows[1:]:
                            if len(row) >= 4:
                                opt_params.append(ParamSpec(
                                    name=strip_md_ticks(row[0]),
                                    raw_type=row[1].strip(),
                                    default=row[2].strip(),
                                    description=clean_inline_links(row[3].strip()),
                                ))

                returns, ret_notes = parse_return_section(subsecs.get("返回值", ""))
                example_md = clean_markdown_block(subsecs.get("示例", "")) if "示例" in subsecs else ""
                extra_md = clean_markdown_block(subsecs.get("额外说明", "")) if "额外说明" in subsecs else ""

                doc.methods.append(MethodSpec(
                    name=mname,
                    summary=summary,
                    required=req_params,
                    optional=opt_params,
                    returns=returns,
                    return_notes=ret_notes,
                    restrictions=restrictions,
                    redirect=redirect,
                    example_md=example_md,
                    extra_notes_md=extra_md,
                ))

    return doc


def format_method_markdown(method: MethodSpec) -> str:
    """Format a method's documentation cleanly for narrow VS Code completion & hover popups."""
    blocks: list[str] = []

    if method.summary:
        blocks.append(method.summary)

    callouts: list[str] = []
    for r in method.restrictions:
        callouts.append(f"▌ **限制**：{r}")
    if method.redirect:
        callouts.append(f"▌ **重定向自原版 Lua**：`{method.redirect}`")
    if callouts:
        blocks.append("\n\n".join(callouts))

    if method.required:
        req_lines = ["**必填参数**"]
        for p in method.required:
            req_lines.append(f"- `{p.name}` (`{p.raw_type}`) — {p.description}")
        blocks.append("\n".join(req_lines))

    if method.optional:
        opt_lines = ["**选填参数**"]
        for opt in method.optional:
            default_part = f"，默认 {opt.default}" if opt.default else ""
            opt_lines.append(f"- `{opt.name}` (`{opt.raw_type}`{default_part}) — {opt.description}")
        blocks.append("\n".join(opt_lines))

    if method.returns or method.return_notes:
        ret_lines = ["**返回值**"]
        for branch in method.returns:
            if branch.condition:
                ret_lines.append(f"*{branch.condition}*：")
            for rv in branch.values:
                if rv.name:
                    ret_lines.append(f"- `{rv.name}` (`{rv.raw_type}`) — {rv.description}")
                else:
                    ret_lines.append(f"- (`{rv.raw_type}`) — {rv.description}")
        for note in method.return_notes:
            ret_lines.append(f"- {note}")
        blocks.append("\n".join(ret_lines))
    else:
        blocks.append("**返回值**：无")

    if method.example_md:
        blocks.append(f"**示例**\n\n{method.example_md}")

    if method.extra_notes_md:
        blocks.append(f"**额外说明**\n\n{method.extra_notes_md}")

    return "\n\n---\n\n".join(blocks)


def format_constant_markdown(const: ConstantSpec) -> str:
    """Format a constant's documentation cleanly for narrow VS Code completion & hover popups."""
    blocks: list[str] = []

    if const.summary:
        blocks.append(const.summary)

    callouts: list[str] = []
    if const.value and "\n" not in const.value:
        callouts.append(f"▌ **等值**：`{const.value}`")
    for r in const.restrictions:
        callouts.append(f"▌ **限制**：{r}")
    if const.redirect:
        callouts.append(f"▌ **重定向自原版 Lua**：`{const.redirect}`")
    if callouts:
        blocks.append("\n\n".join(callouts))

    if const.usable_in:
        usable_text = "、".join(const.usable_in)
        blocks.append(f"**可用于**：{usable_text}")

    if const.example_md:
        blocks.append(f"**示例**\n\n{const.example_md}")

    if const.extra_notes_md:
        blocks.append(f"**额外说明**\n\n{const.extra_notes_md}")

    return "\n\n---\n\n".join(blocks)


def merge_return_branches(branches: list[ReturnBranch]) -> list[tuple[str | None, str]]:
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

    lines.extend(emit_markdown_doc_comments(format_method_markdown(method)))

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
    class_name = library_class_name(lib_name)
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

    if doc.summary:
        out.append(f"--- {doc.summary}")
    out.append(f"---@class {class_name}")
    out.append(f"{lib_name} = {{}}")
    out.append("")

    const_type = const_alias_for_lib(lib_name)
    placeholder = const_placeholder_value(const_type)
    for c in doc.constants:
        out.extend(emit_markdown_doc_comments(format_constant_markdown(c)))
        out.append(f"---@type {const_type}")
        out.append(f"{lib_name}.{c.name} = {placeholder}")
        out.append("")

    for extra_name, extra_summary, extra_val, extra_type, _params in EXTRA_CONSTANTS.get(lib_name, []):
        extra_md = f"{extra_summary}\n\n---\n\n▌ **等值**：`{extra_val}`"
        out.extend(emit_markdown_doc_comments(extra_md))
        out.append(f"---@type {extra_type}")
        out.append(f"{lib_name}.{extra_name} = {const_placeholder_value(extra_type)}")
        out.append("")

    for block in method_blocks:
        out.extend(block)
        out.append("")

    if lib_name == "base":
        out.append("-- Global aliases registered directly into the TUI GAME Lua environment.")
        out.append("")
        method_map = {m.name: m for m in doc.methods}
        for gname in GLOBAL_BASE_METHODS:
            if gname == "ipairs" and gname in method_map:
                out.extend(emit_markdown_doc_comments(format_method_markdown(method_map[gname])))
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
                out.extend(emit_markdown_doc_comments(format_method_markdown(method_map[gname])))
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
        "--- TUI GAME 交互与绘制组件命名空间。",
        "---@class widget",
    ]
    for sub in sorted(widget_subs):
        lines.append(f"---@field {sub} widget.{sub}")
    lines.append("widget = {}")
    lines.append("")
    return "\n".join(lines)


def format_lifecycle_callback_markdown(h2_body: str) -> str:
    """Format a lifecycle callback entry from `api/lifecycle.md` cleanly for popups."""
    summary = extract_first_paragraph(h2_body)
    subsecs = dict(split_sections(h2_body, "###"))
    blocks: list[str] = []

    if summary:
        blocks.append(summary)

    restrictions: list[str] = []
    if "限制" in subsecs:
        for line in subsecs["限制"].splitlines():
            s = line.strip()
            if s.startswith("- "):
                restrictions.append(clean_inline_links(s[2:].strip()))
    if restrictions:
        blocks.append("\n\n".join(f"▌ **限制**：{r}" for r in restrictions))

    cb_params: list[ParamSpec] = []
    if "回调参数" in subsecs:
        rows = parse_md_table(subsecs["回调参数"].splitlines())
        for row in rows[1:]:
            if len(row) >= 3:
                cb_params.append(ParamSpec(
                    name=strip_md_ticks(row[0]),
                    raw_type=row[1].strip(),
                    description=clean_inline_links(row[2].strip()),
                ))
    if cb_params:
        param_lines = ["**回调参数**"]
        for p in cb_params:
            param_lines.append(f"- `{p.name}` (`{p.raw_type}`) — {p.description}")
        blocks.append("\n".join(param_lines))

    returns, ret_notes = parse_return_section(subsecs.get("返回值", ""))
    if returns or ret_notes:
        ret_lines = ["**返回值**"]
        for branch in returns:
            if branch.condition:
                ret_lines.append(f"*{branch.condition}*：")
            for rv in branch.values:
                if rv.name:
                    ret_lines.append(f"- `{rv.name}` (`{rv.raw_type}`) — {rv.description}")
                else:
                    ret_lines.append(f"- (`{rv.raw_type}`) — {rv.description}")
        for note in ret_notes:
            ret_lines.append(f"- {note}")
        blocks.append("\n".join(ret_lines))

    if "示例" in subsecs:
        example_md = clean_markdown_block(subsecs["示例"])
        if example_md:
            blocks.append(f"**示例**\n\n{example_md}")

    if "额外说明" in subsecs:
        extra_md = clean_markdown_block(subsecs["额外说明"])
        if extra_md:
            blocks.append(f"**额外说明**\n\n{extra_md}")

    return "\n\n---\n\n".join(blocks)


def render_lifecycle_lua(api_dir: Path) -> str:
    lifecycle_md = api_dir / "lifecycle.md"
    sections: dict[str, str] = {}
    if lifecycle_md.exists():
        text = lifecycle_md.read_text(encoding="utf-8")
        for sec_title, sec_body in split_sections(text, "#"):
            if sec_title == "方法":
                for h2_title, h2_body in split_sections(sec_body, "##"):
                    sections[strip_md_ticks(h2_title)] = format_lifecycle_callback_markdown(h2_body)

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
---@field api_version number API 版本号（当前为 1.0）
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
---@field best_string string|table 用于游戏列表展示的最佳记录文本（字符串或 text/i18n 语言配置表）
---@field value? table<string, string|table> 供 best_string 使用的 `{{value:名称}}` 替换参数表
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
---@type nil|fun(): tg.SaveBestResult
SaveBest = nil
'''


def build_api_index(docs: list[LibraryDoc]) -> dict:
    """Build structured JSON index for options-table Signature Help & value completion."""
    methods: dict[str, dict] = {}
    constants_by_param: dict[str, list[dict]] = {}
    constants_by_group: dict[str, list[dict]] = {}

    def register_const(group: str, symbol: str, value: str | None, summary: str, params: list[str]) -> None:
        entry = {"symbol": symbol, "summary": summary}
        if value and "\n" not in value:
            entry["value"] = value
        group_list = constants_by_group.setdefault(group, [])
        if not any(x["symbol"] == symbol for x in group_list):
            group_list.append(entry)
        for p in params:
            plist = constants_by_param.setdefault(p, [])
            if not any(x["symbol"] == symbol for x in plist):
                plist.append(entry)

    for doc in docs:
        short = doc.lib_name.split(".")[-1]
        const_group = f"const-{short}"
        for c in doc.constants:
            register_const(const_group, f"{doc.lib_name}.{c.name}", c.value, c.summary, c.usable_params)
        for extra_name, extra_summary, extra_val, _extra_type, extra_params in EXTRA_CONSTANTS.get(doc.lib_name, []):
            register_const(const_group, f"{doc.lib_name}.{extra_name}", extra_val, extra_summary, extra_params)

        for m in doc.methods:
            entry = {
                "summary": m.summary,
                "required": [
                    {"name": p.name, "type": p.raw_type, "description": p.description}
                    for p in m.required
                ],
                "optional": [
                    {
                        "name": opt.name,
                        "type": opt.raw_type,
                        "default": opt.default or "",
                        "description": opt.description,
                        **({"constGroup": cg} if (cg := extract_const_group(opt.raw_type)) else {}),
                    }
                    for opt in m.optional
                ],
                "returns": [rtype for _rname, rtype in merge_return_branches(m.returns)],
            }
            methods[f"{doc.lib_name}.{m.name}"] = entry
            if doc.lib_name == "base" and m.name in GLOBAL_BASE_METHODS:
                methods[m.name] = entry

    for alias_param, source_param in PARAM_CONSTANT_ALIASES.items():
        if source_param in constants_by_param and alias_param not in constants_by_param:
            constants_by_param[alias_param] = list(constants_by_param[source_param])

    return {
        "methods": methods,
        "constantsByParam": constants_by_param,
        "constantsByGroup": constants_by_group,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate TUI GAME LuaLS meta library and API index.")
    parser.add_argument("--locale", default="zh_cn", help="Target locale under lua-meta/ (e.g. zh_cn, en_us)")
    parser.add_argument("--api-dir", type=Path, default=None, help="Path to dev_docs/<locale>/api")
    parser.add_argument("--out-dir", type=Path, default=None, help="Output directory for lua-meta/<locale>/library")
    args = parser.parse_args()

    locale: str = args.locale
    api_dir: Path = args.api_dir or Path(rf"e:\Code\tui-game\dev_docs\{locale}\api")
    locale_root: Path = (
        args.out_dir.parent
        if args.out_dir
        else Path(__file__).resolve().parent.parent / "lua-meta" / locale
    )
    out_dir: Path = args.out_dir or (locale_root / "library")
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "widget").mkdir(parents=True, exist_ok=True)

    (out_dir / "_types.lua").write_text(render_types_lua(), encoding="utf-8")
    (out_dir / "lifecycle.lua").write_text(render_lifecycle_lua(api_dir), encoding="utf-8")

    widget_subs: list[str] = []
    parsed_docs: list[LibraryDoc] = []
    generated_count = 2

    for md_path in sorted(api_dir.rglob("*.md")):
        rel = md_path.relative_to(api_dir).as_posix()
        if rel in SKIP_FILES:
            continue
        doc = parse_library_doc(md_path, api_dir)
        parsed_docs.append(doc)
        lua_code = render_library_lua(doc, locale)
        if rel.startswith("widget/"):
            sub = md_path.stem
            widget_subs.append(sub)
            target = out_dir / "widget" / f"{sub}.lua"
        else:
            target = out_dir / f"{md_path.stem}.lua"
        target.write_text(lua_code, encoding="utf-8")
        generated_count += 1

    (out_dir / "widget" / "init.lua").write_text(render_widget_init_lua(widget_subs), encoding="utf-8")
    generated_count += 1

    api_index = build_api_index(parsed_docs)
    index_path = locale_root / "api-index.json"
    index_path.write_text(json.dumps(api_index, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    print(
        f"Generated {generated_count} LuaLS meta files + api-index.json "
        f"({len(api_index['methods'])} methods, {len(api_index['constantsByParam'])} param constant maps) "
        f"in {locale_root}"
    )


if __name__ == "__main__":
    main()
