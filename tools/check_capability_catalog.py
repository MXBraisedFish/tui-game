#!/usr/bin/env python3
"""Validate plan/CAPABILITY_CATALOG.md against the Cargo workspace.

Checks (all hard failures, non-zero exit code):
1. Catalog cards and workspace core/service crates match 1:1, including type/path.
2. Every crate under crates/core has zero internal dependencies.
3. The internal dependency graph is acyclic (Kahn topological sort).
4. Each card's declared internal dependencies equal the crate's actual
   regular [dependencies] internal dependencies.
5. Each listed smoke example exists at <crate>/examples/<name>.rs.

During the pending random migration, a catalog that declares `tg-core-random`
is allowed to compare against an existing `tg-service-random` dependency in
other crates, so only the random migration and host_object removal are reported
as drift instead of cascading dependency diffs.

Usage:
    python tools/check_capability_catalog.py [--json]
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import defaultdict, deque
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

try:
    import tomllib
except ModuleNotFoundError as exc:  # pragma: no cover - Python < 3.11 guard
    raise SystemExit(
        "FATAL: Python 3.11+ is required (stdlib tomllib is unavailable)."
    ) from exc


CATALOG_PATH = Path("plan/CAPABILITY_CATALOG.md")
WORKSPACE_AREAS = (("core", "crates/core"), ("service", "crates/service"))
REQUIRED_FIELDS = (
    "类型",
    "路径",
    "内部依赖",
    "独立冒烟",
    "定位",
    "核心公开能力",
    "明确不负责",
)
CARD_HEADING_RE = re.compile(r"^###\s+`([^`]+)`\s*$")
FIELD_RE = re.compile(r"^- \*\*(.+?)\*\*[：:]\s*(.*?)\s*$")
BACKTICK_DEP_RE = re.compile(r"`([^`]+)`")
SMOKE_NAME_RE = re.compile(r"^[A-Za-z0-9_]+$")
RANDOM_OLD = "tg-service-random"
RANDOM_NEW = "tg-core-random"
HOST_OBJECT_OLD = "tg-service-host-object"


@dataclass
class CrateInfo:
    package: str
    kind: str
    path: str
    abs_dir: Path
    internal_deps: set[str] = field(default_factory=set)
    examples: set[str] = field(default_factory=set)


@dataclass
class Card:
    package: str
    line: int
    fields: dict[str, str] = field(default_factory=dict)
    kind: str = ""
    path: str = ""
    internal_deps: set[str] = field(default_factory=set)
    smokes: list[str] = field(default_factory=list)


def load_toml(path: Path) -> dict[str, Any]:
    with path.open("rb") as handle:
        return tomllib.load(handle)


def load_workspace(root: Path) -> tuple[dict[str, CrateInfo], list[str]]:
    """Read root Cargo.toml, then scan every crates/{core,service}/*/Cargo.toml."""
    errors: list[str] = []
    root_manifest = root / "Cargo.toml"
    if not root_manifest.is_file():
        raise RuntimeError(f"root Cargo.toml not found: {root_manifest}")
    root_data = load_toml(root_manifest)
    members = root_data.get("workspace", {}).get("members", [])
    if not members:
        raise RuntimeError(f"[workspace].members missing in {root_manifest}")

    member_dirs: set[Path] = set()
    for pattern in members:
        pattern_text = str(pattern)
        candidates = [root] if pattern_text in (".", "./") else list(root.glob(pattern_text))
        for candidate in candidates:
            if candidate.is_dir() and (candidate / "Cargo.toml").is_file():
                member_dirs.add(candidate.resolve())

    scanned: list[tuple[str, Path]] = []
    for kind, area in WORKSPACE_AREAS:
        area_dir = root / area
        if not area_dir.is_dir():
            errors.append(f"missing workspace area directory: {area}")
            continue
        for manifest in sorted(area_dir.glob("*/Cargo.toml")):
            scanned.append((kind, manifest.parent.resolve()))

    raw: list[tuple[str, Path, dict[str, Any]]] = []
    package_names: set[str] = set()
    for kind, crate_dir in scanned:
        manifest = crate_dir / "Cargo.toml"
        try:
            data = load_toml(manifest)
        except Exception as exc:  # noqa: BLE001 - report malformed manifests clearly
            errors.append(f"failed to parse {manifest}: {exc}")
            continue
        package = data.get("package", {}).get("name")
        if not isinstance(package, str) or not package:
            errors.append(f"missing [package].name in {manifest}")
            continue
        if package in package_names:
            errors.append(f"duplicate workspace package name: {package}")
            continue
        package_names.add(package)
        raw.append((kind, crate_dir, data))

    crates: dict[str, CrateInfo] = {}
    for kind, crate_dir, data in raw:
        package = data["package"]["name"]
        rel_path = crate_dir.relative_to(root.resolve()).as_posix()
        deps = data.get("dependencies", {})
        internal_deps: set[str] = set()
        for dep_key, spec in deps.items():
            if not isinstance(spec, dict):
                continue
            dep_package = spec.get("package", dep_key)
            if (
                "path" in spec
                or dep_package in package_names
                or (spec.get("workspace") is True and dep_key in package_names)
            ):
                internal_deps.add(str(dep_package))
        examples_dir = crate_dir / "examples"
        examples = (
            {p.stem for p in examples_dir.glob("*.rs") if p.is_file()}
            if examples_dir.is_dir()
            else set()
        )
        crates[package] = CrateInfo(
            package=package,
            kind=kind,
            path=rel_path,
            abs_dir=crate_dir,
            internal_deps=internal_deps,
            examples=examples,
        )
        if crate_dir not in member_dirs:
            errors.append(
                f"crate {package} ({rel_path}) is not covered by [workspace].members"
            )

    for member in sorted(member_dirs):
        try:
            rel = member.relative_to(root.resolve()).as_posix()
        except ValueError:
            continue
        if rel.startswith(("crates/core/", "crates/service/")):
            if not (member / "Cargo.toml").is_file():
                errors.append(f"workspace member has no Cargo.toml: {rel}")
            elif not any(member == crate_dir for _, crate_dir in scanned):
                errors.append(f"workspace member was not scanned: {rel}")

    return crates, errors


def parse_dependency_field(raw: str) -> tuple[set[str], str | None]:
    value = raw.strip()
    if value == "无":
        return set(), None
    names = BACKTICK_DEP_RE.findall(value)
    if not names:
        return set(), f"内部依赖 must be '无' or backtick package names, got: {raw!r}"
    residual = BACKTICK_DEP_RE.sub("", value)
    residual = re.sub(r"[、,，\s]+", "", residual)
    if residual:
        return set(), f"unexpected text in 内部依赖: {raw!r}"
    if len(set(names)) != len(names):
        return set(), f"duplicate package in 内部依赖: {raw!r}"
    return set(names), None


def parse_smoke_field(raw: str) -> tuple[list[str], str | None]:
    value = raw.strip()
    if value == "无":
        return [], None
    names = [part.strip() for part in re.split(r"[,，、]", value) if part.strip()]
    if not names:
        return [], f"独立冒烟 must not be empty: {raw!r}"
    normalized: list[str] = []
    for name in names:
        if name.endswith(".rs"):
            name = name[:-3]
        if not SMOKE_NAME_RE.match(name):
            return [], f"invalid smoke name {name!r} in 独立冒烟"
        normalized.append(name)
    if len(set(normalized)) != len(normalized):
        return [], f"duplicate smoke name in 独立冒烟: {raw!r}"
    return normalized, None


def parse_catalog(root: Path) -> tuple[dict[str, Card], list[str]]:
    catalog_file = root / CATALOG_PATH
    if not catalog_file.is_file():
        raise RuntimeError(f"catalog not found: {catalog_file}")
    lines = catalog_file.read_text(encoding="utf-8").splitlines()
    errors: list[str] = []
    cards: dict[str, Card] = {}
    index = 0
    while index < len(lines):
        line = lines[index]
        match = CARD_HEADING_RE.match(line)
        if not match:
            index += 1
            continue
        package = match.group(1).strip()
        card = Card(package=package, line=index + 1)
        index += 1
        while index < len(lines):
            current = lines[index]
            if current.startswith("### ") or current.startswith("## "):
                break
            field_match = FIELD_RE.match(current)
            if field_match:
                name = field_match.group(1).strip()
                value = field_match.group(2).strip()
                if name not in REQUIRED_FIELDS:
                    errors.append(
                        f"catalog line {index + 1}: unknown field {name!r} in {package}"
                    )
                elif name in card.fields:
                    errors.append(
                        f"catalog line {index + 1}: duplicate field {name!r} in {package}"
                    )
                elif not value:
                    errors.append(
                        f"catalog line {index + 1}: empty field {name!r} in {package}"
                    )
                else:
                    card.fields[name] = value
            index += 1
        if package in cards:
            errors.append(
                f"catalog line {card.line}: duplicate card heading for {package}"
            )
            continue
        missing = [name for name in REQUIRED_FIELDS if name not in card.fields]
        if missing:
            errors.append(
                f"catalog line {card.line}: card {package} missing fields: {', '.join(missing)}"
            )
        kind = card.fields.get("类型", "").strip()
        if kind not in ("core", "service"):
            errors.append(
                f"catalog line {card.line}: card {package} has invalid 类型 {kind!r}"
            )
        else:
            card.kind = kind
        path = card.fields.get("路径", "").strip().replace("\\", "/").rstrip("/")
        if not path:
            errors.append(f"catalog line {card.line}: card {package} has empty 路径")
        else:
            card.path = path
            if card.kind and not path.startswith(f"crates/{card.kind}/"):
                errors.append(
                    f"catalog line {card.line}: card {package} kind={card.kind} "
                    f"does not match path {path}"
                )
        if "内部依赖" in card.fields:
            deps, dep_error = parse_dependency_field(card.fields["内部依赖"])
            card.internal_deps = deps
            if dep_error:
                errors.append(
                    f"catalog line {card.line}: card {package}: {dep_error}"
                )
        if "独立冒烟" in card.fields:
            smokes, smoke_error = parse_smoke_field(card.fields["独立冒烟"])
            card.smokes = smokes
            if smoke_error:
                errors.append(
                    f"catalog line {card.line}: card {package}: {smoke_error}"
                )
        cards[package] = card
    if not cards:
        raise RuntimeError(f"no catalog cards found in {catalog_file}")
    return cards, errors


def find_cycle(nodes: list[str], adjacency: dict[str, set[str]]) -> list[str] | None:
    color: dict[str, int] = {}
    stack: list[str] = []

    def dfs(node: str) -> list[str] | None:
        color[node] = 1
        stack.append(node)
        for nxt in sorted(adjacency.get(node, set())):
            if nxt not in nodes:
                continue
            state = color.get(nxt, 0)
            if state == 0:
                found = dfs(nxt)
                if found:
                    return found
            elif state == 1:
                start = stack.index(nxt)
                return stack[start:] + [nxt]
        stack.pop()
        color[node] = 2
        return None

    for node in sorted(nodes):
        if color.get(node, 0) == 0:
            found = dfs(node)
            if found:
                return found
    return None


def topological_check(
    crates: dict[str, CrateInfo],
) -> tuple[list[str], list[str] | None]:
    nodes = sorted(crates)
    node_set = set(nodes)
    adjacency: dict[str, set[str]] = {node: set() for node in nodes}
    indegree: dict[str, int] = {node: 0 for node in nodes}
    for node, crate in crates.items():
        for dep in sorted(crate.internal_deps):
            if dep in node_set:
                if dep not in adjacency[node]:
                    adjacency[node].add(dep)
                    indegree[dep] += 1
    ready = deque(sorted(node for node in nodes if indegree[node] == 0))
    order: list[str] = []
    while ready:
        node = ready.popleft()
        order.append(node)
        for nxt in sorted(adjacency[node]):
            indegree[nxt] -= 1
            if indegree[nxt] == 0:
                ready.append(nxt)
    if len(order) == len(nodes):
        return order, None
    remaining = sorted(node for node in nodes if indegree[node] > 0)
    cycle = find_cycle(remaining, adjacency)
    return order, cycle or remaining


def drift_key_for(package: str, cards: dict[str, Card]) -> str:
    if package in (RANDOM_OLD, RANDOM_NEW) and RANDOM_NEW in cards:
        return "random"
    if package == HOST_OBJECT_OLD:
        return "host_object"
    return package


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Validate plan/CAPABILITY_CATALOG.md against Cargo workspace"
    )
    parser.add_argument(
        "--json", action="store_true", help="emit machine-readable JSON summary"
    )
    args = parser.parse_args(argv)

    root = Path(__file__).resolve().parent.parent
    try:
        crates, workspace_errors = load_workspace(root)
        cards, catalog_errors = parse_catalog(root)
    except Exception as exc:  # noqa: BLE001 - fatal input/setup errors
        print(f"FAIL: {exc}")
        return 2

    drifts: dict[str, list[str]] = {}
    card_issues: dict[str, list[str]] = defaultdict(list)
    format_errors = list(workspace_errors) + list(catalog_errors)

    def add_drift(key: str, detail: str, card_package: str | None = None) -> None:
        drifts.setdefault(key, [])
        if detail not in drifts[key]:
            drifts[key].append(detail)
        if card_package is not None and detail not in card_issues[card_package]:
            card_issues[card_package].append(detail)

    pending_random_migration = (
        RANDOM_OLD in crates
        and RANDOM_NEW not in crates
        and RANDOM_NEW in cards
    )

    def compare_dep(dep: str) -> str:
        if pending_random_migration and dep == RANDOM_OLD:
            return RANDOM_NEW
        return dep

    # 1. Catalog / workspace 1:1 alignment and type/path matching.
    for package in sorted(crates):
        crate = crates[package]
        if package not in cards:
            add_drift(
                drift_key_for(package, cards),
                f"workspace crate {package} ({crate.kind}, {crate.path}) is not registered in catalog",
            )
    for package in sorted(cards):
        card = cards[package]
        crate = crates.get(package)
        if crate is None:
            detail = (
                f"catalog card {package} ({card.kind}, {card.path}) has no workspace crate"
            )
            add_drift(drift_key_for(package, cards), detail, package)
            continue
        if card.kind != crate.kind:
            detail = (
                f"crate {package}: catalog 类型={card.kind}, workspace 类型={crate.kind}"
            )
            add_drift(drift_key_for(package, cards), detail, package)
        if card.path != crate.path:
            detail = (
                f"crate {package}: catalog 路径={card.path}, workspace 路径={crate.path}"
            )
            add_drift(drift_key_for(package, cards), detail, package)

    # 2. Core zero-internal-dependency iron rule.
    for package in sorted(crates):
        crate = crates[package]
        if crate.kind == "core" and crate.internal_deps:
            deps = ", ".join(sorted(crate.internal_deps))
            add_drift(
                package,
                f"core crate {package} must have zero internal dependencies, found: {deps}",
            )

    # 3. Internal dependency graph cycle check via Kahn topological sort.
    topo_order, cycle = topological_check(crates)
    if cycle is not None:
        add_drift(
            "dependency_cycle",
            "internal dependency cycle detected: " + " -> ".join(cycle),
        )

    # 4. Catalog declared internal dependencies vs actual regular Cargo dependencies.
    for package in sorted(cards):
        card = cards[package]
        crate = crates.get(package)
        if crate is None:
            continue
        declared = set(card.internal_deps)
        actual = {compare_dep(dep) for dep in crate.internal_deps}
        if declared != actual:
            missing = ", ".join(sorted(declared - actual)) or "(none)"
            extra = ", ".join(sorted(actual - declared)) or "(none)"
            detail = (
                f"crate {package} internal dependencies differ: "
                f"declared-only=[{missing}], actual-only=[{extra}]"
            )
            add_drift(drift_key_for(package, cards), detail, package)

    # 5. Smoke example existence.
    for package in sorted(cards):
        card = cards[package]
        for smoke in card.smokes:
            smoke_path = root / card.path / "examples" / f"{smoke}.rs"
            if not smoke_path.is_file():
                detail = (
                    f"crate {package}: smoke example {smoke}.rs not found at "
                    f"{smoke_path.relative_to(root).as_posix()}"
                )
                add_drift(drift_key_for(package, cards), detail, package)

    for error in format_errors:
        add_drift("catalog_format", error)

    catalog_count = len(cards)
    verified_cards = sum(1 for package in cards if not card_issues.get(package))
    verified_crates = [
        package
        for package in sorted(cards)
        if package in crates and not card_issues.get(package)
    ]
    core_verified = sum(1 for p in verified_crates if crates[p].kind == "core")
    service_verified = sum(
        1 for p in verified_crates if crates[p].kind == "service"
    )
    drift_items = [
        {"key": key, "details": details} for key, details in drifts.items()
    ]
    ok = not drift_items

    if ok:
        summary = (
            f"PASS: {catalog_count} crates verified "
            f"({core_verified} core, {service_verified} service), 0 drift."
        )
    else:
        summary = (
            f"FAIL: {len(drift_items)} drift item(s) detected; "
            f"{verified_cards}/{catalog_count} catalog cards passed all checks."
        )

    if args.json:
        payload = {
            "ok": ok,
            "summary": summary,
            "catalog_cards": catalog_count,
            "verified_cards": verified_cards,
            "workspace_crates": len(crates),
            "verified_crates": len(verified_crates),
            "core_verified": core_verified,
            "service_verified": service_verified,
            "drift_count": len(drift_items),
            "drifts": drift_items,
            "topological_order": topo_order,
            "pending_random_migration": pending_random_migration,
        }
        print(json.dumps(payload, ensure_ascii=False, indent=2))
    else:
        if ok:
            print(summary)
        else:
            print(summary)
            for item in drift_items:
                print(f"[{item['key']}]")
                for detail in item["details"]:
                    print(f"  - {detail}")
            if pending_random_migration:
                print(
                    "NOTE: pending random migration detected; "
                    "tg-service-random was compared as tg-core-random for dependency checks."
                )
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
