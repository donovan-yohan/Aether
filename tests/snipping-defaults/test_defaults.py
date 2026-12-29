import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


def bindings(text, main_override):
    default, = re.findall(r"^\$mainMod\s*=\s*(\w+)\s*$", text, re.M)
    for line in text.splitlines():
        entry = re.match(r"^\s*bind\w*\s*=\s*(.+)$", line.split("#", 1)[0])
        if not entry:
            continue
        parts = [part.strip() for part in entry[1].split(",", 3)]
        mods, key, action = parts[:3]
        arg = parts[3] if len(parts) == 4 else ""
        mods = mods.replace("$mainMod", main_override or default).upper().split()
        yield frozenset(mods), key.upper(), action, arg


class SnippingDefaults(unittest.TestCase):
    def test_shell_leaves_snipping_to_windows(self):
        defaults = json.loads((ROOT / "shell/defaults/windows/keybinds.json").read_text(encoding="utf-8"))
        for bind in defaults["binds"]:
            self.assertNotEqual(set(bind["keys"].upper().split("+")), {"SUPER", "SHIFT", "S"}, bind)

    def test_windows_snipping_chord_and_special_workspace_bindings(self):
        shell = (ROOT / "shell/services/HyprConf.qml").read_text(encoding="utf-8")
        default, = re.findall(r"readonly property string defaultConf: `([^`]+)`", shell)
        installer = (ROOT / "installer/starter-hyprland.conf").read_text(encoding="utf-8")
        for source, text in [("installer", installer), ("shell", default)]:
            for main in [None, "SUPER"]:
                with self.subTest(source=source, main=main or "default"):
                    rows = list(bindings(text, main))
                    self.assertFalse(any(mods == {"SUPER", "SHIFT"} and key == "S"
                                         for mods, key, _, _ in rows))
                    move = (frozenset({"ALT", "SHIFT"}), "S", "movetoworkspace", "special:magic")
                    self.assertEqual([row for row in rows if row[2:] == move[2:]], [move])
                    self.assertEqual([row for row in rows if row[:2] == move[:2]], [move])
                    self.assertEqual(len([row for row in rows if row[1:] ==
                                          ("S", "togglespecialworkspace", "magic")]), 1)


if __name__ == "__main__":
    unittest.main()
