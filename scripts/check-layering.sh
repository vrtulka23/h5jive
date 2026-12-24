#!/usr/bin/env bash
set -euo pipefail

# Lightweight architectural checks that do not build or test the workspace.
# Cargo enforces direct dependencies; this script also catches accidental
# imports and reintroduced app-level channel polling.

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

python3 - "$repo_root" "$@" <<'PY'
import json
import pathlib
import re
import subprocess
import sys

root = pathlib.Path(sys.argv[1]).resolve()
args = sys.argv[2:]
source_root = root / "crates/h5jive/src"
check_dependencies = True
index = 0
while index < len(args):
    argument = args[index]
    if argument == "--skip-dependencies":
        check_dependencies = False
        index += 1
    elif argument == "--source-root":
        if index + 1 >= len(args):
            print("--source-root requires a path", file=sys.stderr)
            sys.exit(2)
        source_root = pathlib.Path(args[index + 1]).resolve()
        check_dependencies = False
        index += 2
    else:
        print(f"unknown argument: {argument}", file=sys.stderr)
        sys.exit(2)

errors = []

if check_dependencies:
    metadata = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--no-deps",
                "--format-version",
                "1",
                "--manifest-path",
                str(root / "Cargo.toml"),
            ],
            text=True,
        )
    )
    packages = {package["name"]: package for package in metadata["packages"]}

    def normal_dependencies(package_name):
        package = packages[package_name]
        return {
            dependency["name"]
            for dependency in package["dependencies"]
            if dependency.get("kind") is None
        }

    backend_dependencies = {
        "hdf5-metno",
        "hdf5-metno-sys",
        "ndarray",
        "netcdf",
        "netcdf-reader",
    }
    for package_name in ("h5jive", "h5jive-data"):
        leaked = sorted(normal_dependencies(package_name) & backend_dependencies)
        if package_name == "h5jive" and leaked:
            errors.append(
                "h5jive has normal backend dependencies: " + ", ".join(leaked)
            )

    ui_dependencies = {"dear-app", "dear-implot", "winit"}
    leaked = sorted(normal_dependencies("h5jive-data") & ui_dependencies)
    if leaked:
        errors.append("h5jive-data must not depend on UI crates: " + ", ".join(leaked))


def tokenize(text):
    """Return Rust tokens and spans that must be masked for import checks."""
    tokens = []
    masked = []
    length = len(text)
    index = 0
    while index < length:
        character = text[index]
        if character.isspace():
            index += 1
            continue
        if text.startswith("//", index):
            newline = text.find("\n", index + 2)
            end = length if newline < 0 else newline
            masked.append((index, end))
            index = end
            continue
        if text.startswith("/*", index):
            depth = 1
            cursor = index + 2
            while cursor < length and depth:
                if text.startswith("/*", cursor):
                    depth += 1
                    cursor += 2
                elif text.startswith("*/", cursor):
                    depth -= 1
                    cursor += 2
                else:
                    cursor += 1
            masked.append((index, cursor))
            index = cursor
            continue
        raw_prefix = None
        for prefix in ("br", "r"):
            if text.startswith(prefix, index):
                cursor = index + len(prefix)
                hashes = 0
                while cursor < length and text[cursor] == "#":
                    hashes += 1
                    cursor += 1
                if cursor < length and text[cursor] == '"':
                    raw_prefix = (cursor + 1, hashes)
                    break
        if raw_prefix is not None:
            cursor, hashes = raw_prefix
            terminator = '"' + "#" * hashes
            end = text.find(terminator, cursor)
            end = length if end < 0 else end + len(terminator)
            tokens.append(("<string>", index, end, True))
            masked.append((index, end))
            index = end
            continue
        if character == '"':
            cursor = index + 1
            while cursor < length:
                if text[cursor] == "\\":
                    cursor += 2
                elif text[cursor] == '"':
                    cursor += 1
                    break
                else:
                    cursor += 1
            tokens.append(("<string>", index, cursor, True))
            masked.append((index, cursor))
            index = cursor
            continue
        if character == "'":
            # A char literal has a closing quote; otherwise treat it as a
            # lifetime token and leave the identifier for normal scanning.
            cursor = index + 1
            if cursor < length and text[cursor] == "\\":
                cursor += 2
            else:
                cursor += 1
            if cursor < length and text[cursor] == "'":
                tokens.append(("<char>", index, cursor + 1, True))
                masked.append((index, cursor + 1))
                index = cursor + 1
                continue
        if character.isalpha() or character == "_":
            cursor = index + 1
            while cursor < length and (
                text[cursor].isalnum() or text[cursor] == "_"
            ):
                cursor += 1
            tokens.append((text[index:cursor], index, cursor, False))
            index = cursor
            continue
        if character.isdigit():
            cursor = index + 1
            while cursor < length and (
                text[cursor].isalnum() or text[cursor] in "._"
            ):
                cursor += 1
            tokens.append(("<number>", index, cursor, True))
            index = cursor
            continue
        tokens.append((character, index, index + 1, False))
        index += 1
    return tokens, masked


def matching_token(tokens, start, opening, closing):
    depth = 0
    for index in range(start, len(tokens)):
        item = tokens[index]
        value = item[0] if isinstance(item, tuple) else item
        if value == opening:
            depth += 1
        elif value == closing:
            depth -= 1
            if depth == 0:
                return index
    return len(tokens) - 1


def cfg_is_test(tokens):
    values = [token[0] for token in tokens]
    if not values or values[0] != "cfg":
        return False
    if len(values) < 2 or values[1] != "(":
        return False
    closing = matching_token(values, 1, "(", ")")
    predicate = values[2:closing]

    def evaluate(items):
        if not items:
            return False
        if len(items) == 1 and items[0] == "test":
            return True
        if len(items) >= 3 and items[1] == "(":
            end = matching_token(items, 1, "(", ")")
            arguments = []
            start = 2
            depth = 0
            for position in range(2, end):
                value = items[position]
                if value == "(":
                    depth += 1
                elif value == ")":
                    depth -= 1
                elif value == "," and depth == 0:
                    arguments.append(items[start:position])
                    start = position + 1
            arguments.append(items[start:end])
            if items[0] == "not":
                return False
            if items[0] in {"all", "any"}:
                return any(evaluate(argument) for argument in arguments)
        return False

    return evaluate(predicate)


def test_module_paths(text, path):
    """Return external module files declared under #[cfg(test)]."""
    tokens, _ = tokenize(text)
    modules = set()
    index = 0
    while index < len(tokens):
        value = tokens[index][0]
        if value == "#" and index + 1 < len(tokens) and tokens[index + 1][0] == "[":
            closing = matching_token(tokens, index + 1, "[", "]")
            attribute = tokens[index + 2 : closing]
            if cfg_is_test(attribute):
                cursor = closing + 1
                while (
                    cursor + 1 < len(tokens)
                    and tokens[cursor][0] == "#"
                    and tokens[cursor + 1][0] == "["
                ):
                    cursor = matching_token(tokens, cursor + 1, "[", "]") + 1
                scan = cursor
                while scan < len(tokens) and tokens[scan][0] not in {";", "{"}:
                    scan += 1
                if scan < len(tokens) and tokens[scan][0] == ";":
                    declaration = [token[0] for token in tokens[cursor:scan]]
                    if len(declaration) >= 2 and declaration[-2] == "mod":
                        module_name = declaration[-1]
                        if path.stem in {"lib", "main", "mod"}:
                            module_dir = path.parent
                        else:
                            module_dir = path.parent / path.stem
                        for candidate in (
                            module_dir / f"{module_name}.rs",
                            module_dir / module_name / "mod.rs",
                        ):
                            if candidate.is_file():
                                modules.add(candidate.resolve())
                    cursor = scan
                index = cursor
                continue
        index += 1
    return modules


def production_mask(text):
    """Mask comments, literals, and cfg(test) items while keeping newlines."""
    tokens, masked = tokenize(text)
    excluded = []
    index = 0
    while index < len(tokens):
        value = tokens[index][0]
        if value == "#" and index + 1 < len(tokens) and tokens[index + 1][0] == "[":
            closing = matching_token(tokens, index + 1, "[", "]")
            attribute = tokens[index + 2 : closing]
            if cfg_is_test(attribute):
                cursor = closing + 1
                while (
                    cursor + 1 < len(tokens)
                    and tokens[cursor][0] == "#"
                    and tokens[cursor + 1][0] == "["
                ):
                    cursor = matching_token(tokens, cursor + 1, "[", "]") + 1
                if cursor >= len(tokens):
                    excluded.append((tokens[index][1], len(text)))
                    break
                depth_curly = 0
                depth_round = 0
                depth_square = 0
                item_end = None
                scan = cursor
                while scan < len(tokens):
                    token_value = tokens[scan][0]
                    if token_value == "{":
                        depth_curly += 1
                    elif token_value == "}":
                        if depth_curly == 0:
                            item_end = tokens[scan][2]
                            break
                        depth_curly -= 1
                        if depth_curly == 0 and depth_round == 0 and depth_square == 0:
                            item_end = tokens[scan][2]
                            break
                    elif token_value == "(":
                        depth_round += 1
                    elif token_value == ")":
                        depth_round = max(0, depth_round - 1)
                    elif token_value == "[":
                        depth_square += 1
                    elif token_value == "]":
                        depth_square = max(0, depth_square - 1)
                    elif token_value == ";" and depth_curly == 0 and depth_round == 0 and depth_square == 0:
                        item_end = tokens[scan][2]
                        break
                    scan += 1
                if item_end is None:
                    item_end = tokens[-1][2]
                excluded.append((tokens[index][1], item_end))
                while index < len(tokens) and tokens[index][1] < item_end:
                    index += 1
                continue
        index += 1

    characters = list(text)
    for start, end in masked:
        for offset in range(start, end):
            if characters[offset] != "\n":
                characters[offset] = " "
    for start, end in excluded:
        for offset in range(start, end):
            if characters[offset] != "\n":
                characters[offset] = " "
    return "".join(characters)


def references_root_module(source, modules):
    names = "|".join(re.escape(module) for module in modules)
    if re.search(rf"\bcrate::(?:{names})\b", source):
        return True
    for match in re.finditer(r"\bcrate::\{", source):
        start = match.end() - 1
        depth = 0
        end = start
        for position in range(start, len(source)):
            if source[position] == "{":
                depth += 1
            elif source[position] == "}":
                depth -= 1
                if depth == 0:
                    end = position + 1
                    break
        group = source[start:end]
        if re.search(rf"\b(?:{names})\b", group):
            return True
    return False


backend_pattern = re.compile(
    r"\b(?:hdf5_metno|hdf5_metno_sys|ndarray|netcdf)::"
)
backend_use = re.compile(
    r"^\s*(?:use|extern\s+crate)\s+(?:hdf5_metno|hdf5_metno_sys|ndarray|netcdf)\b"
)
ui_pattern = re.compile(r"\b(?:dear_app|dear_implot|winit)::")
ui_use = re.compile(r"^\s*(?:use|extern\s+crate)\s+(?:dear_app|dear_implot|winit)\b")
polling_pattern = re.compile(r"\bmpsc::|\.try_recv\s*\(")

source_directories = [
    ("app", "backend, GPU, and job boundaries"),
    ("plugins", "backend, GPU, and job boundaries"),
    ("core", "GUI-independent boundary"),
    ("rendering", "rendering boundary"),
    ("platform", "platform boundary"),
]

for directory_name, _ in source_directories:
    directory = source_root / directory_name
    if not directory.is_dir():
        continue
    files = sorted(directory.rglob("*.rs"))
    test_only_files = set()
    for path in files:
        text = path.read_text(encoding="utf-8")
        test_only_files.update(test_module_paths(text, path))
    for path in files:
        if path.resolve() in test_only_files:
            continue
        text = path.read_text(encoding="utf-8")
        source = production_mask(text)
        relative = path.relative_to(source_root)
        for number, line in enumerate(source.splitlines(), start=1):
            if backend_pattern.search(line) or backend_use.match(line):
                errors.append(
                    f"{relative}:{number}: import backend API through h5jive-data"
                )
            if directory_name in {"app", "plugins", "rendering", "platform"} and (
                polling_pattern.search(line)
            ) and path.name != "background_job.rs":
                errors.append(
                    f"{relative}:{number}: use BackgroundJob instead of raw channel polling"
                )
            if directory_name == "core" and (
                ui_pattern.search(line) or ui_use.match(line)
            ):
                errors.append(f"{relative}:{number}: core must not use UI libraries")
        if directory_name == "core" and references_root_module(
            source, ["app", "plugins", "rendering", "platform"]
        ):
            for number, line in enumerate(source.splitlines(), start=1):
                if references_root_module(line, ["app", "plugins", "rendering", "platform"]):
                    errors.append(
                        f"{relative}:{number}: core must not depend on app, plugins, rendering, or platform"
                    )
        if directory_name == "rendering":
            for number, line in enumerate(source.splitlines(), start=1):
                if references_root_module(line, ["app", "plugins"]):
                    errors.append(
                        f"{relative}:{number}: rendering must not depend on app or plugins"
                    )
        if directory_name == "platform":
            for number, line in enumerate(source.splitlines(), start=1):
                if references_root_module(line, ["app", "plugins", "rendering", "core"]):
                    errors.append(
                        f"{relative}:{number}: platform must not depend on app, plugins, rendering, or core"
                    )

if errors:
    print("Layering check failed:", file=sys.stderr)
    for error in errors:
        print(f"  - {error}", file=sys.stderr)
    sys.exit(1)

print("Layering check passed.")
PY
