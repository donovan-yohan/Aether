#!/usr/bin/env python3
"""Replay the production named-pipe registry/writers with local Unix transport leaves."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def section(source, first, following):
    start = source.index(first)
    return source[start:source.index(following, start + len(first))]


def main():
    wm = ROOT / "aetherwm/komorebi/src"
    ipc = (wm / "hypr/ipc.rs").read_text()
    lib = (wm / "lib.rs").read_text()
    commands = (wm / "process_command.rs").read_text()
    fixture = Path(__file__).with_suffix(".rs.in").read_text()
    [legacy_pipe_type] = re.findall(r"static ref SUBSCRIPTION_PIPES: ([^\n]+?) =", lib)
    for name, source in {
        "HYPR_REGISTRY": section(ipc, "/// event-socket clients", "/// `$XDG_RUNTIME_DIR"),
        "HYPR_EGRESS": section(ipc, "fn on_event_client(", "/// the live state a Lua bind function"),
        "LEGACY_PIPE_TYPE": legacy_pipe_type.replace("File", "Pipe"),
        "LEGACY_EGRESS": section(lib, "pub fn notify_subscribers(", "#[cfg(test)]\nmod legacy_notification_tests"),
        "SUBSCRIPTION_COMMANDS": section(commands, "            SocketMessage::AddSubscriberPipe(ref subscriber)", "            SocketMessage::MouseFollowsFocus("),
    }.items():
        marker = f"/*{name}*/"
        assert fixture.count(marker) == 1, marker
        fixture = fixture.replace(marker, source)
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
    with tempfile.TemporaryDirectory(prefix="named-pipe-registry-") as tmp:
        tmp = Path(tmp)
        (tmp / "lib.rs").write_text(fixture)
        (tmp / "Cargo.toml").write_text('''[package]
name = "named-pipe-registry"
version = "0.0.0"
edition = "2024"
[lib]
path = "lib.rs"
[dependencies]
eyre = "0.6"
parking_lot = "0.12"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
''')
        result = subprocess.run([cargo, "test", "--offline", "--quiet", "--lib", "--",
                                 "--test-threads=1", "--nocapture"], cwd=tmp, timeout=100,
                                env={**os.environ, "RUST_BACKTRACE": "0"})
        raise SystemExit(result.returncode)


if __name__ == "__main__":
    main()
