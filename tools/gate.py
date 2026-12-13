#!/usr/bin/env python3
"""The scofflaw library's gate. Each check has a control in `--self-test` that makes it fire.

    tools/gate.py              every check on this tree; exit 1 on any red
    tools/gate.py --self-test  each check's controls: red on a planted fault, then green on this tree
    tools/gate.py --only NAME  one check (`test`, `test --release`, `clippy`, `fmt`, `spec`, ...; `--list` names all)
    tools/gate.py --self-test --only NAME   one check's controls, and that check green on this tree
    tools/gate.py --list       every check, what it holds, and what each of its controls plants: the table `CHECKS`
    tools/gate.py --seeds      write every fuzz target's seeds (`fuzz/seeds/` from `corpus/value`, `fuzz/seeds-read/`,
                               `fuzz/seeds-reread/` and `fuzz/seeds-fields/` from `corpus/`) and nothing else
    tools/gate.py --productions   the docs/SPEC.md production ids, one a line (`diff/`'s differential reads them here)
    tools/gate.py --departures    the docs/SPEC.md departure names, one a line (`diff/`'s differential reads them here)
    tools/gate.py --max-len    the `-max_len` libFuzzer takes: `diff/`'s `MAX_INPUT` and the type byte

Every check, what it holds and its controls stand in one table, `CHECKS`, after the checks and their plants: `--only`
takes its names, the gate runs its rows in order, and the self-test runs each row's controls. A check that reads more
than the library's own crate (clippy over `diff/` and `fuzz/` too, fmt over `diff/` and every fuzz target, deny and
audit over `diff/Cargo.lock` and `fuzz/Cargo.lock`) runs each tree in turn, reads red when any does, and heads each
tree's output `--- NAME ---`. `fuzz-smoke` runs each fuzz target in turn the same way, each target's output headed by
its name. The fuzz targets are the `[[bin]]` tables of `fuzz/Cargo.toml`, read by `fuzz_targets`, so a target added
there is formatted and run by the gate, or the gate reads red until `FUZZ_RUNS` says how to run it.

`--self-test` proves each check can go red. For every control it copies the crate (the files of `COPIED`, the trees of
`COPIED_TREES`, `diff/`, `fuzz/` and docs/SPEC.md) to a temp directory, plants one fault in the copy, runs the check's
own function (or the control's, where the control changes how the check is run) against the copy and requires it to
read red and to hold the control's marker in its output (within one tree's section where the marker names one), so a
red for another reason does not count. A control that reads green on its plant is reported as "control did not fire"
and fails the self-test; a tool that is not installed cannot show its control firing, so that line reads red and says
`not installed`. Then it requires every check it ran the controls of to read green on this tree; `--only NAME` for a
check with no control reads red.

Build output goes to CARGO_TARGET_DIR when it is set. `diff/` builds in
`diff-target` and `fuzz/` in `fuzz-target` beside it. The self-test's copies never build there: they share
`selftest/target` beside CARGO_TARGET_DIR (and `selftest/diff-target`, `selftest/fuzz-target`), or one temp target
when it is unset, which goes with the temp directory. Cargo names a test binary alike in every copy and in this tree,
and a binary holds the `CARGO_MANIFEST_DIR` it was built in, so a binary a copy built, read fresh by this tree's run,
walked a deleted copy's corpus (2026-11-24); and each copy's files are written with new times, so no copy runs a binary
an earlier copy built. The self-test's runs on this tree build where the gate's own runs do, and it fails if the temp
directory outlives it.
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import traceback

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LINTS = (
    "cast_possible_truncation",
    "cast_sign_loss",
    "cast_possible_wrap",
    "cast_precision_loss",
    "cast_lossless",
    "unwrap_used",
    "expect_used",
    "panic",
    "indexing_slicing",
    "string_slice",
)

# The tests `cargo test` may report ignored, each with why; any other ignored test reads red.
ALLOWED_IGNORED = {
    "print_the_record": "tests/origins.rs: prints the origins record by hand, once on the branch's base; it asserts nothing",
    **{
        f"the_apply_shapes_table::{family}": "tests/apply.rs: times one family of the apply's shapes, one fenced launch a "
        "family; it prints the table and asserts only the shapes' results"
        for family in ("parts", "fields", "verbs", "drops", "rules", "entries", "nest")
    },
    "the_apply_shapes_table::nest_review": "tests/apply.rs: times three nesting inputs at their own "
    "sizes; it prints the table and asserts only the inputs' results",
    "the_apply_shapes_dumps": "tests/apply.rs: writes every shape's results to SCOFFLAW_APPLY_DUMPS for a comparison "
    "with an earlier build's by hand; it asserts nothing",
}


def lints_missing(manifest):
    """The lints of LINTS that `manifest`'s `[lints.clippy]` table does not hold at "deny"."""
    with open(manifest, encoding="utf-8") as f:
        text = f.read()
    table = re.search(r"^\[lints\.clippy\]\n(.*?)(?=^\[|\Z)", text, flags=re.MULTILINE | re.DOTALL)
    body = table.group(1) if table else ""
    return [lint for lint in LINTS if not re.search(rf'^{lint}\s*=\s*"deny"\s*$', body, flags=re.MULTILINE)]


def check_lints(root, env=None):
    """The ten lints of `[lints.clippy]` in `root`'s `Cargo.toml` each at "deny": (ok, summary line, output)."""
    missing = lints_missing(os.path.join(root, "Cargo.toml"))
    line = f"missing at deny: {', '.join(missing)}" if missing else "all ten at deny"
    return not missing, line, line


def run(args, cwd=ROOT, env=None):
    done = subprocess.run(args, cwd=cwd, capture_output=True, text=True, env=env)
    return done.returncode, done.stdout + done.stderr


def run_trees(steps):
    """Each step `(label, args, cwd, env)` run in turn: (ok when every one exits 0, each label's exit code, every output
    headed `--- label ---`, the red ones last so a red's tail shows them)."""
    greens, reds, codes = [], [], []
    for label, args, cwd, env in steps:
        code, out = run(args, cwd, env)
        codes.append(f"{label} exit {code}")
        (greens if code == 0 else reds).append(f"--- {label} ---\n{out}")
    return not reds, ", ".join(codes), "\n".join(greens + reds)


def section(out, label):
    """The part of a `run_trees` output headed `--- label ---`, or the empty text."""
    found = re.search(rf"^--- {re.escape(label)} ---\n(.*?)(?=^--- \S+ ---\n|\Z)", out, flags=re.MULTILINE | re.DOTALL)
    return found.group(1) if found else ""


def check_test(root, release, env=None):
    """`cargo test` in `root`, read for its `test result:` lines and the tests it ignored: (ok, summary line, output).
    Red with nothing run while CORPUS_WRITE is set in the environment it would run in (`file_cases_match` would rewrite
    every `expect.txt` and pass), and red on an ignored test ALLOWED_IGNORED does not name."""
    if "CORPUS_WRITE" in (os.environ if env is None else env):
        why = "CORPUS_WRITE is set: the conformance tests would rewrite each expect.txt and pass; unset it"
        return False, "refused, CORPUS_WRITE is set", why
    args = ["cargo", "test", "--offline"] + (["--release"] if release else [])
    code, out = run(args, root, env)
    results = re.findall(r"^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored", out, flags=re.MULTILINE)
    passed = sum(int(r[1]) for r in results)
    failed = sum(int(r[2]) for r in results)
    ignored = sum(int(r[3]) for r in results)
    names = re.findall(r"^test (\S+) \.\.\. ignored\b", out, flags=re.MULTILINE)
    stray = [name for name in names if name not in ALLOWED_IGNORED]
    ok = code == 0 and results and failed == 0 and passed > 0 and not stray and len(names) == ignored
    if stray:
        out += f"\nignored without an allowed reason: {', '.join(stray)} (tools/gate.py ALLOWED_IGNORED)"
    if len(names) != ignored:
        out += f"\n{ignored} ignored by the result lines, {len(names)} by name"
    for name in names:
        if name in ALLOWED_IGNORED:
            out += f"\nignored, allowed: {name}: {ALLOWED_IGNORED[name]}"
    shown = f" ({', '.join(names)})" if names else ""
    return bool(ok), f"{len(results)} binaries, {passed} passed, {failed} failed, {ignored} ignored{shown}, exit {code}", out


def beside(target, name):
    """The directory `name` beside the target directory `target`."""
    return os.path.join(os.path.dirname(os.path.abspath(target)), name)


def diff_env(env=None):
    """The environment `diff/` builds in: `diff-target` beside CARGO_TARGET_DIR when that is set, else `diff/`'s own."""
    env = dict(os.environ if env is None else env)
    target = env.get("CARGO_TARGET_DIR")
    if target:
        env["CARGO_TARGET_DIR"] = beside(target, "diff-target")
    return env


def fuzz_clippy_env(env=None):
    """The environment clippy reads `fuzz/` in: the nightly `fuzz/rust-toolchain.toml` pins (no RUSTUP_TOOLCHAIN), and
    `fuzz-clippy-target` beside CARGO_TARGET_DIR when that is set, not `fuzz-target`, whose sanitizer build clippy's
    flags would rebuild."""
    env = dict(os.environ if env is None else env)
    env.pop("RUSTUP_TOOLCHAIN", None)
    target = env.get("CARGO_TARGET_DIR")
    if target:
        env["CARGO_TARGET_DIR"] = beside(target, "fuzz-clippy-target")
    return env


def check_clippy(root, env=None):
    """`cargo clippy --all-targets -- -D warnings` in `root`, in its `diff/`, and in its `fuzz/` on the nightly
    `fuzz/rust-toolchain.toml` pins (its clippy a component of that toolchain): (ok, summary line, output)."""
    args = ["cargo", "clippy", "--offline", "--all-targets", "--", "-D", "warnings"]
    return run_trees([
        ("root", args, root, env),
        ("diff/", args, os.path.join(root, "diff"), diff_env(env)),
        ("fuzz/", args, os.path.join(root, "fuzz"), fuzz_clippy_env(env)),
    ])


class TargetsUnread(Exception):
    """The fuzz targets of `fuzz/Cargo.toml` could not be read whole, so a check over them would skip one."""


def fuzz_targets(root):
    """The fuzz targets of `root`'s `fuzz/Cargo.toml`, as `(name, path)` in the manifest's order: each `[[bin]]` table's
    `name` and `path`. The one reader of them, for `fmt` and `fuzz-smoke`. TargetsUnread unless every `[[bin]]` table
    gives both once, there is one at least, and no name is given twice."""
    with open(os.path.join(root, "fuzz", "Cargo.toml"), encoding="utf-8") as f:
        text = f.read()
    tables = re.findall(r"^\[\[bin\]\]\n(.*?)(?=^\[|\Z)", text, flags=re.MULTILINE | re.DOTALL)
    targets = []
    for table in tables:
        names = re.findall(r'^name\s*=\s*"([^"]+)"\s*$', table, flags=re.MULTILINE)
        paths = re.findall(r'^path\s*=\s*"([^"]+)"\s*$', table, flags=re.MULTILINE)
        if len(names) != 1 or len(paths) != 1:
            raise TargetsUnread(f"a `[[bin]]` table of fuzz/Cargo.toml holds {len(names)} `name` and {len(paths)} `path` "
                                "lines, not one of each")
        targets.append((names[0], paths[0]))
    if not targets or text.count("[[bin]]") != len(targets):
        raise TargetsUnread(f"fuzz/Cargo.toml names `[[bin]]` {text.count('[[bin]]')} times, the gate read "
                            f"{len(targets)} tables")
    if len({name for name, _ in targets}) != len(targets):
        raise TargetsUnread(f"fuzz/Cargo.toml names a target twice: {', '.join(name for name, _ in targets)}")
    return targets


def check_fmt(root, env=None):
    """`cargo fmt --check` in `root` and in its `diff/`, and `rustfmt --check --edition 2024` on every fuzz target
    `fuzz/Cargo.toml` names (and so on `fuzz_targets/common/mod.rs`, which a target's `mod common;` reaches) with the
    default toolchain's rustfmt (the targets' nightly carries none): (ok, summary line, output)."""
    try:
        targets = [os.path.join("fuzz", path) for _, path in fuzz_targets(root)]
    except TargetsUnread as e:
        return False, "fuzz targets unread", f"the fuzz targets: {e}"
    return run_trees([
        ("root", ["cargo", "fmt", "--check"], root, env),
        ("diff/", ["cargo", "fmt", "--check"], os.path.join(root, "diff"), env),
        ("fuzz/", ["rustfmt", "--check", "--edition", "2024"] + targets, root, env),
    ])


def check_unsafe(root, env=None):
    """`src/lib.rs` of `root` carries `#![forbid(unsafe_code)]`: (ok, summary line, output)."""
    with open(os.path.join(root, "src", "lib.rs"), encoding="utf-8") as f:
        has = re.search(r"^#!\[forbid\(unsafe_code\)\]\s*$", f.read(), flags=re.MULTILINE) is not None
    return has, "forbid present" if has else "forbid missing", "" if has else "src/lib.rs lacks #![forbid(unsafe_code)]"


IO_PATHS = ("fs", "net", "process", "env")
IO_USE = re.compile(rf"std::(?:{{[^}}]*\b(?:{'|'.join(IO_PATHS)})\b|(?:{'|'.join(IO_PATHS)})\b)")


def check_no_io(root, env=None):
    """No line under `root`'s `src/` outside a `//` comment names `std::fs`, `std::net`, `std::process` or
    `std::env`, alone or inside a `std::{..}` group: (ok, summary line, output)."""
    found = []
    for base, _, names in os.walk(os.path.join(root, "src")):
        for name in sorted(names):
            if not name.endswith(".rs"):
                continue
            path = os.path.join(base, name)
            with open(path, encoding="utf-8") as f:
                for number, line in enumerate(f, 1):
                    if not line.lstrip().startswith("//") and IO_USE.search(line):
                        found.append(f"{os.path.relpath(path, root)}:{number}: {line.strip()}")
    return not found, f"{len(found)} uses of std io" if found else "no std io", "\n".join(found)


def tool_missing(tool, name):
    """The red result of a gate tool that is not installed, else None: a check that cannot look is not green."""
    if shutil.which(tool) is None:
        return False, "not installed", f"{name} not installed: the check cannot run, so it reads red"
    return None


def check_deny(root, env=None):
    """`cargo deny check` against `root`'s `deny.toml`, over the crate and over `diff/` and `fuzz/`, each its own
    workspace and lockfile: (ok, summary line, output)."""
    missing = tool_missing("cargo-deny", "cargo-deny")
    if missing:
        return missing
    config = os.path.join(root, "deny.toml")
    steps = [("root", ["cargo", "deny", "check"], root, env)]
    for tree in ("diff", "fuzz"):
        manifest = os.path.join(root, tree, "Cargo.toml")
        steps.append((f"{tree}/", ["cargo", "deny", "--manifest-path", manifest, "--config", config, "check"], root, env))
    return run_trees(steps)


def check_audit(root, env=None):
    """`cargo audit` against `root`'s `Cargo.lock`, `diff/Cargo.lock` and `fuzz/Cargo.lock`: (ok, summary line,
    output)."""
    missing = tool_missing("cargo-audit", "cargo-audit")
    if missing:
        return missing
    steps = [("root", ["cargo", "audit"], root, env)]
    for tree in ("diff", "fuzz"):
        steps.append((f"{tree}/", ["cargo", "audit", "--file", os.path.join(root, tree, "Cargo.lock")], root, env))
    return run_trees(steps)


# A docs/SPEC.md production id heads its line in brackets: `[P-name]`. The one reader of them, which `diff/`'s
# differential asks through `--productions`.
PRODUCTION = re.compile(r"^\[(P-[a-z0-9-]+)\]", flags=re.MULTILINE)


def spec_productions(root):
    """The `[P-name]` ids that head a line of `docs/SPEC.md` in `root`."""
    with open(os.path.join(root, "docs", "SPEC.md"), encoding="utf-8") as f:
        return set(PRODUCTION.findall(f.read()))


def spec_departures(root):
    """The variant names of the Departures table of `docs/SPEC.md` in `root`: the first cell of each row of the
    table under `## Departures`."""
    with open(os.path.join(root, "docs", "SPEC.md"), encoding="utf-8") as f:
        text = f.read()
    section = re.search(r"^## Departures\n(.*?)(?=^## |\Z)", text, flags=re.MULTILINE | re.DOTALL)
    body = section.group(1) if section else ""
    return {m for m in re.findall(r"^\| ([A-Z][A-Za-z0-9]*) \|", body, flags=re.MULTILINE) if m != "Departure"}


def spec_cases(root):
    """Every case of `corpus/` in `root` as (kind, name, cited ids, departure or None), and the file cases with no
    `cites.txt`. A value case holds its `// cites:` and `// departure:` in its leading comment lines, a file case in its
    `cites.txt`."""
    cases, uncited = [], []
    values = os.path.join(root, "corpus", "value")
    for name in sorted(os.listdir(values)) if os.path.isdir(values) else []:
        if not name.endswith(".ron"):
            continue
        cites, departure = [], None
        with open(os.path.join(values, name), encoding="utf-8", newline="") as f:
            for line in f:
                if not line.startswith("//"):
                    break
                if line.startswith("// cites:"):
                    cites = [c.strip() for c in line[len("// cites:"):].split(",") if c.strip()]
                elif line.startswith("// departure:"):
                    departure = line[len("// departure:"):].strip()
        cases.append(("value", name, cites, departure))
    files = os.path.join(root, "corpus", "file")
    for name in sorted(os.listdir(files)) if os.path.isdir(files) else []:
        sheet = os.path.join(files, name, "cites.txt")
        if not os.path.isfile(sheet):
            uncited.append(name)
            continue
        cites, departure = [], None
        with open(sheet, encoding="utf-8") as f:
            for line in f:
                if line.startswith("cites:"):
                    cites = [c.strip() for c in line[len("cites:"):].split(",") if c.strip()]
                elif line.startswith("departure:"):
                    departure = line[len("departure:"):].strip()
        cases.append(("file", name, cites, departure))
    return cases, uncited


def check_spec(root, env=None):
    """`docs/SPEC.md` against `corpus/` in `root`: (ok, summary line, output naming each orphan)."""
    productions = spec_productions(root)
    variants = spec_departures(root)
    cases, uncited = spec_cases(root)
    problems = []
    cited = {c for _, _, cites, _ in cases for c in cites}
    for production in sorted(productions - cited):
        problems.append(f"production {production} is cited by no case")
    for kind, name, cites, _ in cases:
        for c in cites:
            if c not in productions:
                problems.append(f"{kind} case {name} cites {c}, which names no production of docs/SPEC.md")
        if not cites:
            problems.append(f"{kind} case {name} cites no production")
    for name in uncited:
        problems.append(f"file case {name} has no cites.txt")
    for kind, name, _, departure in cases:
        if departure is not None and departure not in variants:
            problems.append(f"{kind} case {name} names the departure {departure}, which the Departures table does not list")
    for variant in sorted(variants):
        for kind in ("value", "file"):
            if not any(k == kind and d == variant for k, _, _, d in cases):
                problems.append(f"departure {variant} has no {kind} case")
    if not productions:
        problems.append("docs/SPEC.md holds no `[P-name]` production")
    if not variants:
        problems.append("docs/SPEC.md holds no Departures table")
    count = len(cases) + len(uncited)
    line = f"{len(productions)} productions, {len(variants)} departures, {count} cases, {len(problems)} orphans"
    return not problems, line, "\n".join(problems)


def check_diff(root, env=None):
    """`cargo test` in `root`'s `diff/`, read as `test` reads it: (ok, summary line, output)."""
    return check_test(os.path.join(root, "diff"), False, diff_env(env))


TESTING = '#[cfg(feature = "testing")]'
PUB_ITEM = re.compile(r"^\s*pub (?:fn|struct|enum|trait|type|const|static|mod) (\w+)")
PUB_USE = re.compile(r"^\s*pub use ([^;]+);")
# A `pub use` whose `;` is on a later line: rustfmt wraps a long tree over several.
PUB_USE_OPEN = re.compile(r"^\s*pub use [^;]*$")
INHERENT_IMPL = re.compile(r"^impl(?:<[^>]*>)? (\w+)(?:<[^>]*>)? \{")
HOOK = re.compile(r"^\s*pub fn (\w+_for_tests)\b")
# The `testing` feature's items as `testing_items` finds them in `src/` today, pinned: `check_surface` holds
# the two equal, so an item that loses its gate at every place it is declared is still named, and probed.
TESTING_ITEMS = ("ScanEntry", "ScanPart", "ScanRead", "added_count_for_tests", "check_overwrite_for_tests",
                 "first_token_for_tests", "hold_events_for_tests", "holds_off_for_tests",
                 "lex_for_tests", "name_of_for_tests",
                 "odd_space_for_tests", "part_end_for_tests", "pending_count_for_tests", "plain_space_for_tests",
                 "scan_paths_for_tests",
                 "spans_for_tests", "switch_for_tests", "taken_count_for_tests", "walk_count_for_tests",
                 "walk_total_for_tests")


def use_names(tree):
    """The names a `pub use` tree brings in: each path's last segment, or its `as` name."""
    inner = tree.split("{", 1)[1].rsplit("}", 1)[0] if "{" in tree else tree
    return [path.strip().split(" as ")[-1].split("::")[-1].strip() for path in inner.split(",") if path.strip()]


def statement(lines, at):
    """Line `at` of `lines`, joined to the lines after it up to its `;` when it opens a `pub use` that line does not
    close: (the text, the index of its last line)."""
    text, end = lines[at], at
    if PUB_USE_OPEN.match(text):
        while ";" not in text and end + 1 < len(lines):
            end += 1
            text += lines[end]
    return text, end


def testing_items(root, listed=TESTING_ITEMS):
    """The `testing` feature's items in `root`'s `src/`: (their names sorted, each place one of them or of
    `listed` is declared `pub` without the gate). A name is the feature's when an item right under `TESTING` (past its
    other attributes) declares it, as a `pub` item, a `pub use` (read up to its `;`, however many lines rustfmt wraps it
    over) or an inherent `impl`, or when it is a `pub fn *_for_tests` anywhere; so a type whose definition and re-export
    both lose their gate is still named by its gated `impl`, and a hook that loses every gate by its name. A type that
    loses every gate is named by `listed` alone, which `check_surface` holds equal to the names found."""
    names, declared = set(), []
    for base, _, files in os.walk(os.path.join(root, "src")):
        for file in sorted(files):
            if not file.endswith(".rs"):
                continue
            path = os.path.join(base, file)
            gated = False
            with open(path, encoding="utf-8") as f:
                lines = f.readlines()
            at = 0
            while at < len(lines):
                line, end = statement(lines, at)
                number, at = at + 1, end + 1
                text = line.strip()
                if text == TESTING:
                    gated = True
                    continue
                if not text or text.startswith(("#[", "//")):
                    continue
                item, use = PUB_ITEM.match(line), PUB_USE.match(line)
                found = [item.group(1)] if item else use_names(use.group(1)) if use else []
                declared += [(name, gated, f"{os.path.relpath(path, root)}:{number}") for name in found]
                impl = INHERENT_IMPL.match(text)
                if gated:
                    names.update(found + ([impl.group(1)] if impl else []))
                hook = HOOK.match(line)
                if hook:
                    names.add(hook.group(1))
                gated = False
    return sorted(names), [f"{name} at {at}" for name, gated, at in declared
                           if (name in names or name in listed) and not gated]


def doc_pages(doc):
    """The item names `cargo doc` wrote a page for under `doc` (its `kind.name.html` files)."""
    pages = set()
    for _, _, files in os.walk(doc):
        pages.update(m.group(1) for m in (re.match(r"^[a-z]+\.(\w+)\.html$", f) for f in files) if m)
    return pages


def check_surface(root, env=None):
    """The default build exposes none of the `testing` feature's items, read three ways: every place one of
    them is declared `pub` carries the gate; a crate in a temp directory that uses `from_str` and each of them from
    scofflaw built without features has each, and nothing else, refused as an unresolved import, so `from_str` proves
    the crate was reached and an item that compiles is one the published surface carries; and `cargo doc` of the
    default build, in a temp target, writes `from_str`'s page and none of theirs: (ok, summary line, output)."""
    names, ungated = testing_items(root)
    if not names:
        return False, "no testing items found", f"no `pub` item under `{TESTING}` and no `pub fn *_for_tests` under " \
            f"{os.path.join(root, 'src')}"
    problems = [f"`pub` without `{TESTING}`: {at}" for at in ungated]
    problems += [f"in TESTING_ITEMS, gated nowhere in src/: {name}" for name in TESTING_ITEMS if name not in names]
    problems += [f"gated in src/, not in TESTING_ITEMS: {name}" for name in names if name not in TESTING_ITEMS]
    names = sorted(set(names) | set(TESTING_ITEMS))
    with tempfile.TemporaryDirectory() as probe:
        os.mkdir(os.path.join(probe, "src"))
        # The library's own lock, so the probe resolves offline to the versions the crate is built with.
        shutil.copy(os.path.join(root, "Cargo.lock"), probe)
        with open(os.path.join(probe, "Cargo.toml"), "w", encoding="utf-8") as f:
            f.write('[package]\nname = "scofflaw-surface-probe"\nversion = "0.0.0"\nedition = "2024"\n'
                    'publish = false\n\n[workspace]\n\n[dependencies]\n'
                    f'scofflaw = {{ path = {os.path.abspath(root)!r} }}\n')
        with open(os.path.join(probe, "src", "lib.rs"), "w", encoding="utf-8") as f:
            f.write("#![allow(unused_imports)]\npub use scofflaw::from_str;\n")
            f.write("".join(f"pub use scofflaw::{name};\n" for name in names))
        code, out = run(["cargo", "check", "--offline", "--lib"], probe, env)
        # A temp target: rustdoc leaves the pages of items gone since, so a shared one would hold an earlier copy's.
        doc_env = dict(os.environ if env is None else env, CARGO_TARGET_DIR=os.path.join(probe, "doc-target"))
        doc_code, doc_out = run(["cargo", "doc", "--offline", "--no-deps", "--lib"], root, doc_env)
        pages = doc_pages(os.path.join(probe, "doc-target", "doc", "scofflaw"))
    # The probe's errors, counted on its own output: an error of `cargo doc` is no probe error.
    refused = set(re.findall(r"unresolved import `scofflaw::(\w+)`", out))
    errors = len(re.findall(r"^error\[", out, flags=re.MULTILINE))
    out += f"\n--- cargo doc ---\n{doc_out}"
    reachable = [name for name in names if name not in refused]
    if reachable:
        problems.append(f"reachable without the `testing` feature: {', '.join(reachable)}")
    if code == 0 or refused != set(names) or errors != len(names):
        problems.append(f"the probe: {len(refused)} of {len(names)} refused, {errors} errors, exit {code}")
    documented = sorted(pages & set(names))
    if documented:
        problems.append(f"in the default build's docs: {', '.join(documented)}")
    if doc_code != 0 or "from_str" not in pages:
        problems.append(f"cargo doc exit {doc_code}, from_str's page {'written' if 'from_str' in pages else 'missing'}")
    line = (f"{len(names)} testing items, {len(ungated)} ungated in source, {len(refused)} refused without `testing`, "
            f"{errors} errors, exit {code}, {len(documented)} in the docs, doc exit {doc_code}")
    return not problems, line, "\n".join([out] + problems)


# The gate's fuzz time: a minute for `differential`, which holds the decoder against RON, and a third of that for each
# target that holds the library against itself (the fix plan of 2026-12-11, change 1).
FUZZ_SECONDS = 60
FUZZ_SECONDS_SELF = 20


class InputUnread(Exception):
    """`diff/`'s `MAX_INPUT` could not be read as one statement, so libFuzzer's `-max_len` would be a guess."""


def max_input(root):
    """`MAX_INPUT` of `root`'s `diff/src/generator.rs`, the one statement of the longest text a case holds; InputUnread
    unless the file holds it exactly once."""
    with open(os.path.join(root, "diff", "src", "generator.rs"), encoding="utf-8") as f:
        found = re.findall(r"^pub const MAX_INPUT: usize = (\d+);$", f.read(), flags=re.MULTILINE)
    if len(found) != 1:
        raise InputUnread(f"diff/src/generator.rs holds {len(found)} `pub const MAX_INPUT: usize = N;` lines, not one")
    return int(found[0])


def fuzz_max_len(root):
    """The `-max_len` libFuzzer runs with: `MAX_INPUT` and the input's first byte, which names its type."""
    return max_input(root) + 1


class ZooUnread(Exception):
    """The zoo's `TYPES` could not be read whole, so a seed's type byte would name another type."""


def zoo_types(root):
    """The zoo's type names in `TYPES` order, read from the `zoo! {..}` call in `root`'s `tests/zoo/mod.rs`; ZooUnread
    unless every `=>` of the call is a line the read takes, so no type is skipped and no index shifts."""
    with open(os.path.join(root, "tests", "zoo", "mod.rs"), encoding="utf-8") as f:
        text = f.read()
    call = re.search(r"^zoo! \{\n(.*?)^\}", text, flags=re.MULTILINE | re.DOTALL)
    if call is None:
        raise ZooUnread("tests/zoo/mod.rs holds no `zoo! {` call")
    types = re.findall(r'^\s*"([^"]+)" =>', call.group(1), flags=re.MULTILINE)
    arms = call.group(1).count("=>")
    if len(types) != arms or not types:
        raise ZooUnread(f"the zoo! call holds {arms} types, the gate read {len(types)} of them")
    return types


class SeedsUnwritten(Exception):
    """A `corpus/value` case's seed could not be written: its type is not in the zoo's `TYPES`, or its index does not fit
    the seed's first byte."""


def write_seeds(root):
    """`root`'s `fuzz/seeds/` emptied and written again from `corpus/value`: one file a case, named for it, holding its
    type's index in `TYPES` as one byte and then the case's text. Returns the count; SeedsUnwritten when a case's type
    cannot be named so."""
    types = zoo_types(root)
    seeds = os.path.join(root, "fuzz", "seeds")
    shutil.rmtree(seeds, ignore_errors=True)
    os.makedirs(seeds)
    values = os.path.join(root, "corpus", "value")
    count = 0
    for name in sorted(os.listdir(values)):
        if not name.endswith(".ron"):
            continue
        with open(os.path.join(values, name), "rb") as f:
            data = f.read()
        heads = data.decode("utf-8").split("\n")
        ty = next((line[len("// type:"):].strip() for line in heads if line.startswith("// type:")), None)
        if ty not in types:
            raise SeedsUnwritten(f"corpus/value/{name}: type {ty!r} is not in the zoo's TYPES")
        if types.index(ty) > 255:
            raise SeedsUnwritten(f"the zoo holds more than 256 types: a seed's first byte cannot name {ty}")
        with open(os.path.join(seeds, name[: -len(".ron")]), "wb") as f:
            f.write(bytes([types.index(ty)]) + data)
        count += 1
    return count


def encode_files(flags, files):
    """A file set as `fuzz/fuzz_targets/common/mod.rs` reads one: the flags byte, then each `(name, text)` as the name,
    `0xFE` and the text, the files split at `0xFF`."""
    out = bytearray([flags])
    for no, (name, text) in enumerate(files):
        if no:
            out.append(0xFF)
        out += name.encode() + b"\xfe" + text.encode()
    return bytes(out)


def file_case_sets(root):
    """Each `corpus/file/<case>/` of `root` as `(case, [(name, text)])`, its `*.scaffold` files in name order, their
    bytes kept as they stand; a case with no such file, or with one that is not UTF-8 (the targets skip such an input),
    is left out."""
    cases = os.path.join(root, "corpus", "file")
    sets = []
    for case in sorted(os.listdir(cases)):
        files = []
        try:
            for name in sorted(n for n in os.listdir(os.path.join(cases, case)) if n.endswith(".scaffold")):
                with open(os.path.join(cases, case, name), "rb") as f:
                    files.append((name, f.read().decode("utf-8")))
        except UnicodeDecodeError:
            continue
        if files:
            sets.append((case, files))
    return sets


FILE_SEEDS = {"read": "seeds-read", "reread": "seeds-reread", "fields": "seeds-fields"}


def write_file_seeds(root):
    """The seeds of the `read`, `reread` and `fields` targets, each directory of FILE_SEEDS under `root`'s `fuzz/`
    emptied and written again from the conformance corpus, never by hand. Returns each target's count.

    - `read`: each file case as one file set, once with no flags and once with small limits (the flags
      `common/mod.rs` reads).
    - `reread`: each case against the next (two sets split at `0xFD`), each against itself with its first digit
      changed, and each that holds two digits side by side against itself with a space put between the first such
      two (a space that holds two tokens apart, the change the re-read once missed).
    - `fields`: every part-like text in the file cases and the value cases, with a field name and a value, split at
      `0xFF`."""
    made = {}
    for target, name in FILE_SEEDS.items():
        made[target] = os.path.join(root, "fuzz", name)
        shutil.rmtree(made[target], ignore_errors=True)
        os.makedirs(made[target])

    def write(target, name, data):
        with open(os.path.join(made[target], name), "wb") as f:
            f.write(data)

    sets = file_case_sets(root)
    texts = set()
    for no, (case, files) in enumerate(sets):
        write("read", case, encode_files(0, files))
        write("read", case + "-small", encode_files(0b1010_0001, files))
        following = sets[(no + 1) % len(sets)][1]
        write("reread", case + "-next", encode_files(0, files) + b"\xfd" + encode_files(0, following)[1:])
        edited = [(n, re.sub(r"\d", lambda m: str((int(m.group()) + 1) % 10), t, count=1)) for n, t in files]
        write("reread", case + "-edit", encode_files(0, files) + b"\xfd" + encode_files(0, edited)[1:])
        apart = [(n, re.sub(r"(?<=\d)(?=\d)", " ", t, count=1)) for n, t in files]
        if apart != files:
            write("reread", case + "-apart", encode_files(0, files) + b"\xfd" + encode_files(0, apart)[1:])
        for _, text in files:
            texts.update(re.findall(r"[A-Z][A-Za-z]*\([^()\[\]]*\)", text))
    values = os.path.join(root, "corpus", "value")
    for name in sorted(os.listdir(values)):
        if not name.endswith(".ron"):
            continue
        with open(os.path.join(values, name), "rb") as f:
            lines = f.read().decode("utf-8").splitlines(keepends=True)
        body = "".join(line for line in lines if not line.startswith("//")).strip()
        if body[:1].isascii() and body[:1].isupper() and "(" in body and len(body) < 512:
            texts.add(body)
    for no, text in enumerate(sorted(texts)):
        named = re.findall(r"([a-z_][a-z0-9_]*)\s*:", text) or ["0"]
        for field in sorted(set(named))[:3] + ["0"]:
            write("fields", f"t{no}-{field}", text.encode() + b"\xff" + field.encode() + b"\xff" + b"-42")
    return {target: len(os.listdir(path)) for target, path in made.items()}


# How the gate runs each fuzz target `fuzz/Cargo.toml` names: its seconds, the directory of `fuzz/` its seeds are
# written to, and its `-max_len` (a function of the root). `differential`'s length is `diff/`'s `MAX_INPUT` and the
# type byte; the others' are the lengths `fuzz/README.md` runs them at. A target the manifest names and this table does
# not reads red, and so does one this table names and the manifest does not: no target is run by a guess.
FUZZ_RUNS = {
    "differential": (FUZZ_SECONDS, "seeds", lambda root: fuzz_max_len(root)),
    "read": (FUZZ_SECONDS_SELF, FILE_SEEDS["read"], lambda root: 8192),
    "reread": (FUZZ_SECONDS_SELF, FILE_SEEDS["reread"], lambda root: 8192),
    "fields": (FUZZ_SECONDS_SELF, FILE_SEEDS["fields"], lambda root: 4096),
}


def fuzz_env(env=None):
    """The environment `fuzz/` builds in: `fuzz-target` beside CARGO_TARGET_DIR when that is set, else `fuzz/`'s own."""
    env = dict(os.environ if env is None else env)
    target = env.pop("CARGO_TARGET_DIR", None)
    if target:
        env["FUZZ_TARGET_DIR"] = beside(target, "fuzz-target")
    # The library's stable toolchain must not reach the fuzz build: `fuzz/rust-toolchain.toml` picks its nightly.
    env.pop("RUSTUP_TOOLCHAIN", None)
    return env


def fuzz_toolchain(root):
    """The channel `root`'s `fuzz/rust-toolchain.toml` pins."""
    with open(os.path.join(root, "fuzz", "rust-toolchain.toml"), encoding="utf-8") as f:
        found = re.search(r'^channel\s*=\s*"([^"]+)"', f.read(), flags=re.MULTILINE)
    return found.group(1) if found else None


def fuzz_run(root, env, target, seconds, seeds, max_len):
    """`cargo fuzz run target` in `root`'s `fuzz/` for `seconds` from the seeds directory `seeds` and a corpus in a temp
    directory, in the environment `fuzz_env` made: (ok, what it did, output). A crash's input is kept in
    `fuzz/artifacts/<target>/`."""
    fuzz = os.path.join(root, "fuzz")
    args = ["cargo", "fuzz", "run"]
    if "FUZZ_TARGET_DIR" in env:
        args += ["--target-dir", env["FUZZ_TARGET_DIR"]]
    artifacts = os.path.join(fuzz, "artifacts", target)
    os.makedirs(artifacts, exist_ok=True)
    with tempfile.TemporaryDirectory() as found:
        args += [target, found, os.path.join(fuzz, seeds), "--",
                 f"-max_total_time={seconds}", f"-max_len={max_len}",
                 f"-artifact_prefix={os.path.join(artifacts, '')}"]
        code, out = run(args, fuzz, env)
    runs = re.findall(r"^Done (\d+) runs in (\d+) second", out, flags=re.MULTILINE)
    did = f"{runs[-1][0]} runs in {runs[-1][1]} s" if runs else "no run finished"
    ok = code == 0 and bool(runs)
    if not ok:
        # A crash's backtrace runs to thousands of characters and the gate prints a red's tail: the panic and the
        # input's file are repeated last, so the red names the disagreement however the output is cut.
        panic = re.search(r"^thread '.*?' .*?panicked at .*?(?=^\s*$|^==\d+==|^\s+#\d)", out,
                          flags=re.MULTILINE | re.DOTALL)
        unit = re.findall(r"^.*Test unit written to .*$", out, flags=re.MULTILINE)
        out = "\n".join([out, "", "the crash, repeated:"] + ([panic.group(0).strip()] if panic else []) + unit)
    return ok, f"{did}, exit {code}", out


def check_fuzz_smoke(root, env=None):
    """`cargo fuzz run` of every target `root`'s `fuzz/Cargo.toml` names, each in turn as FUZZ_RUNS says (its seconds,
    its fresh seeds, its `-max_len`), each exit 0: (ok, summary line, output), each target's output headed
    `--- target ---`, the red ones last. It writes the seeds directories and makes `fuzz/artifacts/<target>/`, where
    libFuzzer keeps a crash's input; the corpus each run grows is a temp directory's."""
    missing = tool_missing("cargo-fuzz", "cargo-fuzz")
    if missing:
        return missing
    channel = fuzz_toolchain(root)
    code, out = run(["rustup", "toolchain", "list"], root, env)
    if code != 0:
        return False, f"rustup exit {code}", f"`rustup toolchain list` exited {code}, so the fuzz toolchain is unknown\n{out}"
    if channel is None or not any(line.startswith(channel) for line in out.splitlines()):
        return False, "not installed", f"the fuzz toolchain {channel} is not installed\n{out}"
    try:
        targets = [name for name, _ in fuzz_targets(root)]
    except TargetsUnread as e:
        return False, "fuzz targets unread", f"the fuzz targets: {e}"
    unrun = [target for target in targets if target not in FUZZ_RUNS]
    if unrun:
        return False, "a target with no run", (f"fuzz/Cargo.toml names the fuzz target {', '.join(unrun)}, which "
                                               "FUZZ_RUNS of tools/gate.py does not say how to run")
    gone = [target for target in FUZZ_RUNS if target not in targets]
    if gone:
        return False, "a run with no target", (f"FUZZ_RUNS of tools/gate.py runs the fuzz target {', '.join(gone)}, which "
                                               "fuzz/Cargo.toml does not name")
    try:
        seeds = {"differential": write_seeds(root), **write_file_seeds(root)}
    except ZooUnread as e:
        return False, "the zoo's TYPES unread", f"the zoo's TYPES: {e}"
    except SeedsUnwritten as e:
        return False, "seeds unwritten", f"fuzz/seeds: {e}"
    try:
        max_lens = {target: FUZZ_RUNS[target][2](root) for target in targets}
    except InputUnread as e:
        return False, "MAX_INPUT unread", f"diff/'s MAX_INPUT: {e}"
    env = fuzz_env(env)
    greens, reds, lines = [], [], []
    for target in targets:
        seconds, directory, _ = FUZZ_RUNS[target]
        ok, did, out = fuzz_run(root, env, target, seconds, directory, max_lens[target])
        lines.append(f"{target} {seeds[target]} seeds, {did}")
        (greens if ok else reds).append(f"--- {target} ---\n{out}")
    return not reds, "; ".join(lines), "\n".join(greens + reds)


# ---- the plants: each writes one fault into a copy of the crate ----


def edit(path, old, new):
    """`path` with its one `old` made `new`; refuses with `anchor not found once` otherwise."""
    with open(path, encoding="utf-8", newline="") as f:
        text = f.read()
    assert text.count(old) == 1, f"{path}: anchor not found once: {old!r}"
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(text.replace(old, new))


def append(path, text):
    with open(path, "a", encoding="utf-8") as f:
        f.write(text)


def plant_test(copy):
    append(os.path.join(copy, "tests", "planted.rs"),
           "#[test]\nfn planted_failure() {\n    assert!(false, \"planted_failure\");\n}\n")


def plant_ignored(copy):
    append(os.path.join(copy, "tests", "planted.rs"), "#[test]\n#[ignore]\nfn planted_ignored() {}\n")


def plant_corpus_write(copy):
    """Nothing in the copy: the control runs the test check with CORPUS_WRITE=1 in its environment."""


def plant_ignored_doctest(copy):
    """An ignored doctest: libtest names it `src/lib.rs - planted_doctest (line N)`, which the read of names skips."""
    append(os.path.join(copy, "src", "lib.rs"), "\n/// ```ignore\n/// planted\n/// ```\npub fn planted_doctest() {}\n")


def plant_unwrap(copy):
    append(os.path.join(copy, "src", "lib.rs"), "\npub fn planted(x: Option<u8>) -> u8 {\n    x.unwrap()\n}\n")


def plant_diff_unused(copy):
    append(os.path.join(copy, "diff", "src", "lib.rs"), "\npub fn planted_lint() {\n    let planted_unused = 1;\n}\n")


def plant_fuzz_unused(copy):
    append(os.path.join(copy, "fuzz", "fuzz_targets", "differential.rs"),
           "\nfn planted_fuzz_lint() {\n    let planted_fuzz_unused = 1;\n}\n")


def plant_misformat(copy):
    append(os.path.join(copy, "src", "lib.rs"), "\npub   fn   planted_format( )   {   }\n")


def plant_diff_misformat(copy):
    append(os.path.join(copy, "diff", "src", "lib.rs"), "\npub   fn   planted_diff_format( )   {   }\n")


def plant_fuzz_misformat(copy):
    append(os.path.join(copy, "fuzz", "fuzz_targets", "differential.rs"), "\nfn   planted_fuzz_format( )   {   }\n")


def plant_read_misformat(copy):
    """A misformatted line in a target other than the first: the format check reads every target the manifest names."""
    append(os.path.join(copy, "fuzz", "fuzz_targets", "read.rs"), "\nfn   planted_read_format( )   {   }\n")


def plant_common_misformat(copy):
    """A misformatted line in the module the file-set targets share, which no `[[bin]]` names."""
    append(os.path.join(copy, "fuzz", "fuzz_targets", "common", "mod.rs"), "\nfn   planted_common_format( )   {   }\n")


def plant_bin_unread(copy):
    """A `[[bin]]` table of the copy's fuzz manifest with no `path`, so the read of the targets cannot be whole."""
    edit(os.path.join(copy, "fuzz", "Cargo.toml"), 'path = "fuzz_targets/fields.rs"\n', "")


def plant_no_forbid(copy):
    edit(os.path.join(copy, "src", "lib.rs"), "#![forbid(unsafe_code)]", "")


def cite_lines(copy):
    """Every case's cites file of the copy, as (path, prefix): a value case's `// cites:`, a file case's `cites:`."""
    values = os.path.join(copy, "corpus", "value")
    sheets = [(os.path.join(values, n), "// cites:") for n in sorted(os.listdir(values)) if n.endswith(".ron")]
    files = os.path.join(copy, "corpus", "file")
    sheets += [(os.path.join(files, n, "cites.txt"), "cites:") for n in sorted(os.listdir(files))]
    return sheets


def plant_spec(copy):
    """Every case stops citing `P-string-escape`: the production is then cited by none."""
    for path, prefix in cite_lines(copy):
        with open(path, encoding="utf-8", newline="") as f:
            lines = f.read().split("\n")
        for at, line in enumerate(lines):
            if line.startswith(prefix):
                kept = [c.strip() for c in line[len(prefix):].split(",") if c.strip() != "P-string-escape"]
                lines[at] = prefix + (" " + ", ".join(kept) if kept else "")
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write("\n".join(lines))


def plant_value_case(copy, name, heads):
    with open(os.path.join(copy, "corpus", "value", name), "w", encoding="utf-8") as f:
        f.write("".join(f"// {head}\n" for head in heads) + "1\n")


def plant_unknown_cite(copy):
    plant_value_case(copy, "planted_cite.ron", ["cites: P-text, P-planted-nonesuch", "type: i32"])


def plant_no_cites(copy):
    plant_value_case(copy, "planted_uncited.ron", ["type: i32"])


def plant_unlisted_departure(copy):
    plant_value_case(copy, "planted_departure.ron", ["cites: P-text", "departure: PlantedNoSuch", "type: i32"])


def plant_no_departure_case(kind):
    """Every `kind` case of the copy stops naming the departure `TooDeep`: the variant then has no `kind` case."""
    def plant(copy):
        dropped = 0
        head = "// departure: TooDeep\n" if kind == "value" else "departure: TooDeep\n"
        for path, prefix in cite_lines(copy):
            if (prefix == "// cites:") != (kind == "value"):
                continue
            with open(path, encoding="utf-8", newline="") as f:
                text = f.read()
            dropped += text.count(head)
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(text.replace(head, ""))
        assert dropped > 0, f"no {kind} case names TooDeep: anchor not found once"
    return plant


def plant_no_productions(copy):
    path = os.path.join(copy, "docs", "SPEC.md")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    assert PRODUCTION.search(text), "docs/SPEC.md: anchor not found once"
    with open(path, "w", encoding="utf-8") as f:
        f.write(re.sub(r"^\[P-", "[Q-", text, flags=re.MULTILINE))


def plant_no_departures(copy):
    edit(os.path.join(copy, "docs", "SPEC.md"), "\n## Departures\n", "\n## Departures, planted away\n")


def plant_uncited_file_case(copy):
    os.mkdir(os.path.join(copy, "corpus", "file", "planted_uncited"))
    append(os.path.join(copy, "corpus", "file", "planted_uncited", "a.scaffold"), "[]\n")


def plant_io(copy):
    append(os.path.join(copy, "src", "lib.rs"), "\nuse std::fs;\n")


def plant_ungated_hook(copy):
    """The copy's `name_of_for_tests` and its `pub use` lose their `testing` gate, each keeping its `doc(hidden)`: the
    hook is public by default."""
    for name, old in (
        ("flatten.rs", '#[cfg(feature = "testing")]\n#[doc(hidden)]\npub fn name_of_for_tests('),
        ("lib.rs", '#[cfg(feature = "testing")]\n#[doc(hidden)]\npub use flatten::name_of_for_tests;'),
    ):
        edit(os.path.join(copy, "src", name), old, old.removeprefix('#[cfg(feature = "testing")]\n'))


def plant_ungated_type(copy):
    """The copy's `ScanPart` left ungated: its definition loses its gate and it is re-exported on a line of its own
    without one; its `impl` keeps its gate."""
    plant_ungated_definition(copy)
    edit(os.path.join(copy, "src", "lib.rs"), "pub use scan::{ScanEntry, ScanPart, ScanRead, scan_paths_for_tests};\n",
         "pub use scan::{ScanEntry, ScanRead, scan_paths_for_tests};\npub use scan::ScanPart;\n")


def plant_ungated_definition(copy):
    """The copy's `ScanPart` definition loses its gate; its re-export keeps its own, so the build still hides it."""
    edit(os.path.join(copy, "src", "scan.rs"), '#[cfg(feature = "testing")]\n#[derive(Debug, Clone, PartialEq, Eq)]\n'
         'pub struct ScanPart {', '#[derive(Debug, Clone, PartialEq, Eq)]\npub struct ScanPart {')


def plant_ungated_everywhere(copy):
    """The copy's `ScanPart` loses its gate at its definition, its `impl` and its re-export: no gate in `src/` names
    it, so only `TESTING_ITEMS` does."""
    plant_ungated_type(copy)
    edit(os.path.join(copy, "src", "scan.rs"), '#[cfg(feature = "testing")]\nimpl ScanPart {', "impl ScanPart {")


def plant_wrapped_use(copy):
    """The copy's re-export of the lexer's hooks loses its gate and is wrapped over lines, as rustfmt wraps a long
    tree: the source read must take it up to its `;`."""
    edit(os.path.join(copy, "src", "lib.rs"), '#[cfg(feature = "testing")]\n#[doc(hidden)]\npub use lex::{\n'
         "    first_token_for_tests, lex_for_tests, odd_space_for_tests, plain_space_for_tests, spans_for_tests,\n};\n",
         "#[doc(hidden)]\npub use lex::{\n    first_token_for_tests,\n    lex_for_tests,\n    odd_space_for_tests,\n"
         "    plain_space_for_tests,\n    spans_for_tests,\n};\n")


def plant_unlisted_item(copy):
    """A gated `pub fn` in the copy that `TESTING_ITEMS` does not list."""
    append(os.path.join(copy, "src", "lib.rs"), '\n#[cfg(feature = "testing")]\npub fn planted_unlisted() {}\n')


def plant_doc_error(copy):
    """An import only `cargo doc` reads (`cfg(doc)`) that resolves to nothing: an `error[E0432]` of rustdoc's, none of
    the probe's."""
    append(os.path.join(copy, "src", "lib.rs"), "\n#[cfg(doc)]\npub use crate::planted_nonesuch;\n")


def doc_error_alone(out):
    """The rustdoc control's red: `cargo doc` named as failing and the probe not, so its error was not counted as the
    probe's."""
    return re.search(r"^cargo doc exit [1-9]", out, flags=re.MULTILINE) is not None and "\nthe probe: " not in out


def plant_documented_hook(copy):
    """The copy's `name_of_for_tests` loses every gate and its `doc(hidden)`, at its definition and its re-export: the
    docs carry it."""
    plant_ungated_hook(copy)
    edit(os.path.join(copy, "src", "flatten.rs"), "#[doc(hidden)]\npub fn name_of_for_tests(",
         "pub fn name_of_for_tests(")
    edit(os.path.join(copy, "src", "lib.rs"), "#[doc(hidden)]\npub use flatten::name_of_for_tests;",
         "pub use flatten::name_of_for_tests;")


def plant_no_testing_items(copy):
    """No item of the copy's `src/` is the feature's: each `testing` gate names another feature, each hook another
    name."""
    changed = 0
    for base, _, names in os.walk(os.path.join(copy, "src")):
        for name in names:
            path = os.path.join(base, name)
            with open(path, encoding="utf-8", newline="") as f:
                text = f.read()
            planted = text.replace(TESTING, '#[cfg(feature = "planted")]').replace("_for_tests", "_for_planted")
            changed += planted != text
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(planted)
    assert changed > 0, "src/: anchor not found once: no testing item"


def plant_rustup_fails(copy):
    """A `rustup` that exits 3, in the copy's `planted-bin/`, which the control puts first on PATH."""
    os.mkdir(os.path.join(copy, "planted-bin"))
    stub = os.path.join(copy, "planted-bin", "rustup")
    with open(stub, "w", encoding="utf-8") as f:
        f.write("#!/bin/sh\necho planted rustup >&2\nexit 3\n")
    os.chmod(stub, 0o755)


def rustup_planted_first(root, env):
    return check_fuzz_smoke(root, dict(env, PATH=os.path.join(root, "planted-bin") + os.pathsep + env["PATH"]))


def plant_seed_type(copy):
    """A value case of the copy naming a type the zoo does not hold."""
    plant_value_case(copy, "planted_seed_type.ron", ["cites: P-text", "type: PlantedNoSuch"])


def plant_zoo_past_256(copy):
    """The copy's `zoo!` call opened with 256 more arms, so every real type's index in `TYPES` is past a byte's 255: a
    seed's first byte cannot name the first case's type (the second of `SeedsUnwritten`'s refusals)."""
    pad = "".join(f'    "PlantedPad{i}" => i32,\n' for i in range(256))
    edit(os.path.join(copy, "tests", "zoo", "mod.rs"), "zoo! {\n", "zoo! {\n" + pad)


def plant_max_input_twice(copy):
    append(os.path.join(copy, "diff", "src", "generator.rs"), "\npub const MAX_INPUT: usize = 1;\n")


def one_zoo_arm_unread(out):
    """The zoo control's red: the gate read one type fewer than this tree's `zoo!` call holds, counted here, so the
    marker follows the zoo's size."""
    found = re.search(r"the zoo! call holds (\d+) types, the gate read (\d+) of them", out)
    try:
        held = len(zoo_types(ROOT))
    except ZooUnread:
        return False
    return found is not None and (int(found.group(1)), int(found.group(2))) == (held, held - 1)


def plant_fifth_target(copy):
    """A fifth target in the copy's fuzz manifest, a copy of `fields`, which FUZZ_RUNS does not say how to run."""
    targets = os.path.join(copy, "fuzz", "fuzz_targets")
    shutil.copy(os.path.join(targets, "fields.rs"), os.path.join(targets, "planted.rs"))
    append(os.path.join(copy, "fuzz", "Cargo.toml"),
           '\n[[bin]]\nname = "planted"\npath = "fuzz_targets/planted.rs"\ntest = false\ndoc = false\nbench = false\n')


def plant_last_part_dropped(copy):
    """The copied library's `read_owned` keeps every part of a line but its last: the `read` target must see the hot
    read and the kept read differ."""
    old = "                    .map(|part| KeptPart {\n"
    edit(os.path.join(copy, "src", "lib.rs"), old, "                    .take(line.parts.len().saturating_sub(1))\n" + old)


def plant_child_without_verbs(copy):
    """The copied flattener gives a child its parent's parts and none of its parent's `uses` verbs: the `read` target
    must see a child of `from` alone read otherwise than its parent. The two reads and the re-read agree
    with each other on such a line, so no check before that one saw it."""
    old = "            line.as_mixin = std::sync::OnceLock::new();\n"
    edit(os.path.join(copy, "src", "flatten.rs"), old, old + "            line.uses.clear();\n")


def plant_added_unlisted(copy):
    """The copied library's `reread` never lists an added entry: the `reread` target must see the re-read one way
    disagree with the re-read the other."""
    edit(os.path.join(copy, "src", "reread.rs"), "None => changes.added.push(entry.id.clone()),", "None => {}")


def plant_space_squeezed_out(copy):
    """The copied library's re-read squeezes out the space that holds two tokens apart, as an earlier version did: the
    `reread` target must see an entry unlisted though its part decodes otherwise."""
    edit(os.path.join(copy, "src", "reread.rs"), "                out.push(' ');\n", "")


def plant_int_off_by_one(copy):
    """The copied library's `write_int` writes one more than it was asked: the `fields` target must read back
    another integer."""
    edit(os.path.join(copy, "src", "fields.rs"), "    write_value(text, field, &to.to_string())\n}",
         "    write_value(text, field, &to.wrapping_add(1).to_string())\n}")


def plant_no_zlib(copy):
    # A licence some crate holds alone: foldhash is Zlib only. Dropping MIT read green on 2026-11-19, the first run with
    # cargo-deny installed, because every crate that is MIT is also Apache-2.0.
    edit(os.path.join(copy, "deny.toml"), ', "Zlib"]', "]")


def plant_ban(name):
    """The copy's `deny.toml` bans the crate `name`."""
    def plant(copy):
        edit(os.path.join(copy, "deny.toml"), 'wildcards = "deny"\n', f'wildcards = "deny"\ndeny = ["{name}"]\n')
    return plant


def plant_smallvec(tree):
    """`smallvec 1.6.0` (RUSTSEC-2021-0003) added to the copy's lockfile of `tree` ("" for the crate's own)."""
    def plant(copy):
        append(os.path.join(copy, tree, "Cargo.lock"),
               '\n[[package]]\nname = "smallvec"\nversion = "1.6.0"\n'
               'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
               'checksum = "' + "0" * 64 + '"\n')
    return plant


def plant_true_is_false(copy):
    """The copied library reads `true` as `false` where a bool is read: the differential must see it."""
    old = '(Token::Ident("true"), pos) => place_err(self.text(), visitor.visit_bool(true), pos)'
    edit(os.path.join(copy, "src", "de.rs"), old, old.replace("visit_bool(true)", "visit_bool(false)"))


def plant_every_refusal_underscore(copy):
    """The copied lexer names every departure it refuses by `Underscore`: the differential must see a refusal the text
    does not show, where before it took any departure for agreement."""
    edit(os.path.join(copy, "src", "lex.rs"), "self.error_at(ErrorKind::Refused(departure), at)",
         "self.error_at(ErrorKind::Refused(if at == usize::MAX { departure } else { Departure::Underscore }), at)")


def plant_no_char(copy):
    """The copied generator's char branch writes its char but counts no P-char: no kept case wrote it."""
    edit(os.path.join(copy, "diff", "src", "generator.rs"), '        self.hit("P-char");\n', "")


def plant_zoo_unread(copy):
    """One arm of the copy's `zoo!` call the gate's read does not take: its `TYPES` count disagrees."""
    edit(os.path.join(copy, "tests", "zoo", "mod.rs"), '    "Grid" => Vec<Vec<i32>>,\n', '    "Grid"=> Vec<Vec<i32>>,\n')


def plant_odd_space_missing(copy):
    """`diff/`'s list of odd spaces without U+2029."""
    edit(os.path.join(copy, "diff", "src", "generator.rs"),
         "ODD_SPACES: [u32; 7] = [0x0B, 0x0C, 0x85, 0x200E, 0x200F, 0x2028, 0x2029];",
         "ODD_SPACES: [u32; 6] = [0x0B, 0x0C, 0x85, 0x200E, 0x200F, 0x2028];")


def plant_lints(copy):
    path = os.path.join(copy, "Cargo.toml")
    edit(path, 'panic = "deny"', 'panic = "warn"')
    edit(path, 'string_slice = "deny"\n', "")


# ---- the one table ----


class Control:
    """A plant, the text the check's red output must then hold (or `(tree, text)`: within that tree's `--- tree ---`
    section; or a function of the output, where the text is counted from this tree), what the plant does, and, where
    the control runs the check another way, how."""

    def __init__(self, plant, marker, what, run=None):
        self.plant, self.marker, self.what, self.run = plant, marker, what, run

    def fired(self, out):
        if callable(self.marker):
            return self.marker(out)
        if isinstance(self.marker, tuple):
            tree, text = self.marker
            return text in section(out, tree)
        return self.marker in out


class Check:
    """A check's name, what it holds, its function on a directory and an environment, and its controls."""

    def __init__(self, name, what, check, controls):
        self.name, self.what, self.check, self.controls = name, what, check, controls


CHECKS = (
    Check("test", "`cargo test`, each `test result:` line read, none failed, and no test ignored but ALLOWED_IGNORED's; "
          "refused with nothing run while CORPUS_WRITE is set (it makes `tests/conformance.rs` rewrite each file case's "
          "`expect.txt` and pass)", lambda root, env: check_test(root, False, env), (
              Control(plant_test, "planted_failure", "a failing test"),
              Control(plant_corpus_write, "CORPUS_WRITE is set", "CORPUS_WRITE=1 in the environment",
                      lambda root, env: check_test(root, False, dict(env, CORPUS_WRITE="1"))),
              Control(plant_ignored, "ignored without an allowed reason: planted_ignored", "an `#[ignore]` test"),
              Control(plant_ignored_doctest, " ignored by the result lines, ",
                      "an ignored doctest, whose name holds spaces the read of names does not take"),
          )),
    Check("test --release", "`cargo test --release`, read as `test` reads it", lambda root, env: check_test(root, True, env), (
        Control(plant_test, "planted_failure", "a failing test"),
    )),
    Check("clippy", "`cargo clippy --all-targets -- -D warnings` in the crate, in `diff/`, and in `fuzz/` on its pinned "
          "nightly", check_clippy, (
              Control(plant_unwrap, ("root", "#unwrap_used"), "an `.unwrap()` in `src`"),
              Control(plant_diff_unused, ("diff/", "planted_unused"), "an unused variable in `diff/src`"),
              Control(plant_fuzz_unused, ("fuzz/", "planted_fuzz_unused"), "an unused variable in the fuzz target"),
          )),
    Check("fmt", "`cargo fmt --check` in the crate and in `diff/`, `rustfmt --check --edition 2024` on every fuzz target "
          "`fuzz/Cargo.toml` names and on the module they share", check_fmt, (
              Control(plant_misformat, ("root", "planted_format"), "a misformatted line in `src`"),
              Control(plant_diff_misformat, ("diff/", "planted_diff_format"), "a misformatted line in `diff/src`"),
              Control(plant_fuzz_misformat, ("fuzz/", "planted_fuzz_format"),
                      "a misformatted line in the `differential` target"),
              Control(plant_read_misformat, ("fuzz/", "planted_read_format"), "a misformatted line in the `read` target"),
              Control(plant_common_misformat, ("fuzz/", "planted_common_format"),
                      "a misformatted line in `fuzz_targets/common/mod.rs`, which the file-set targets share"),
              Control(plant_bin_unread, "a `[[bin]]` table of fuzz/Cargo.toml holds 1 `name` and 0 `path` lines",
                      "a `[[bin]]` table of `fuzz/Cargo.toml` with no `path`"),
          )),
    Check("spec", "`docs/SPEC.md` and `corpus/` agree: every `[P-name]` production is cited by a case, every cite names "
          "a production, every case cites one, every file case has a `cites.txt`, every departure a case names is in the "
          "Departures table, and every variant of that table has a value case and a file case", check_spec, (
              Control(plant_spec, "production P-string-escape is cited by no case", "no case cites P-string-escape"),
              Control(plant_unknown_cite, "cites P-planted-nonesuch, which names no production",
                      "a case citing a production SPEC.md lacks"),
              Control(plant_no_cites, "value case planted_uncited.ron cites no production", "a case citing nothing"),
              Control(plant_uncited_file_case, "file case planted_uncited has no cites.txt",
                      "a file case with no cites.txt"),
              Control(plant_unlisted_departure, "names the departure PlantedNoSuch, which the Departures table does not list",
                      "a case naming a departure the table lacks"),
              Control(plant_no_departure_case("value"), "departure TooDeep has no value case",
                      "no value case naming TooDeep"),
              Control(plant_no_departure_case("file"), "departure TooDeep has no file case",
                      "no file case naming TooDeep"),
              Control(plant_no_productions, "docs/SPEC.md holds no `[P-name]` production", "SPEC.md's ids as `[Q-`"),
              Control(plant_no_departures, "docs/SPEC.md holds no Departures table", "SPEC.md's Departures heading renamed"),
          )),
    Check("unsafe", "`src/lib.rs` carries `#![forbid(unsafe_code)]`", check_unsafe, (
        Control(plant_no_forbid, "forbid(unsafe_code)", "the `forbid` line removed"),
    )),
    Check("no-io", "nothing under `src/` names `std::fs`, `std::net`, `std::process` or `std::env`", check_no_io, (
        Control(plant_io, "std::fs", "`use std::fs;` in `src/lib.rs`"),
    )),
    Check("surface", "the default build exposes no item of the `testing` feature, types and hooks alike: "
          "each `pub` declaration of one carries the gate; the items gated in `src/` are `TESTING_ITEMS`, each listed one "
          "gated somewhere and each gated one listed; a crate in a temp directory names `from_str` and each of "
          "them from scofflaw without the feature, and `cargo check` must refuse each as an unresolved import and "
          "nothing else; and `cargo doc` of the default build writes no page for one", check_surface, (
              Control(plant_ungated_hook, "reachable without the `testing` feature: name_of_for_tests",
                      "`name_of_for_tests` without its `testing` gate"),
              Control(plant_ungated_type, "reachable without the `testing` feature: ScanPart",
                      "`ScanPart` left ungated, its `impl` gated"),
              Control(plant_ungated_definition, f"`pub` without `{TESTING}`: ScanPart at src/scan.rs:",
                      "`ScanPart`'s definition without its gate, its re-export gated"),
              Control(plant_documented_hook, "in the default build's docs: name_of_for_tests",
                      "`name_of_for_tests` without its gates and its `doc(hidden)`s"),
              Control(plant_no_testing_items, "no `pub` item under", "no `testing` gate and no `*_for_tests` name"),
              Control(plant_ungated_everywhere, "in TESTING_ITEMS, gated nowhere in src/: ScanPart",
                      "`ScanPart` without its gate at its definition, its `impl` and its re-export"),
              Control(plant_unlisted_item, "gated in src/, not in TESTING_ITEMS: planted_unlisted",
                      "a gated `pub fn` `TESTING_ITEMS` does not list"),
              Control(plant_wrapped_use, f"`pub` without `{TESTING}`: lex_for_tests at src/lib.rs:",
                      "the lexer hooks' re-export without its gate, wrapped over lines"),
              Control(plant_doc_error, doc_error_alone, "an error of `cargo doc` alone, counted as no probe error"),
          )),
    Check("deny", "`cargo deny check` against `deny.toml` over the crate, `diff/` and `fuzz/`: licences, bans, sources, "
          "advisories (red with `not installed` while cargo-deny is missing, never green and never skipped)",
          check_deny, (
              Control(plant_no_zlib, ("root", "Zlib"), "a `deny.toml` without `Zlib` (foldhash's one licence; every other "
                      "crate is `MIT OR Apache-2.0`, so dropping either of those could never fire)"),
              Control(plant_ban("ron"), ("diff/", "crate 'ron = "), "a `deny.toml` banning `ron`, which only `diff/` and "
                      "`fuzz/` hold"),
              Control(plant_ban("libfuzzer-sys"), ("fuzz/", "crate 'libfuzzer-sys = "),
                      "a `deny.toml` banning `libfuzzer-sys`, which only `fuzz/` holds"),
          )),
    Check("audit", "`cargo audit` against `Cargo.lock`, `diff/Cargo.lock` and `fuzz/Cargo.lock` (red with `not "
          "installed` while cargo-audit is missing)", check_audit, (
              Control(plant_smallvec(""), ("root", "RUSTSEC-2021-0003"), "`smallvec 1.6.0` in `Cargo.lock`"),
              Control(plant_smallvec("diff"), ("diff/", "RUSTSEC-2021-0003"), "`smallvec 1.6.0` in `diff/Cargo.lock`"),
              Control(plant_smallvec("fuzz"), ("fuzz/", "RUSTSEC-2021-0003"), "`smallvec 1.6.0` in `fuzz/Cargo.lock`"),
          )),
    Check("diff", "`cargo test` in `diff/`: scofflaw against RON 0.10.1 on 20,000 seeded cases and every corpus value "
          "case, every SPEC.md production written by the generator, and the scan's checks",
          check_diff, (
              Control(plant_true_is_false, "Disagree(both accept: ours false, RON's true)",
                      "a library that reads `true` as `false`"),
              Control(plant_every_refusal_underscore, "), which the text does not show; RON accepts ",
                      "a lexer that names every refusal `Underscore`"),
              Control(plant_no_char, 'productions no kept case wrote: ["P-char"]',
                      "a generator whose char branch counts no P-char"),
              Control(plant_odd_space_missing, "U+2029: odd_space true, on the list false",
                      "`diff/`'s list of odd spaces without U+2029"),
          )),
    Check("fuzz-smoke", "`cargo fuzz run` of every target `fuzz/Cargo.toml` names, each in turn and each exit 0: "
          "`differential` for FUZZ_SECONDS from fresh `fuzz/seeds/` (one a `corpus/value` case: its type's index in the "
          "zoo's `TYPES`, then its text), `-max_len` from `diff/`'s `MAX_INPUT`; `read`, `reread` and `fields` for "
          "FUZZ_SECONDS_SELF each from fresh `fuzz/seeds-<target>/` (written from `corpus/file` and `corpus/value`); each "
          "with a corpus in a temp directory; a crash's input is kept in `fuzz/artifacts/<target>/` (not in git) and its "
          "panic repeated last; red on a target FUZZ_RUNS does not say how to run; red with `not installed` while "
          "cargo-fuzz or the nightly `fuzz/rust-toolchain.toml` pins is missing", check_fuzz_smoke, (
              Control(plant_rustup_fails, "`rustup toolchain list` exited 3", "a `rustup` that exits 3",
                      rustup_planted_first),
              Control(plant_zoo_unread, one_zoo_arm_unread, "a `zoo!` arm the gate's read of `TYPES` does not take"),
              Control(plant_max_input_twice, "holds 2 `pub const MAX_INPUT: usize = N;` lines, not one",
                      "a second `MAX_INPUT` in `diff/src/generator.rs`"),
              Control(plant_seed_type, "corpus/value/planted_seed_type.ron: type 'PlantedNoSuch' is not in the zoo's TYPES",
                      "a value case naming a type not in the zoo"),
              Control(plant_zoo_past_256, "the zoo holds more than 256 types: a seed's first byte cannot name ",
                      "256 more arms ahead of the zoo's, so a type's index does not fit the seed's byte"),
              Control(plant_fifth_target, "names the fuzz target planted, which FUZZ_RUNS of tools/gate.py does not say",
                      "a fifth target in `fuzz/Cargo.toml` that FUZZ_RUNS does not name"),
              Control(plant_true_is_false, ("differential", "Disagree(both accept: ours "), "a library that reads `true` "
                      "as `false`, which must crash `differential` inside its minute"),
              Control(plant_every_refusal_underscore, ("differential", "), which the text does not show; RON accepts "),
                      "a lexer that names every refusal `Underscore`, which must crash `differential` inside its minute"),
              Control(plant_last_part_dropped, ("read", "read and read_owned differ in their entries"), "a `read_owned` "
                      "that drops each line's last part, which must crash `read` inside its 20 s"),
              Control(plant_child_without_verbs, ("read", "the entries of a new last file "), "a flattener whose child "
                      "takes none of its parent's verbs, which must crash `read` inside its 20 s"),
              # Either of the target's two mirrored checks may meet the plant first, by the seed libFuzzer runs first: an
              # entry added going forth, or one removed going forth that the way back does not add.
              Control(plant_added_unlisted, ("reread", " one way is not "), "a `reread` that never "
                      "lists an added entry, which must crash `reread` inside its 20 s"),
              Control(plant_space_squeezed_out, ("reread", "is not changed though it reads otherwise"), "a re-read that "
                      "squeezes out the space between two tokens, which must crash `reread` inside its 20 s"),
              Control(plant_int_off_by_one, ("fields", ") reads back otherwise"), "a `write_int` that writes one more than "
                      "asked, which must crash `fields` inside its 20 s"),
          )),
    Check("lints", "the ten lints of `[lints.clippy]` in `Cargo.toml` are each present at \"deny\"", check_lints, (
        Control(plant_lints, "missing at deny: panic, string_slice", "a manifest with `panic` at warn and `string_slice` gone"),
    )),
)


def check_names():
    """Every name `--only` takes."""
    return [check.name for check in CHECKS]


def gate(only=None):
    reds = 0
    for check in CHECKS:
        if only not in (None, check.name):
            continue
        ok, line, out = check.check(ROOT, None)
        print(f"{'green' if ok else 'RED  '} {check.name}: {line}")
        if not ok:
            print(out[-4000:])
            reds += 1
    return 1 if reds else 0


def listing():
    for check in CHECKS:
        print(f"{check.name}: {check.what}")
        for control in check.controls:
            print(f"    plants {control.what}")


COPIED = ("Cargo.toml", "Cargo.lock", "rustfmt.toml", "clippy.toml", "deny.toml")
COPIED_TREES = ("src", "tests", "corpus", "tools")


def copy_crate(dest):
    """The crate copied to `dest`, every file with a new time (`shutil.copy`, not `copy2`), so cargo rebuilds what a copy
    holds rather than taking a binary an earlier copy built for its own directory."""
    for name in COPIED:
        shutil.copy(os.path.join(ROOT, name), dest)
    for name in COPIED_TREES:
        shutil.copytree(os.path.join(ROOT, name), os.path.join(dest, name), copy_function=shutil.copy,
                        ignore=shutil.ignore_patterns("__pycache__"))
    shutil.copytree(os.path.join(ROOT, "diff"), os.path.join(dest, "diff"), copy_function=shutil.copy,
                    ignore=shutil.ignore_patterns("target"))
    shutil.copytree(
        os.path.join(ROOT, "fuzz"),
        os.path.join(dest, "fuzz"),
        copy_function=shutil.copy,
        ignore=shutil.ignore_patterns("target", "artifacts", "coverage", "seeds", "seeds-*", "corpus"),
    )
    os.mkdir(os.path.join(dest, "docs"))
    shutil.copy(os.path.join(ROOT, "docs", "SPEC.md"), os.path.join(dest, "docs"))


def self_test(checks=CHECKS, only=None):
    """Each check red on each of its plants, then every check whose controls ran green on this tree."""
    reds = 0
    chosen = [check for check in checks if only in (None, check.name)]
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ)
        target = os.environ.get("CARGO_TARGET_DIR")
        # Never this tree's target: see the module's last paragraph.
        env["CARGO_TARGET_DIR"] = (os.path.join(os.path.dirname(os.path.abspath(target)), "selftest", "target")
                                   if target else os.path.join(tmp, "target"))
        at = 0
        for check in chosen:
            if not check.controls:
                print(f"RED   self-test {check.name}: no control, so nothing shows it can read red")
                reds += 1
            for control in check.controls:
                at += 1
                copy = os.path.join(tmp, f"copy-{at}")
                os.mkdir(copy)
                copy_crate(copy)
                control.plant(copy)
                try:
                    ok, line, out = (control.run or check.check)(copy, env)
                except Exception as e:
                    # A check that raises on a planted copy reads that control red, never ends the self-test.
                    print(f"RED   self-test {check.name}: {control.what}: the check raised {type(e).__name__}: {e}")
                    print(traceback.format_exc()[-2000:])
                    reds += 1
                    continue
                if line == "not installed":
                    # The tool is missing: its control cannot be shown firing, and that is red until it is installed.
                    print(f"RED   self-test {check.name}: not installed, so {control.what} cannot be shown to read red")
                    reds += 1
                    continue
                fired = not ok and control.fired(out)
                what = f"read red ({line})" if fired else f"control did not fire ({line})"
                print(f"{'green' if fired else 'RED  '} self-test {check.name}: {control.what}: {what}")
                if not fired:
                    print(out[-2000:])
                reds += not fired
    for check in chosen:
        ok, line, out = check.check(ROOT, None)
        print(f"{'green' if ok else 'RED  '} self-test {check.name}: this tree reads {line}")
        if not ok:
            print(out[-2000:])
        reds += not ok
    # The temp target, when there was one, went with the directory; no run on this tree may bring it back.
    gone = not os.path.exists(tmp)
    print(f"{'green' if gone else 'RED  '} self-test temp: {tmp} {'is gone' if gone else 'outlived the self-test'}")
    reds += not gone
    return 1 if reds else 0


def only_name(argv):
    """The check `--only` names, or None; exits 2 on a name no check has or an `--only` with none."""
    for at, arg in enumerate(argv):
        if arg == "--only" or arg.startswith("--only="):
            name = arg.partition("=")[2] if "=" in arg else (argv[at + 1] if at + 1 < len(argv) else "")
            if name not in check_names():
                print(f"--only takes one of {check_names()}, not {name!r}")
                sys.exit(2)
            return name
    return None


if __name__ == "__main__":
    if "--seeds" in sys.argv[1:]:
        try:
            print(f"wrote {write_seeds(ROOT)} seeds to fuzz/seeds")
            for target, count in write_file_seeds(ROOT).items():
                print(f"wrote {count} seeds to fuzz/{FILE_SEEDS[target]}")
        except (ZooUnread, SeedsUnwritten) as e:
            sys.exit(str(e))
        sys.exit(0)
    if "--productions" in sys.argv[1:]:
        print("\n".join(sorted(spec_productions(ROOT))))
        sys.exit(0)
    if "--departures" in sys.argv[1:]:
        print("\n".join(sorted(spec_departures(ROOT))))
        sys.exit(0)
    if "--max-len" in sys.argv[1:]:
        try:
            print(fuzz_max_len(ROOT))
        except InputUnread as e:
            sys.exit(str(e))
        sys.exit(0)
    if "--list" in sys.argv[1:]:
        listing()
        sys.exit(0)
    chosen = only_name(sys.argv[1:])
    sys.exit(self_test(only=chosen) if "--self-test" in sys.argv[1:] else gate(chosen))
