#!/usr/bin/env python3
"""Rank affected Rust test candidates using a patch and its postimage sources."""

import argparse
from collections import defaultdict, deque
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import tomllib


# Protect Rust string and character literals when searching for syntax.
LITERAL = re.compile(
    r'//[^\n]*|/\*.*?\*/|(?:br|r)(?P<hash>\#*)"(?P<raw>.*?)"(?P=hash)'
    r'|(?:b)?"(?:\\.|[^"\\])*"|(?:b)?\'(?:\\.|[^\'\\\n])\'',
    re.S,
)
FUNCTION = re.compile(r'\bfn\s+(\w+)\s*(?:<[^(){}]*>)?\s*\(')
CALL = re.compile(r'\b([A-Za-z_]\w*)\s*(!?)\s*\(')
MODULE = re.compile(r'\bmod\s+(\w+)\s*([;{])')
ATTRIBUTES = re.compile(
    r'(?:^[ \t]*\#\[[^\n]*\][ \t]*\n[ \t]*)+'
    r'(?:(?:pub(?:\([^)]*\))?|unsafe|async|const)\s+)*$', re.M,
)
INCLUDE = re.compile(r'\binclude!\s*\(\s*"([^"]+\.rs)"\s*\)')
FEATURE = re.compile(r'cfg\(\s*feature\s*=\s*"([^"]+)"\s*\)')
WRITE_APIS = {
    "secure_create_new": 1,
    "File::create": 0,
    "fs::write": 0,
    "fs::copy": 1,
    "fs::rename": 1,
    "std::fs::write": 0,
    "std::fs::copy": 1,
    "std::fs::rename": 1,
}
DISPLAY_LIMIT = 10


def mask(text):
    return LITERAL.sub(
        lambda match: re.sub(r"[^\n]", " ", match.group()), text
    )


def strings(text):
    for match in LITERAL.finditer(text):
        value = match.group()
        if match.group("raw") is not None:
            yield match.group("raw")
        elif value.startswith('"'):
            yield value[1:-1]


def end_of(text, start):
    opening = text[start]
    closing = {"(": ")", "[": "]", "{": "}"}[opening]
    remaining = 1
    for index in range(start + 1, len(text)):
        if text[index] == opening:
            remaining += 1
        elif text[index] == closing:
            remaining -= 1
            if remaining == 0:
                return index
    return None


def arguments(text, start):
    code = mask(text)
    end = end_of(code, start)
    if end is None:
        return []
    result = []
    cursor = index = start + 1
    while index < end:
        if code[index] in "([{":
            index = end_of(code, index) or index
        elif code[index] == ",":
            result.append(text[cursor:index].strip())
            cursor = index + 1
        index += 1
    result.append(text[cursor:end].strip())
    return result


@dataclass(frozen=True)
class Function:
    path: str
    name: str
    line: int
    end: int
    attrs: str
    inline_module: tuple[str, ...]
    inline_features: tuple[str, ...]
    body: str
    code: str

    @property
    def is_test(self):
        return bool(re.search(r"\#\[\s*test\s*\]", self.attrs))


def rust_functions(path, source, modules):
    code = mask(source)
    for declaration in FUNCTION.finditer(code):
        start = end_of(code, declaration.end() - 1)
        if start is None:
            continue
        following = re.search(r"[{;]", code[start + 1 :])
        if not following or following.group() == ";":
            continue
        start += following.start() + 1
        finish = end_of(code, start)
        if finish is None:
            continue
        attrs = attributes(source, code, declaration.start())
        ancestry = [module for module in modules if module[0] < declaration.start() < module[1]]
        yield Function(
            path, declaration[1], code.count("\n", 0, declaration.start()) + 1,
            code.count("\n", 0, finish) + 1, attrs,
            tuple(name for _, _, name, _ in ancestry),
            tuple(feature for _, _, _, features in ancestry for feature in features),
            source[start + 1 : finish],
            code[start + 1 : finish],
        )


def attributes(source, code, offset):
    prefix = code[max(0, offset - 1500):offset]
    attrs = ATTRIBUTES.search(prefix)
    return source[offset - len(attrs.group()):offset] if attrs else ""


def inline_modules(source):
    code = mask(source)
    for found in MODULE.finditer(code):
        if found[2] == "{":
            start = found.end() - 1
            finish = end_of(code, start)
            if finish is not None:
                yield start, finish, found[1], FEATURE.findall(attributes(source, code, found.start()))


def changed_lines(patch):
    changed = defaultdict(set)
    fragments = defaultdict(list)
    current = None
    old_count = new_count = 0
    for line in patch.splitlines():
        if old_count or new_count:
            if line.startswith("+"):
                changed[current].add(position)
                fragments[current].append(line[1:])
                new_count -= 1
                position += 1
            elif line.startswith("-"):
                fragments[current].append(line[1:])
                old_count -= 1
            elif line.startswith(" "):
                old_count -= 1
                new_count -= 1
                position += 1
            continue
        if line.startswith("+++ "):
            current = line[4:].removeprefix("b/").split("\t", 1)[0]
        elif line.startswith("@@ ") and current and current != "/dev/null":
            hunk = re.match(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", line)
            if hunk:
                old_count = int(hunk[2] or 1)
                position = int(hunk[3])
                new_count = int(hunk[4] or 1)
    return changed, fragments


def bindings(function):
    for name, start in (
        (m[1], m.end())
        for m in re.finditer(r"\blet\s+(?:mut\s+)?(\w+)\s*(?::[^;=]+)?=", function.code)
    ):
        finish = start
        while finish < len(function.code) and function.code[finish] != ";":
            if function.code[finish] in "([{":
                finish = end_of(function.code, finish) or finish
            finish += 1
        yield name, function.body[start:finish]


def referenced_text(expr, values, seen=frozenset()):
    yield expr
    for token in re.findall(r"\b[A-Za-z_]\w*\b", mask(expr)):
        if token in values and token not in seen:
            yield from referenced_text(values[token], values, seen | {token})


def module_children(path, text, virtual_directory, inline):
    code = mask(text)
    physical_directory = PurePosixPath(path).parent
    for declaration in MODULE.finditer(code):
        if declaration[2] != ";":
            continue
        name = declaration[1]
        attrs = attributes(text, code, declaration.start())
        explicit = re.search(r'\#\[path\s*=\s*"([^"]+)"\]', attrs)
        parents = [item for item in inline if item[0] < declaration.start() < item[1]]
        lineage = tuple(parent[2] for parent in parents)
        features = FEATURE.findall(attrs) + [flag for *_, flags in parents for flag in flags]
        if explicit:
            # #[path] on an out-of-line item names the path from the parent
            # source, with inline module directories accounted for.
            candidates = [physical_directory.joinpath(*lineage, explicit[1])]
        else:
            directory = virtual_directory.joinpath(*lineage)
            candidates = [directory / f"{name}.rs", directory / name / "mod.rs"]
        for child in candidates:
            yield child, (*lineage, name), features, False
    for match in INCLUDE.finditer(text):
        if code[match.start():].startswith("include!"):
            parents = [item for item in inline if item[0] < match.start() < item[1]]
            yield physical_directory / match[1], tuple(p[2] for p in parents), [
                flag for *_, flags in parents for flag in flags
            ], True


def mapped_tests(sources, inline, manifest, root):
    for target, path, flags in cargo_targets(manifest, sources):
        visits = set()
        queue = deque([(path, (), flags, PurePosixPath(path).parent)])
        mapped = []
        while queue:
            path, modules, target_features, virtual_directory = queue.popleft()
            if path not in sources or path in visits:
                continue
            visits.add(path)
            mapped.append((path, modules, target_features))
            for child, lineage, flags, included in module_children(path, sources[path], virtual_directory, inline[path]):
                try:
                    normalized = (root / str(child)).resolve().relative_to(root).as_posix()
                except ValueError:
                    continue
                if normalized not in sources:
                    continue
                child_modules = (*modules, *lineage)
                child_directory = virtual_directory if included else (
                    PurePosixPath(normalized).parent
                    if PurePosixPath(normalized).name == "mod.rs"
                    else PurePosixPath(normalized).with_suffix("")
                )
                queue.append((normalized, child_modules, sorted(set(target_features) | set(flags)), child_directory))
        yield target, mapped


def cargo_targets(manifest, sources):
    for item in manifest.get("test", []):
        yield item["name"], item.get("path", f"tests/{item['name']}.rs"), sorted(item.get("required-features", []))
    if manifest["package"].get("autotests", True):
        explicit = {item["name"] for item in manifest.get("test", [])}
        for path in sources:
            match = re.fullmatch(r"tests/(\w+)(?:\.rs|/main\.rs)", path)
            if match and match[1] not in explicit:
                yield match[1], path, []
    for item in manifest.get("bin", []):
        if item.get("test", True):
            yield f"bin:{item['name']}", item.get("path", "src/main.rs"), []
    if "src/main.rs" in sources and manifest["package"].get("autobins", True) and not manifest.get("bin"):
        yield f"bin:{manifest['package']['name']}", "src/main.rs", []
    if manifest.get("lib", {}).get("test", True):
        path = manifest.get("lib", {}).get("path", "src/lib.rs")
        if path in sources:
            yield "lib", path, []


def path_patterns(values):
    for value in values:
        if re.fullmatch(r"[./{}\w-]+(?:/[.{}\w-]+)+", value):
            yield value


def resolve_paths(expr, function, by_name, constants, budget=5):
    if budget == 0:
        return
    values = dict(constants.get(function.path, {})) | dict(bindings(function))
    for candidate in referenced_text(expr, values):
        for value in path_patterns(strings(candidate)):
            yield value, ()
        for match in CALL.finditer(mask(candidate)):
            helpers = [helper for helper in by_name[match[1]] if helper.path == function.path]
            if len(helpers) == 1:
                helper = helpers[0]
                for value, chain in resolve_paths(helper.body, helper, by_name, constants, budget - 1):
                    yield value, (helper.name, *chain)


def writer_calls(function):
    for match in re.finditer(r"\b((?:\w+::)*\w+)\s*\(", function.code):
        qualified = match[1]
        for name, argument in WRITE_APIS.items():
            if qualified == name or qualified.endswith("::" + name):
                args = arguments(function.body, match.end() - 1)
                if len(args) > argument:
                    yield qualified, args[argument]


def writer_paths(functions, changed, constants):
    by_name = defaultdict(list)
    for function in functions:
        by_name[function.name].append(function)
    result = set()
    for function in functions:
        if not any(function.line <= n <= function.end for n in changed.get(function.path, ())):
            continue
        values = dict(constants.get(function.path, {})) | dict(bindings(function))
        for primitive, expr in writer_calls(function):
            for path, chain in resolve_paths(expr, function, by_name, constants):
                suffixes = {
                    value for source in referenced_text(expr, values)
                    for value in strings(source) if re.fullmatch(r"\.[\w.-]+", value)
                }
                for suffix in (sorted(suffixes) if "{suffix}" in path and suffixes else ["{suffix}"]):
                    result.add((function.path, function.name, primitive, (*chain,), path.replace("{suffix}", suffix)))
        for call in CALL.finditer(function.code):
            for helper in by_name[call[1]]:
                if helper.path != function.path or helper == function:
                    continue
                for primitive, expr in writer_calls(helper):
                    for path, chain in resolve_paths(expr, helper, by_name, constants):
                        args = arguments(function.body, call.end() - 1)
                        suffixes = {
                            value for arg in args for source in referenced_text(arg, values)
                            for value in strings(source) if re.fullmatch(r"\.[\w.-]+", value)
                        }
                        for suffix in (sorted(suffixes) if "{suffix}" in path and suffixes else ["{suffix}"]):
                            result.add((function.path, function.name, primitive, (helper.name, *chain), path.replace("{suffix}", suffix)))
    return sorted(result)


def matches_directory(candidate, parent):
    # A formatted namespace placeholder is one component, not a suffix match.
    parts, actual = parent.split("/"), candidate.rstrip("/").split("/")
    return len(parts) == len(actual) and all(
        left == right or ("{" in left and re.fullmatch(r"\{[^{}]*\}", left))
        for left, right in zip(parts, actual)
    )


def directory_reads(function, constants, parents):
    values = dict(constants.get(function.path, {})) | dict(bindings(function))
    for call in CALL.finditer(function.code):
        if call[1] != "read_dir":
            continue
        # Path::read_dir(&path) and path.read_dir() name the same operation.
        receiver_end = len(function.code[:call.start()].rstrip()) - 1
        if receiver_end >= 0 and function.code[receiver_end] == ".":
            receiver_start = receiver_end
            while receiver_start > 0:
                char = function.code[receiver_start - 1]
                if char in ")]":
                    backwards = function.code[:receiver_start][::-1].translate(str.maketrans("()[]", ")(]["))
                    extent = end_of(backwards, 0)
                    if extent is None:
                        break
                    receiver_start -= extent + 1
                elif char.isalnum() or char in "_:. \n\t":
                    receiver_start -= 1
                else:
                    break
            path_arg = function.body[receiver_start:receiver_end]
        else:
            args = arguments(function.body, call.end() - 1)
            path_arg = args[0] if args else ""
        if not path_arg:
            continue
        for related in referenced_text(path_arg, values):
            candidates = list(strings(related))
            if len(candidates) > 1:
                candidates.append("/".join(candidates))
            for candidate in candidates:
                if any(matches_directory(candidate, parent) for parent in parents):
                    yield candidate


def call_graph(functions, modules):
    by_name = defaultdict(list)
    for function in functions:
        by_name[function.name].append(function)
    edges = {}
    for function in functions:
        callees = []
        for call in CALL.finditer(function.code):
            if call[2]:
                continue
            options = by_name[call[1]]
            current_module = modules[function.path] + function.inline_module
            same_module = [item for item in options if modules[item.path] + item.inline_module == current_module]
            visible_ancestors = [
                item for item in options
                if current_module[:len(modules[item.path] + item.inline_module)] == modules[item.path] + item.inline_module
            ]
            if visible_ancestors:
                depth = max(len(modules[item.path] + item.inline_module) for item in visible_ancestors)
                visible_ancestors = [
                    item for item in visible_ancestors if len(modules[item.path] + item.inline_module) == depth
                ]
            chosen = same_module or visible_ancestors or options
            if len(chosen) == 1 and chosen[0] != function:
                callees.append(chosen[0])
        edges[function] = callees
    return edges


def chains(test, edges, hits):
    queue = deque([(test, ())])
    visited = set()
    while queue:
        current, path = queue.popleft()
        if current in visited:
            continue
        visited.add(current)
        if current in hits:
            yield current, path, hits[current]
        for callee in edges[current]:
            queue.append((callee, (*path, callee.name)))


def depends_on(expression, names):
    return bool(set(re.findall(r"\b[A-Za-z_]\w*\b", mask(expression))) & names)


def directory_signals(function, entry_call):
    """Follow directory-derived bindings to nearby selection and assertions."""
    names = {entry_call}
    flows = [(name, expr) for name, expr in bindings(function)]
    flows.extend(
        (item[1], function.body[item.start(2):item.end(2)])
        for item in re.finditer(r"\bfor\s+(\w+)\s+in\s+([^{}]+)\{", function.code)
    )
    while True:
        found = names | {name for name, expr in flows if depends_on(expr, names)}
        if found == names:
            break
        names = found
    signals = []
    for call in CALL.finditer(function.code):
        if call[1] not in {"assert", "assert_eq", "from_str", "from_slice", entry_call}:
            continue
        args = arguments(function.body, call.end() - 1)
        if call[1] == "assert_eq" and call[2] and len(args) >= 2:
            left, right = args[:2]
            if any(
                re.fullmatch(r"[1-9]\d*", expected)
                and re.search(r"\.(?:len|count)\s*\(\s*\)", mask(measured))
                and depends_on(measured, names)
                for expected, measured in ((left, right), (right, left))
            ):
                signals.append((95, "asserts an exact positive entry count"))
            elif depends_on(left + right, names):
                signals.append((60, "compares directory-derived state"))
        elif call[1] == "assert" and call[2] and args and depends_on(args[0], names):
            if re.search(r'\.(?:is_some|is_none|is_empty)\s*\(', args[0]):
                signals.append((75, "asserts presence or absence of directory entries"))
        elif call[1] in {"from_str", "from_slice"} and args and depends_on(args[0], names):
            signals.append((95, "parses directory-derived bytes as records"))
    for _, expression in flows:
        if depends_on(expression, names):
            if re.search(r"\.(?:find|next)\s*\(", mask(expression)):
                signals.append((80, "selects an entry from the directory"))
    return signals


def directory_priority(test, reader, chain):
    # A suffix filter can isolate neighboring files. Keep the example visible
    # in the full report because the scanner cannot prove the predicate.
    filtered = re.compile(
        r'\.(?:find|filter|filter_map)\s*\('
        r'[^;]*?(?:\.extension\(\)|\.(?:contains|ends_with)\s*\(\s*"\.[\w.-]+)',
        re.S,
    )
    if any(depends_on(value, {"read_dir"}) and filtered.search(value)
           for _, value in bindings(reader)):
        return 35, "enumerates with a filename filter"
    signals = directory_signals(reader, "read_dir")
    if chain:
        signals.extend(directory_signals(test, chain[0]))
    return max(signals, default=(48, "enumerates directory entries"))


def discover(root, patch):
    changed, fragments = changed_lines(patch)
    manifest = tomllib.loads((root / "Cargo.toml").read_text())
    sources = {}
    for directory in ("src", "tests"):
        for path in sorted((root / directory).rglob("*.rs")):
            if path.is_symlink():
                continue
            with path.open(encoding="utf-8") as reader:
                header = "".join(reader.readline() for _ in range(8))
                sources[path.relative_to(root).as_posix()] = header + reader.read()
    inline = {path: list(inline_modules(source)) for path, source in sources.items()}
    functions = {path: list(rust_functions(path, source, inline[path])) for path, source in sources.items()}
    constants = {
        path: dict(re.findall(r'\bconst\s+(\w+)\s*:\s*[^=;]+?=\s*([^;]+);', source))
        for path, source in sources.items() if "const " in source
    }
    writers = writer_paths(
        [fn for path in changed if path.startswith("src/") for fn in functions.get(path, [])],
        changed, constants,
    )
    parents = sorted({path.rsplit("/", 1)[0] for *_, path in writers})
    changed_primitives = {
        primitive.split("::")[-1]
        for name in WRITE_APIS
        for path, lines in fragments.items() if path.startswith("src/")
        for primitive in re.findall(r"\b((?:\w+::)*\w+)\s*\(", mask("\n".join(lines)))
        if primitive == name or primitive.endswith("::" + name)
    }
    writer_sources = {path for path in fragments if path.startswith("src/")}
    candidates = []
    for target, mapped in mapped_tests(sources, inline, manifest, root):
        modules = {path: module for path, module, _ in mapped}
        features = {path: flags for path, _, flags in mapped}
        target_functions = [fn for path in modules for fn in functions[path]]
        hits = {}
        for function in target_functions:
            directories = sorted(set(directory_reads(function, constants, parents)))
            if directories:
                hits[function] = ("directory", directories)
            local_constants = constants.get(function.path, {})
            inventory = []
            for value in strings(" ".join(referenced_text(function.body, local_constants))):
                signature = re.fullmatch(r'(?:\w+::)*(\w+)\(', value)
                if signature and signature[1] in changed_primitives:
                    inventory.append(value)
            if inventory and re.search(r'\.(?:matches|match_indices)\s*\(', function.code):
                hits[function] = ("source inventory", sorted(set(inventory)))
        if not hits and not set(modules).intersection(changed):
            continue
        edges = call_graph(target_functions, modules)
        source_readers = {}
        filesystem_readers = {
            function: True for function in target_functions
            if re.search(r'\b(?:read_dir|read_to_string|include_str)[!(]', function.code)
        }
        for function in target_functions:
            literals = set(strings(function.body))
            if ("src" in literals or writer_sources & literals) and any(chains(function, edges, filesystem_readers)):
                source_readers[function] = True
        # File inventories may read a named source or visit a production tree
        # through another helper. Leave synthetic scanner tests lower ranked.
        inventory_paths = {fn.path for fn, (kind, _) in hits.items() if kind == "source inventory"}
        inventory_files = {path: writer_sources.intersection(strings(sources[path])) for path in inventory_paths}
        for test in target_functions:
            if not test.is_test:
                continue
            reasons = []
            if any(test.line <= n <= test.end for n in changed.get(test.path, ())):
                reasons.append((100, "changed test body", []))
            for reader, helper_chain, (kind, found) in chains(test, edges, hits):
                if kind == "source inventory":
                    if "assert_eq!" in test.code:
                        reads_source = any(chains(test, edges, source_readers))
                        files = inventory_files.get(reader.path, set()) if reads_source else set()
                        reason = f"source write inventory counts {', '.join(found)}"
                        if files:
                            reason += f" and lists {', '.join(sorted(files))}"
                        reasons.append((105 if reads_source else 35, reason, list(helper_chain)))
                else:
                    rank, reason = directory_priority(test, reader, helper_chain)
                    reasons.append((rank, f"{', '.join(found)}: {reason}", list(helper_chain)))
            if not reasons:
                continue
            rank = max(score for score, *_ in reasons)
            module = (*modules[test.path], *test.inline_module)
            required_features = sorted(set(features[test.path]) | set(test.inline_features) | set(FEATURE.findall(test.attrs)))
            candidates.append({
                "priority": rank,
                "target": target,
                "module": "::".join(module),
                "test": "::".join((*module, test.name)),
                "path": test.path,
                "line": test.line,
                "required_features": required_features,
                "rationales": [
                    {"reason": reason, "helper_chain": chain}
                    for _, reason, chain in sorted(reasons, key=lambda item: (-item[0], item[1], item[2]))
                ],
            })
    return {
        "patch_sha256": hashlib.sha256(patch.encode()).hexdigest(),
        "writers": [
            {"source": path, "function": fn, "write_api": api, "path_helpers": list(chain), "output": output}
            for path, fn, api, chain, output in writers
        ],
        "candidates": sorted(candidates, key=lambda item: (-item["priority"], item["target"], item["test"])),
        "skipped_scope": [
            "Builds, execution, failure prediction and coverage claims.",
            "Sources outside src/ and tests/, doctests, generated modules, macro expansion and dynamic dispatch.",
            "Full Rust name, type and cfg resolution, including platform gates and compound feature conditions.",
            "Writes outside the recognized creation/copy APIs, paths not resolved to literal components, and deleted-only readers.",
            "Ambiguous calls, inferred runtime branch conditions, and data flow through aliases or closure arguments.",
        ],
    }


def worktree_patch(root, base):
    def git(*arguments, allowed=(0,)):
        result = subprocess.run(
            ["git", *arguments], cwd=root, capture_output=True, text=True, encoding="utf-8",
        )
        if result.returncode not in allowed:
            raise ValueError(result.stderr.strip() or f"git {arguments[0]} exited {result.returncode}")
        return result.stdout

    commit = git("rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}").strip()
    options = ("--no-ext-diff", "--no-textconv", "--no-color", "--no-prefix")
    patch = git("diff", *options, "--no-renames", commit, "--", "src", "tests")
    untracked = git("ls-files", "--others", "--exclude-standard", "-z", "--", "src", "tests")
    parts = [patch]
    for path in untracked.split("\0"):
        if path.endswith(".rs") and not (root / path).is_symlink():
            parts.append(git("diff", "--no-index", *options, "--", "/dev/null", path, allowed=(0, 1)))
    return "".join(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd(), help="repository or frozen postimage tree")
    selection = parser.add_mutually_exclusive_group(required=True)
    selection.add_argument("--patch", type=Path, help="unified diff with paths relative to the source tree")
    selection.add_argument("--base", help="Git base commit to compare with the working tree, including untracked Rust files")
    parser.add_argument("--full", action="store_true", help="show all candidates")
    parser.add_argument("--json", action="store_true", help="emit structured output")
    args = parser.parse_args()
    root = args.root.resolve()
    try:
        patch = args.patch.read_text(encoding="utf-8") if args.patch else worktree_patch(root, args.base)
        result = discover(root, patch)
    except (OSError, UnicodeError, ValueError) as error:
        parser.exit(1, f"affected Rust tests: {error}\n")
    total = len(result["candidates"])
    if not args.full:
        result["candidates"] = result["candidates"][:DISPLAY_LIMIT]
    result["total_candidates"] = total
    result["omitted_candidates"] = total - len(result["candidates"])
    if args.json:
        print(json.dumps(result, indent=2))
        return
    for item in result["writers"]:
        helpers = " -> ".join(item["path_helpers"])
        print(f'{item["source"]} {item["function"]} writes {item["output"]}' + (f' via {helpers}' if helpers else ""))
    for item in result["candidates"]:
        features = ", ".join(item["required_features"]) or "none"
        print(f'{item["target"]} {item["test"]} ({item["path"]}:{item["line"]}, features: {features})')
        for rationale in item["rationales"]:
            helpers = " -> ".join(rationale["helper_chain"])
            print(f'  {rationale["reason"]}' + (f' via {helpers}' if helpers else ""))
    if not result["candidates"]:
        print("No candidates found by the source scan.")
    print(f'{len(result["candidates"])}/{total} candidates shown. Use --full for all results.')
    print("Skipped scope")
    for scope in result["skipped_scope"]:
        print(f"  {scope}")


if __name__ == "__main__":
    main()
