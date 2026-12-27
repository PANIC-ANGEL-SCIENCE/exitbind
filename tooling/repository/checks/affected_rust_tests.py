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
QUESTION_LIMIT = 2
BYTE_READ = re.compile(r"\b(?:fs::read|fs::read_to_string|read_to_end|read_to_string)\s*\(")
VALUE_PROJECTION = re.compile(r"\.(?:len|count|file_name|path|keys)\s*\(")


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
    parameters: tuple[str, ...]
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
        signature = source[declaration.end() - 1:start]
        parameters = (
            re.match(r"(?:mut\s+)?(\w+)\s*:", argument)
            for argument in arguments(signature, 0)
        )
        yield Function(
            path, declaration[1], code.count("\n", 0, declaration.start()) + 1,
            code.count("\n", 0, finish) + 1, attrs,
            tuple(name for _, _, name, _ in ancestry),
            tuple(feature for _, _, _, features in ancestry for feature in features),
            tuple(parameter[1] if parameter else "" for parameter in parameters),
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


def read_dir_arguments(function):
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
        if path_arg:
            yield path_arg


def directory_literals(expression, values):
    for related in referenced_text(expression, values):
        literals = list(strings(related))
        if len(literals) > 1:
            literals.append("/".join(literals))
        for path in literals:
            if re.fullmatch(r"[.\w-]+(?:/[.\w-]+)*/?", path) and not {".", ".."} & set(path.split("/")):
                yield path.rstrip("/")


def directory_reads(function, constants, parents):
    values = dict(constants.get(function.path, {})) | dict(bindings(function))
    for argument in read_dir_arguments(function):
        for candidate in directory_literals(argument, values):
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


def directory_flows(function, entry_call):
    flows = [(name, expr) for name, expr in bindings(function)]
    flows.extend(
        (item[1], function.body[item.start(2):item.end(2)])
        for item in re.finditer(r"\bfor\s+(\w+)\s+in\s+([^{}]+)\{", function.code)
    )
    names = {entry_call}
    while True:
        found = names | {name for name, expr in flows if depends_on(expr, names)}
        if found == names:
            return flows, names
        names = found


def directory_signals(function, entry_call):
    """Follow directory-derived bindings to nearby selection and assertions."""
    flows, names = directory_flows(function, entry_call)
    signals = []
    for call in CALL.finditer(function.code):
        if call[1] not in {"assert", "assert_eq", "from_str", "from_slice", entry_call}:
            continue
        args = arguments(function.body, call.end() - 1)
        if call[1] == "assert_eq" and call[2] and len(args) >= 2:
            left, right = args[:2]
            count = next((
                int(expected) for expected, measured in ((left, right), (right, left))
                if re.fullmatch(r"\d{1,8}", expected)
                and re.search(r"\.(?:len|count)\s*\(\s*\)", mask(measured))
                and depends_on(measured, names)
            ), None)
            if count is not None:
                signals.append((95, "asserts an exact positive entry count") if count else
                               (28, "asserts zero entries at one observation"))
            elif depends_on(left, names) or depends_on(right, names):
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


def recursive_root_arguments(function, values):
    """Identify a read of a formal path followed by reads of its children."""
    if not re.search(r"\.is_dir\s*\(", function.code):
        return
    reads = list(read_dir_arguments(function))
    if not reads:
        return
    _, entry_names = directory_flows(function, "read_dir")
    for call in CALL.finditer(function.code):
        if call[1] != function.name or call[2]:
            continue
        for position, (parameter, argument) in enumerate(
            zip(function.parameters, arguments(function.body, call.end() - 1))
        ):
            if parameter and depends_on(argument, entry_names) and any(
                depends_on(value, {parameter})
                for read in reads for value in referenced_text(read, values)
            ):
                yield position
    for loop in re.finditer(
        r"\bwhile\s+let\s+Some\s*\(\s*(\w+)\s*\)\s*=\s*(\w+)\s*\.\s*pop(?:_front|_back)?\s*\(",
        function.code,
    ):
        directory, stack = loop.groups()
        if not any(depends_on(read, {directory}) for read in reads) or stack not in values:
            continue
        if not any(
            depends_on(argument, entry_names)
            for push in re.finditer(rf"\b{stack}\s*\.\s*push(?:_front|_back)?\s*\(", function.code)
            for argument in arguments(function.body, push.end() - 1)
        ):
            continue
        for position, parameter in enumerate(function.parameters):
            if parameter and depends_on(values[stack], {parameter}):
                yield position


def recursive_directory_hits(edges, constants, concrete_parents):
    """Bind recursive walks' arguments at statically resolved call sites."""
    values = {
        function: dict(constants.get(function.path, {})) | dict(bindings(function))
        for function in edges if "read_dir" in function.code
    }
    walks = {}
    for function, bindings_by_name in values.items():
        for index in recursive_root_arguments(function, bindings_by_name):
            walks.setdefault(function, {})[index] = (function.name,)
    calls = {}
    hits = defaultdict(set)
    while True:
        progress = False
        for caller, callees in edges.items():
            relevant = {callee.name: callee for callee in callees if callee in walks}
            if not relevant:
                continue
            if caller not in values:
                values[caller] = dict(constants.get(caller.path, {})) | dict(bindings(caller))
            if caller not in calls:
                calls[caller] = [
                    (call[1], arguments(caller.body, call.end() - 1))
                    for call in CALL.finditer(caller.code) if not call[2] and
                    call[1] in {callee.name for callee in callees}
                ]
            for name, args in calls[caller]:
                if name not in relevant:
                    continue
                for index, lineage in list(walks[relevant[name]].items()):
                    if index >= len(args):
                        continue
                    argument = args[index]
                    literals = set(directory_literals(argument, values[caller]))
                    for path in literals:
                        if any(parent == path or parent.startswith(path + "/") for parent in concrete_parents):
                            hits[caller].add((path, lineage))
                    if not literals:
                        related = list(referenced_text(argument, values[caller]))
                        for position, parameter in enumerate(caller.parameters):
                            if (parameter and position not in walks.get(caller, {}) and
                                any(depends_on(value, {parameter}) for value in related)):
                                walks.setdefault(caller, {})[position] = (caller.name, *lineage)
                                progress = True
        if not progress:
            return {function: sorted(found) for function, found in hits.items()}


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


def checked_source_root(root):
    if root.is_symlink() or not root.is_dir():
        raise ValueError("source root must be a directory, without a root symlink")
    root = root.resolve()
    manifest = root / "Cargo.toml"
    if manifest.is_symlink() or not manifest.is_file():
        raise ValueError("Cargo.toml must be a regular file inside the source root")
    for name in ("src", "tests"):
        directory = root / name
        if directory.is_symlink() or (directory.exists() and not directory.is_dir()):
            raise ValueError(f"{name}/ must be a directory inside the source root")
    return root


def discover(root, patch, storage_evidence=None):
    root = checked_source_root(root)
    changed, fragments = changed_lines(patch)
    manifest = tomllib.loads((root / "Cargo.toml").read_text())
    sources = {}
    for directory in ("src", "tests"):
        for path in sorted((root / directory).rglob("*.rs")):
            if path.is_symlink() or not path.resolve().is_relative_to(root) or not path.is_file():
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
    exact_readers = {}
    for path_functions in functions.values():
        for function in path_functions:
            directories = sorted(set(directory_reads(function, constants, parents)))
            if directories:
                exact_readers[function] = directories
    # An unknown template component is anchored by a matching exact reader.
    # Treating it as any possible root makes unrelated walks look relevant.
    concrete_parents = {parent for parent in parents if "{" not in parent}
    concrete_parents.update(directory for directories in exact_readers.values() for directory in directories)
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
            if function in exact_readers:
                hits[function] = ("directory", exact_readers[function])
            local_constants = constants.get(function.path, {})
            inventory = []
            for value in strings(" ".join(referenced_text(function.body, local_constants))):
                signature = re.fullmatch(r'(?:\w+::)*(\w+)\(', value)
                if signature and signature[1] in changed_primitives:
                    inventory.append(value)
            if inventory and re.search(r'\.(?:matches|match_indices)\s*\(', function.code):
                hits[function] = ("source inventory", sorted(set(inventory)))
        may_walk = bool(concrete_parents) and any(
            "read_dir" in function.code and ".is_dir" in function.code for function in target_functions
        )
        if not hits and not may_walk and not set(modules).intersection(changed):
            continue
        edges = call_graph(target_functions, modules)
        recursive_hits = recursive_directory_hits(edges, constants, concrete_parents) if may_walk else {}
        changed_helpers = {
            function: function.path for function in target_functions
            if not function.is_test and function.path.startswith("tests/") and
            any(function.line <= n <= function.end for n in changed.get(function.path, ()))
        }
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
            observations = defaultdict(lambda: {"kinds": set(), "readers": set()})
            if any(test.line <= n <= test.end for n in changed.get(test.path, ())):
                reasons.append((100, "changed test body", []))
            for _, chain, path in chains(test, edges, changed_helpers):
                reasons.append((70, f"calls a changed test helper in {path}", list(chain)))
            for caller, chain, walks in chains(test, edges, recursive_hits):
                for directory, lineage in walks:
                    signals = directory_signals(caller, lineage[0])
                    if chain:
                        signals.extend(directory_signals(test, chain[0]))
                    compares = any(reason == "compares directory-derived state" for _, reason in signals)
                    reason = "compares a recursive directory snapshot" if compares else "reads a recursive directory snapshot"
                    reasons.append((72 if compares else 54, f"{directory}: {reason}", [*chain, *lineage]))
                    if storage_evidence is not None:
                        related = resolved_chain(test, chain, edges) + resolved_chain(caller, lineage, edges)
                        reader = next((fn for fn in reversed(related) if "read_dir" in fn.code), caller)
                        parents = [parent for parent in concrete_parents
                                   if parent == directory or parent.startswith(directory + "/")]
                        for parent in parents:
                            note_storage_observation(
                                observations[parent], signals, related, reader,
                                ambiguous=len(parents) > 1,
                            )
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
                    if storage_evidence is not None:
                        signals = directory_signals(reader, "read_dir")
                        if helper_chain:
                            signals.extend(directory_signals(test, helper_chain[0]))
                        related = resolved_chain(test, helper_chain, edges)
                        for directory in found:
                            note_storage_observation(
                                observations[directory], signals, related, reader,
                                ambiguous=len(found) > 1,
                            )
            if not reasons:
                continue
            rank = max(score for score, *_ in reasons)
            module = (*modules[test.path], *test.inline_module)
            required_features = sorted(set(features[test.path]) | set(test.inline_features) | set(FEATURE.findall(test.attrs)))
            candidate = {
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
            }
            candidates.append(candidate)
            if storage_evidence is not None:
                storage_evidence[candidate_row(candidate)] = observations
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
            "Writes outside the recognized creation/copy APIs and paths not resolved to literal components.",
            "Removed readers and test helpers whose diff contains only deletions.",
            "Ambiguous calls, inferred runtime branch conditions, and data flow through aliases or closure arguments.",
            "Custom walks other than recognized self-recursion and explicit directory worklists.",
            "Symlinked Rust sources and files outside the selected source root.",
        ],
    }


def resolved_chain(start, names, edges):
    """Recover the functions along the uniquely resolved call path."""
    result = [start]
    for name in names:
        callees = {callee for callee in edges[result[-1]] if callee.name == name}
        if len(callees) != 1:
            break
        result.append(next(iter(callees)))
    return result


def connected_byte_read(expression, directory_names, bindings_by_name):
    code = mask(expression)
    closures = set(re.findall(r"\|\s*(\w+)\s*\|", code))
    for read in BYTE_READ.finditer(code):
        args = arguments(expression, read.end() - 1)
        if not args:
            continue
        for value in referenced_text(args[0], bindings_by_name):
            if depends_on(value, directory_names):
                return True
            if closures and depends_on(expression, directory_names) and depends_on(value, closures):
                return True
    return False


def projects_byte_value(expression, byte_names):
    """Find projections of byte values, excluding paths used to read them."""
    code = mask(expression)
    read_ends = []
    for read in reversed(list(BYTE_READ.finditer(code))):
        opening = read.end() - 1
        closing = end_of(code, opening)
        if closing is None:
            return True
        read_ends.append(closing)
        code = code[:opening + 1] + re.sub(r"[^\n]", " ", code[opening + 1:closing]) + code[closing:]
    for projection in VALUE_PROJECTION.finditer(code):
        if not read_ends or any(end < projection.start() for end in read_ends):
            return True
        if depends_on(code[:projection.start()], byte_names):
            return True
    return False


def byte_flow(function, entry_call, helper_returns_bytes):
    flows, directory_names = directory_flows(function, entry_call)
    bindings_by_name = dict(bindings(function))
    byte_names = {entry_call} if helper_returns_bytes else set()
    while True:
        found = set(byte_names)
        for name, expression in flows:
            direct_read = connected_byte_read(expression, directory_names, bindings_by_name)
            if not projects_byte_value(expression, byte_names) and (direct_read or depends_on(expression, byte_names)):
                found.add(name)
        if found == byte_names:
            return directory_names, byte_names, bindings_by_name
        byte_names = found


def compares_directory_bytes(related):
    path = []
    for function in related:
        if not path or path[-1] != function:
            path.append(function)
    helper_returns_bytes = False
    for index in reversed(range(len(path))):
        function = path[index]
        entry_call = path[index + 1].name if index + 1 < len(path) else "read_dir"
        directory_names, byte_names, bindings_by_name = byte_flow(function, entry_call, helper_returns_bytes)
        for call in CALL.finditer(function.code):
            if call[1] != "assert_eq" or not call[2]:
                continue
            args = arguments(function.body, call.end() - 1)
            if len(args) >= 2 and all(
                not projects_byte_value(arg, byte_names)
                and (depends_on(arg, byte_names) or connected_byte_read(arg, directory_names, bindings_by_name))
                for arg in args[:2]
            ):
                return True
        tail = function.body.rsplit(";", 1)[-1]
        helper_returns_bytes = not projects_byte_value(tail, byte_names) and (
            connected_byte_read(tail, directory_names, bindings_by_name) or depends_on(tail, byte_names)
        )
    return False


def note_storage_observation(observation, signals, related, reader, ambiguous=False):
    """Retain possible obligations without changing the ranked selection."""
    if ambiguous:
        observation["kinds"].add("reader intent unclear")
        observation["readers"].add((reader.path, reader.line, reader.name))
        return
    reasons = {reason for _, reason in signals}
    kinds = set()
    if "selects an entry from the directory" in reasons:
        kinds.add("selection")
    if "parses directory-derived bytes as records" in reasons:
        kinds.add("parsing")
    if any("entry count" in reason or "presence or absence" in reason for reason in reasons):
        kinds.add("entry count or presence")
    if "compares directory-derived state" in reasons:
        kinds.add("byte comparison" if compares_directory_bytes(related) else "state comparison")
    observation["kinds"].update(kinds or {"reader intent unclear"})
    observation["readers"].add((reader.path, reader.line, reader.name))


def candidate_row(candidate):
    return (candidate["target"], candidate["test"], candidate["path"], candidate["line"],
            tuple(candidate["required_features"]))


def candidate_selector(candidate):
    return candidate["target"], candidate["test"], tuple(candidate["required_features"])


def storage_groups(result, storage_evidence):
    groups = defaultdict(list)
    for candidate in result["candidates"]:
        for directory, observation in storage_evidence.get(candidate_row(candidate), {}).items():
            groups[directory].append((candidate, observation))
    grouped = set()
    questions = []
    for directory, entries in sorted(groups.items()):
        selectors = {candidate_selector(item) for item, _ in entries}
        if len(selectors) < 2:
            continue
        writers = [writer for writer in result["writers"] if matches_directory(directory, writer["output"].rsplit("/", 1)[0])]
        if not writers:
            continue
        grouped.update(selectors)
        questions.append((directory, entries, writers[0]))
    return questions, grouped


def print_storage_questions(result, storage_evidence):
    questions, grouped = storage_groups(result, storage_evidence)
    for directory, entries, writer in questions[:QUESTION_LIMIT]:
        count = len({candidate_selector(item) for item, _ in entries})
        print(f"Shared storage question for {directory} ({count} candidate tests)")
        print(f'  Writer example: {writer["source"]} {writer["function"]} writes {writer["output"]}')
        print("  Check: keep the selected ledger/file bytes and exact directory layout fixed; change only companion/neighbor bytes.")
        print("  Which readers select a particular file, and which comparisons must notice changed bytes?")
        chosen = set()
        for kind in ("selection", "byte comparison", "entry count or presence", "parsing", "reader intent unclear"):
            examples = [(item, observation) for item, observation in entries if kind in observation["kinds"]]
            if not examples:
                continue
            examples.sort(key=lambda entry: (candidate_selector(entry[0]) in chosen, len(entry[1]["kinds"])))
            item, observation = examples[0]
            chosen.add(candidate_selector(item))
            reader_path, reader_line, reader_name = sorted(observation["readers"])[0]
            count = len({candidate_selector(item) for item, _ in examples})
            print(f'  Possible {kind} ({count} tests): {item["target"]} {item["test"]} ({item["path"]}:{item["line"]})')
            print(f"    Reader: {reader_path}:{reader_line} {reader_name}; inspect its assertions and callers.")
        both = [(item, observation) for item, observation in entries
                if {"selection", "byte comparison"} <= observation["kinds"]]
        if both:
            item, observation = both[0]
            count = len({candidate_selector(item) for item, _ in both})
            print(f'  Both selection and byte comparison ({count} tests): {item["target"]} {item["test"]} ({item["path"]}:{item["line"]})')
        print("  Categories can overlap. Reader intent and the effect on each assertion require inspection.")
        print("  These are source clues, not verdicts. Use --full for every candidate, reason and helper chain.")
    if grouped:
        total = len({candidate_selector(item) for item in result["candidates"]})
        print(f"Shared questions cover {len(grouped)} unique candidates; {total - len(grouped)} remain outside those questions.")
        if len(questions) > QUESTION_LIMIT:
            print(f"{len(questions) - QUESTION_LIMIT} more shared directories are included in --full.")


def print_storage_membership(result, storage_evidence):
    questions, grouped = storage_groups(result, storage_evidence)
    if not questions:
        return
    print("Shared storage membership (individual readers appear with their candidate below)")
    for directory, entries, _ in questions:
        count = len({candidate_selector(item) for item, _ in entries})
        print(f"  {directory}: {count} unique candidate tests")
    total = len({candidate_selector(item) for item in result["candidates"]})
    print(f"  {len(grouped)} unique candidates in shared directories; {total - len(grouped)} outside them.")


def print_storage_observations(candidate, storage_evidence):
    for directory, observation in sorted(storage_evidence.get(candidate_row(candidate), {}).items()):
        kinds = ", ".join(sorted(observation["kinds"]))
        readers = ", ".join(f"{path}:{line} {name}" for path, line, name in sorted(observation["readers"]))
        print(f"  Possible obligations for {directory}: {kinds}; reader {readers}")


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
    try:
        root = checked_source_root(args.root)
        patch = args.patch.read_text(encoding="utf-8") if args.patch else worktree_patch(root, args.base)
        storage_evidence = {} if not args.json else None
        result = discover(root, patch, storage_evidence)
    except (OSError, UnicodeError, ValueError) as error:
        parser.exit(1, f"affected Rust tests: {error}\n")
    total = len(result["candidates"])
    total_selectors = len({candidate_selector(item) for item in result["candidates"]})
    if not args.json and not args.full:
        print_storage_questions(result, storage_evidence)
    elif not args.json:
        print_storage_membership(result, storage_evidence)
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
        if args.full:
            print_storage_observations(item, storage_evidence)
    if not result["candidates"]:
        print("No candidates found by the source scan.")
    shown_selectors = {candidate_selector(item) for item in result["candidates"]}
    print(f'{len(shown_selectors)}/{total_selectors} candidates shown. Use --full for all results.')
    print("Skipped scope")
    for scope in result["skipped_scope"]:
        print(f"  {scope}")


if __name__ == "__main__":
    main()
