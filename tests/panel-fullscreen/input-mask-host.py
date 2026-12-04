#!/usr/bin/env python3
"""Compile the production Windows mask policy against a recording Win32/timer facade."""
import argparse
import os
from pathlib import Path
import re
import subprocess

repo = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("output", type=Path, help="fresh build directory")
parser.add_argument("--source-ref", help="extract the production seams from this Git ref instead")
args = parser.parse_args()
args.output = args.output.resolve()
args.output.mkdir(parents=True, exist_ok=False)


def read_source(path):
    if args.source_ref:
        return subprocess.check_output(["git", "-C", repo, "show", f"{args.source_ref}:{path}"], text=True)
    return (repo / path).read_text(encoding="utf-8")


source = read_source("engine/src/windows/input_mask.cpp")
header = read_source("engine/src/windows/input_mask.hpp")


def extract(pattern, *, text=source, optional=False):
    matches = re.findall(pattern, text, re.M)
    if optional and not matches:
        return ""
    if len(matches) != 1:
        raise RuntimeError(f"expected one production span: {pattern}")
    return matches[0]


# Include the actual timer connection, not a test invocation of a callback that
# might never be installed, and the real scheduler that decides if it is armed.
setup = extract(r"^\tQObject::connect\(&this->pollTimer,[^\n]*\);")

parts = [
    extract(r"^constexpr int MASK_REPAIR_INTERVAL_MS = [^\n]+;", optional=True),
    extract(r"^QPoint localPoint\([^\n]+\{[\s\S]*?^\}"),
    extract(r"^bool masksNeedEvaluation\([^\n]+\{[\s\S]*?^\}"),
    "void InputMaskTracker::installPoll() {\n"
    + extract(r"^\tthis->pollTimer\.setInterval\([^\n]*\);", optional=True)
    + "\n" + setup + "\n}",
    *[
        extract(rf"^void InputMaskTracker::{name}\([^\n]+\{{[\s\S]*?^\}}",
                optional=name == "poll")
        for name in ("refresh", "poll", "evaluate", "updateHookState")
    ],
]
(args.output / "input-mask.inc").write_text("\n\n".join(parts) + "\n", encoding="utf-8")
(args.output / "input-mask-declarations.inc").write_text("\n".join(
    extract(rf"^\tvoid {name}\([^\n]*\);", text=header, optional=name == "poll")
    for name in ("evaluate", "poll")
) + "\n", encoding="utf-8")
binary = args.output / "input-mask-fixture"
subprocess.run([os.environ.get("CXX", "c++"), "-std=c++20", "-Wall", "-Wextra", "-Werror", "-I", args.output,
                Path(__file__).with_name("input-mask-fixture.cpp"), "-o", binary], check=True)
raise SystemExit(subprocess.run([binary]).returncode)
