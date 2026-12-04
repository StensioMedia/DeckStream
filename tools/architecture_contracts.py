"""Dependency and concrete-I/O contracts for DeckStream's four Rust layers."""
from __future__ import annotations

import re
import tomllib
from pathlib import Path


LAYERS = {
    "deckstream-core": set(),
    "deckstream-adapters": {"deckstream-core"},
    "deckstream-server": {"deckstream-core"},
    "deckstream": {"deckstream-core", "deckstream-adapters", "deckstream-server"},
}
SECTIONS = ("dependencies", "dev-dependencies", "build-dependencies")
CORE_EXTERNAL = {"serde", "serde_json"}


def load(path: Path) -> dict:
    with path.open("rb") as stream:
        return tomllib.load(stream)


def dependencies(manifest: dict):
    for section in SECTIONS:
        for alias, definition in manifest.get(section, {}).items():
            yield section, alias, definition
    for target, tables in manifest.get("target", {}).items():
        for section in SECTIONS:
            for alias, definition in tables.get(section, {}).items():
                yield f"target.{target}.{section}", alias, definition


def resolve_dependency(root: Path, manifest: Path, alias: str, definition, shared: dict):
    definition = {"version": definition} if isinstance(definition, str) else dict(definition)
    base = manifest.parent
    if definition.pop("workspace", False):
        if alias not in shared:
            raise ValueError(f"workspace dependency {alias!r} is missing")
        inherited = shared[alias]
        inherited = {"version": inherited} if isinstance(inherited, str) else dict(inherited)
        definition = inherited | definition
        base = root
    package = definition.get("package", alias)
    path = (base / definition["path"] / "Cargo.toml").resolve() if "path" in definition else None
    return package, path


def dependency_graph(root: Path) -> tuple[dict[str, set[str]], list[str], Path]:
    workspace = load(root / "Cargo.toml")
    manifests = {}
    errors = []
    excluded = {path.resolve() for pattern in workspace["workspace"].get("exclude", []) for path in root.glob(pattern)}
    for member in workspace["workspace"]["members"]:
        for directory in root.glob(member):
            if directory.resolve() in excluded:
                continue
            if not directory.resolve().is_relative_to(root):
                errors.append(f"Workspace member is outside the repository: {directory}")
                continue
            path = (directory / "Cargo.toml").resolve()
            manifests[path] = load(path)
    if "package" in workspace:
        manifests[root / "Cargo.toml"] = workspace
    names = {path: doc["package"]["name"] for path, doc in manifests.items()}
    graph = {name: set() for name in names.values()}
    if set(graph) != set(LAYERS) or len(graph) != len(manifests):
        errors.append("Workspace packages must be exactly the four distinct approved layers")
    shared = workspace["workspace"].get("dependencies", {})
    for path, document in manifests.items():
        name = names[path]
        for section, alias, definition in dependencies(document):
            package, target = resolve_dependency(root, path, alias, definition, shared)
            context = f"{name} [{section}] {alias}"
            if target is not None:
                if target not in names:
                    errors.append(f"{context}: unapproved local dependency {target}")
                    continue
                actual = names[target]
                graph[name].add(actual)
                if actual != package:
                    errors.append(f"{context}: dependency package differs from {actual}")
                if actual not in LAYERS.get(name, set()):
                    errors.append(f"{context}: forbidden layer edge {name} -> {actual}")
            elif package in LAYERS:
                errors.append(f"{context}: internal package must use an approved local path")
            elif name == "deckstream-core" and package not in CORE_EXTERNAL:
                errors.append(f"{context}: external core dependency {package!r} is not approved")
    errors.extend(cycles(graph))
    errors.extend(local_overrides(workspace))
    core = next((path for path, name in names.items() if name == "deckstream-core"), None)
    if core is None:
        return graph, errors, root / "crates/core/src"
    build = manifests[core]["package"].get("build")
    if isinstance(build, str) or (build is not False and (core.parent / "build.rs").exists()):
        errors.append("deckstream-core: build scripts are outside the pure-core contract")
    return graph, errors, core.parent / "src"


def local_overrides(workspace: dict) -> list[str]:
    errors = []
    overrides = list(workspace.get("replace", {}).items())
    for source, entries in workspace.get("patch", {}).items():
        overrides.extend((f"{source}.{name}", definition) for name, definition in entries.items())
    for name, definition in overrides:
        if isinstance(definition, dict) and "path" in definition:
            errors.append(f"Local Cargo override {name!r} requires an explicit architecture decision")
    return errors


def cycles(graph: dict[str, set[str]]) -> list[str]:
    visited, stack, errors = set(), [], []

    def visit(node):
        if node in stack:
            errors.append("Dependency cycle: " + " -> ".join(stack[stack.index(node):] + [node]))
            return
        if node in visited:
            return
        stack.append(node)
        for neighbor in sorted(graph[node]):
            visit(neighbor)
        stack.pop()
        visited.add(node)

    for node in sorted(graph):
        visit(node)
    return errors


def comment_end(source: str, start: int) -> int:
    depth, position = 1, start + 2
    while position < len(source) and depth:
        pair = source[position:position + 2]
        if pair in ("/*", "*/"):
            depth += 1 if pair == "/*" else -1
            position += 2
        else:
            position += 1
    return position


def rust_tokens(source: str) -> list[tuple[str, int]]:
    """Skip Rust strings/chars and nested comments, retaining token line numbers."""
    tokens, position = [], 0
    while position < len(source):
        remaining = source[position:]
        if remaining.startswith("//"):
            end = source.find("\n", position)
            position = len(source) if end < 0 else end
        elif remaining.startswith("/*"):
            position = comment_end(source, position)
        elif raw := re.match(r'(?:b|c)?r(#{0,255})"', remaining):
            end = source.find('"' + raw[1], position + raw.end())
            position = len(source) if end < 0 else end + 1 + len(raw[1])
        elif remaining[0] == '"':
            position += 1
            while position < len(source):
                if source[position] == "\\":
                    position += 2
                elif source[position] == '"':
                    position += 1
                    break
                else:
                    position += 1
        elif char := re.match(r"'(?:\\(?:u\{[^}]*\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'", remaining):
            position += char.end()
        elif remaining[0].isspace():
            position += 1
        else:
            token = re.match(r"(?:r#)?[A-Za-z_]\w*|::|.", remaining)[0]
            tokens.append((token.removeprefix("r#"), source.count("\n", 0, position) + 1))
            position += len(token)
    return tokens


def imported_names(tokens: list[str]) -> dict[str, tuple[str, ...]]:
    names = {}

    def tree(index, prefix=()):
        path = list(prefix)
        while index < len(tokens):
            item = tokens[index]
            if item == "{":
                index = tree(index + 1, tuple(path))
                path = list(prefix)
            elif item in (",", ";", "}"):
                if path:
                    name = path[-1]
                    full = tuple(path[:-1] if name == "self" else path)
                    names[full[-1]] = full
                path = list(prefix)
                if item in (";", "}"):
                    return index + 1
                index += 1
            elif item == "as":
                names[tokens[index + 1]] = tuple(path)
                path = []
                index += 2
            elif item == "::":
                index += 1
            else:
                path.append(item)
                index += 1
        return index

    for index, token in enumerate(tokens):
        if token == "use":
            tree(index + 1)
    for alias, path in names.items():
        visited = {alias}
        while path and path[0] in names and path[0] not in visited:
            visited.add(path[0])
            path = names[path[0]] + path[1:]
        names[alias] = path
    return names


def concrete_io(path: tuple[str, ...]) -> bool:
    if path[:2] == ("std", "fs"):
        return len(path) > 2 and path[2] not in {"Permissions", "FileType", "Metadata"}
    if path[:2] == ("std", "net"):
        return len(path) > 2 and path[2] in {"TcpStream", "TcpListener", "UdpSocket", "ToSocketAddrs"}
    if path[:2] == ("std", "process"):
        return len(path) > 2 and path[2] in {"Command", "exit", "abort", "id"}
    if path[:2] == ("std", "env"):
        return len(path) == 3 and path[-1] in {
            "args", "args_os", "current_dir", "current_exe", "home_dir", "set_current_dir",
            "set_var", "remove_var", "temp_dir", "var", "var_os", "vars", "vars_os",
        }
    if path[:2] == ("std", "thread"):
        return len(path) == 3 and path[-1] in {
            "spawn", "scope", "sleep", "yield_now", "park", "park_timeout", "current",
            "available_parallelism",
        }
    return path in {
        ("std", "io", name) for name in ("stdin", "stdout", "stderr")
    } | {("std", "time", clock, "now") for clock in ("Instant", "SystemTime")}


def call_end(tokens: list[str], index: int) -> int:
    if tokens[index:index + 2] == ["::", "<"]:
        depth, index = 1, index + 2
        while index < len(tokens) and depth:
            depth += (tokens[index] == "<") - (tokens[index] == ">")
            index += 1
    return index


def core_io_errors(path: Path, source: str) -> list[str]:
    located = rust_tokens(source)
    tokens = [token for token, _ in located]
    aliases = imported_names(tokens)
    errors = []
    for index, token in enumerate(tokens):
        continuation = index > 1 and tokens[index - 1] == "::" and re.fullmatch(r"[A-Za-z_]\w*", tokens[index - 2])
        if not re.fullmatch(r"[A-Za-z_]\w*", token) or continuation:
            continue
        parts, end = [token], index + 1
        while end + 1 < len(tokens) and tokens[end] == "::" and re.fullmatch(r"[A-Za-z_]\w*", tokens[end + 1]):
            parts.append(tokens[end + 1])
            end += 2
        name = aliases.get(parts[0], (parts[0],)) + tuple(parts[1:])
        end = call_end(tokens, end)
        is_call = tokens[end:end + 1] == ["("]
        macros = {"print", "println", "eprint", "eprintln", "dbg"}
        output = name[-1] in macros and name[:-1] in ((), ("std",)) and tokens[end:end + 1] == ["!"]
        if (is_call and concrete_io(name)) or output:
            errors.append(f"{path}:{located[index][1]}: concrete core I/O call {'::'.join(name)}")
    return errors


def check(root: Path) -> tuple[dict[str, set[str]], list[str]]:
    graph, errors, core = dependency_graph(root.resolve())
    for path in sorted(core.rglob("*.rs")):
        errors.extend(core_io_errors(path, path.read_text(encoding="utf-8-sig")))
    return graph, errors
