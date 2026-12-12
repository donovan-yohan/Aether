#!/usr/bin/env python3
"""Replay QWindow screen changes through the Windows panel's real placement scheduler."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--source-ref", help="use the Windows panel implementation from this Git ref")
args = parser.parse_args()
path = "engine/src/windows/panel_window.cpp"
source = (subprocess.check_output(["git", "-C", repo, "show", f"{args.source_ref}:{path}"], text=True)
          if args.source_ref else (repo / path).read_text(encoding="utf-8"))


def method(name):
    body, = re.findall(rf"^void WinPanelWindow::{name}\(\) \{{[\s\S]*?^\}}", source, re.M)
    return body


connections = re.findall(r"^\s*QObject::connect\(this->window, &QWindow::screenChanged, .*?;", method("connectWindow"), re.M)
if not connections:
    raise RuntimeError("No QWindow screen change handlers")

fixture = r'''
#include <functional>
#include <iostream>
#include <utility>
#include <vector>

struct QScreen {
    void geometryChanged() {}
    void availableGeometryChanged() {}
    void logicalDotsPerInchChanged() {}
    void physicalDotsPerInchChanged() {}
};
struct QWindow {
    QScreen* actual;
    std::vector<std::function<void()>> handlers;
    QScreen* screen() { return actual; }
    void screenChanged() { for (auto& callback : handlers) callback(); }
    void setScreen(QScreen* next) { actual = next; screenChanged(); }
};
struct QObject {
    static void disconnect(QScreen*, void*, void*, void*) {}
    template<class T> static void connect(QScreen*, void (QScreen::*)(), T*, void (T::*)()) {}
    template<class T> static void connect(QWindow* window, void (QWindow::*)(), T* panel, void (T::*slot)()) {
        window->handlers.push_back([=] { (panel->*slot)(); });
    }
};
struct QTimer {
    static inline std::vector<std::function<void()>> pending;
    static void singleShot(int, void*, std::function<void()> callback) { pending.push_back(callback); }
    static void drain() {
        auto batch = std::exchange(pending, {});
        for (auto& f : batch) f();
    }
};
struct WinPanelWindow {
    QWindow* window;
    QScreen *mScreen, *mTrackedScreen;
    void* mEmbedParent = nullptr;
    bool dimensionsUpdatePending = false, screenRestorePending = false;
    std::vector<QScreen*> placements {};
    void onScreenScaleChanged() {}
    // Record the placement request and its target, not a simulated native move.
    void updateDimensions() { if (window && mTrackedScreen) placements.push_back(mTrackedScreen); }
    void updateScreen();
    void onWindowScreenChanged();
    void scheduleUpdateDimensions();
    void connectWindow() {
        // CONNECTIONS
    }
};
// METHODS

#define CHECK(expr) if (!(expr)) { std::cerr << "Failed: " #expr "\n"; return 1; }
int main() {
    QScreen lg, hyte, pen;
    QWindow host {&lg, {}};
    WinPanelWindow panel {&host, &lg, &lg};
    panel.connectWindow();
    host.screenChanged();
    CHECK(QTimer::pending.empty() && panel.placements.empty());

    // The explicitly bound drawer moved without any change to LG geometry or DPI.
    host.setScreen(&hyte);
    CHECK(panel.placements.empty());
    QTimer::drain();
    CHECK(panel.placements == std::vector<QScreen*>{&lg});

    // More than one move before the event loop resumes still needs only one layout.
    panel.placements.clear();
    host.setScreen(&pen);
    host.setScreen(&hyte);
    CHECK(panel.placements.empty());
    QTimer::drain();
    CHECK(panel.placements == std::vector<QScreen*>{&lg});
    CHECK(QTimer::pending.empty());

    host.setScreen(&lg);
    CHECK(QTimer::pending.empty());
    host.setScreen(&hyte);
    panel.mScreen = &pen; // QML retargets before the pending placement runs.
    panel.placements.clear();
    panel.updateScreen();
    QTimer::drain();
    CHECK(!panel.placements.empty());
    for (auto* target : panel.placements) CHECK(target == &pen);

    panel.placements.clear();
    panel.mScreen = nullptr; // Unbound panels follow the backing window.
    host.setScreen(&lg);
    CHECK(panel.placements == std::vector<QScreen*>{&lg} && QTimer::pending.empty());

    panel.placements.clear();
    panel.mScreen = &lg;
    panel.mEmbedParent = &host;
    host.setScreen(&pen);
    QTimer::drain();
    CHECK(host.screen() == &lg && panel.placements.empty() && QTimer::pending.empty());
    std::cout << "PASS: bound panel reflow, retarget, unbound and embedded screens\n";
}
'''
methods = (method(name) for name in ("onWindowScreenChanged", "updateScreen", "scheduleUpdateDimensions"))
fixture = fixture.replace("// CONNECTIONS", "\n".join(connections)).replace("// METHODS", "\n".join(methods))
with tempfile.TemporaryDirectory(prefix="panel-screen-") as tmp:
    binary = Path(tmp) / "screen-change"
    subprocess.run([os.environ.get("CXX", "c++"), "-std=c++20", "-Wall", "-Wextra", "-Werror",
                    "-x", "c++", "-", "-o", binary], input=fixture, text=True, check=True)
    raise SystemExit(subprocess.run([binary]).returncode)
