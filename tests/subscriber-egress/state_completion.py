#!/usr/bin/env python3
"""Run production state completion and desktop transition bodies on host sockets."""
import hashlib
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile

from named_pipe_registry import ROOT, section

HERE = Path(__file__).resolve().parent


def method(source, declaration):
    start = source.index(declaration)
    return source[start:source.index("\n    }\n", start) + len("\n    }")]


def main():
    src = Path(os.environ.get("AETHER_PROBE_SOURCE", ROOT)) / "aetherwm/komorebi/src"

    def read(name):
        raw = (src / name).read_bytes()
        print(f"source {hashlib.sha256(raw).hexdigest()} {name}", flush=True)
        return raw.decode()

    command, event, wm, lib, ipc, special, hypr = map(read, (
        "process_command.rs", "process_event.rs", "window_manager.rs", "lib.rs",
        "hypr/ipc.rs", "hypr/special.rs", "hypr/mod.rs",
    ))
    # ApplyState uses the real entry, preamble, match arm, completion, and selection.
    # The rest of the match is out of scope; the event fixture mounts the real
    # dispatch and result gates and stops short of unrelated native handlers.
    command_return = "        if crate::hypr::numbered_workspaces() || !matches!(message, SocketMessage::ToggleDesktop)"
    command_arm = section(command, "            SocketMessage::ApplyState(ref state)", "            // Deprecated commands")
    command_arm += section(command, "            SocketMessage::ToggleDesktop => {", "            SocketMessage::CycleFocusEmptyWorkspace(")
    command_arm += section(command, "            SocketMessage::Stop => {", "            SocketMessage::StopIgnoreRestore => {")
    if "struct CommandCompletion {" in command:
        types = section(command, "struct CommandCompletion {", "impl WindowManager {")
        command_wrapper = method(command, "    pub fn process_command(") + "\n" + method(command, "    fn process_command_from(")
        phase = method(command, "    fn prepare_command(")
    else:
        types = ""
        command_wrapper = method(command, "    pub fn process_command(")
        phase = method(command, "    fn process_command_from(")
    command_body = section(phase, phase.splitlines()[0], "        match message {")
    command_body += "        match message {\n" + command_arm + '            _ => unreachable!("command not in scope"),\n        };\n'
    command_body += phase[phase.index(command_return):]

    following = "        if matches!(event, WindowManagerEvent::Show(_, _) | WindowManagerEvent::Manage(_) | WindowManagerEvent::Uncloak(_, _))"
    if "struct DesktopEventPublication {" in event:
        event_types = section(event, "struct DesktopEventPublication {", "type ResolvedObservation")
        event_methods = method(event, "    fn prepare_event_desktop_publication(")
        event_gate = section(event, "        if let Some(publication) = self.prepare_event_desktop_publication()?", following)
    else:
        event_types = event_methods = ""
        event_gate = section(event, "        let mut last_known_virtual_desktop_id =", following)

    parts = {
        "APPLY": method(wm, "    pub fn apply_state("),
        "FOCUS": section(wm, "    pub fn focus_workspace(", "    #[tracing::instrument(skip(self))]\n    pub fn monitor_workspace_index_by_name("),
        "COMMAND_TYPES": types,
        "COMMAND": command_wrapper + "\n" + command_body,
        "COMMAND_INGRESS": section(command, "static COMMAND_SEQUENCE:", "pub fn read_commands_uds(")
        + section(command, "pub fn read_commands_uds(", "pub fn read_commands_tcp("),
        "EVENT_TYPES": event_types,
        "EVENT_METHODS": event_methods,
        "EVENT_GATE": event_gate,
        "EVENT_TAIL": section(event, "        self.tidy_dynamic_workspaces();\n\n        // Update list of known_hwnds", "\n    }\n\n"),
        "DISPATCH": section(event, "fn dispatch_event(", "// Test-only admission edge"),
        "LEGACY": section(lib, "pub fn notify_subscribers(", "#[cfg(test)]\nmod legacy_notification_tests"),
        "CANVAS": section(special, "fn canvas_announce(", "\n}\n").replace("fn canvas_announce(", "pub(super) fn canvas_announce(", 1) + "\n}\n",
        "HYPR_MODEL": section(ipc, "/// one workspace id block", "// -------------------------------------------------------------------------------------------- sockets"),
        "HYPR_REGISTRY": section(ipc, "static STARTED:", "/// `$XDG_RUNTIME_DIR"),
        "HYPR_PRODUCER": section(ipc, "fn on_event_client(", "/// the live state a Lua bind function")
        + section(ipc, "pub fn current_model(", "pub fn start("),
        "HYPR_START": section(ipc, "pub fn start(", "    super::extra::watch_urgent();") + "}\n",
        "RELOAD_NOTIFY": section(hypr, "    if changed || numbered {\n        ipc::on_state(", "    if let Some(update) = global_update {"),
    }
    fixture = (HERE / "state_completion.rs.in").read_text()
    for name, body in parts.items():
        marker = f"/*{name}*/"
        assert fixture.count(marker) == 1, marker
        fixture = fixture.replace(marker, body)
    print(f"compiled host source {hashlib.sha256(fixture.encode()).hexdigest()}", flush=True)
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
    with tempfile.TemporaryDirectory(prefix="state-", dir=os.environ.get("TMPDIR")) as folder:
        folder = Path(folder)
        (folder / "lib.rs").write_text(fixture)
        (folder / "Cargo.toml").write_text('''[package]
name = "aether-state-completion"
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
        with subprocess.Popen([cargo, "test", "--offline", "--lib", "--",
                               "--test-threads=1", "--nocapture"], cwd=folder,
                              env={**os.environ, "RUST_BACKTRACE": "0"}, start_new_session=True) as probe:
            try:
                raise SystemExit(probe.wait(timeout=120))
            except subprocess.TimeoutExpired:
                os.killpg(probe.pid, signal.SIGKILL)
                raise


if __name__ == "__main__":
    main()