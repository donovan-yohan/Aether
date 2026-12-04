// Recording Win32/Qt boundary; the runner includes the exact production method.
#include <array>
#include <cassert>
#include <iostream>
#include <vector>

struct POINT { long x, y; };
struct RECT { long left, top, right, bottom; };
struct Monitor { RECT bounds; };
constexpr unsigned MONITOR_DEFAULTTONULL = 0;
static std::array<Monitor, 4> monitors {{
    {{0, 0, 5120, 2160}}, {{-2560, -420, 0, 1020}},
    {{800, 2160, 3360, 3600}}, {{5120, 300, 6200, 2220}},
}};
static POINT cursor;
static bool cursorAvailable = true;
static unsigned resolutions = 0;

bool GetPhysicalCursorPos(POINT* out) {
    if (!cursorAvailable) return false;
    *out = cursor;
    return true;
}

Monitor* MonitorFromPoint(POINT point, unsigned flags) {
    ++resolutions;
    assert(flags == MONITOR_DEFAULTTONULL);
    assert(point.x == cursor.x && point.y == cursor.y);
    for (auto& m : monitors) {
        auto r = m.bounds;
        if (r.left <= point.x && point.x < r.right && r.top <= point.y && point.y < r.bottom) return &m;
    }
    return nullptr;
}

namespace QNativeInterface {
struct QWindowsScreen {
    Monitor* monitor;
    Monitor* handle() const { return monitor; }
};
}
struct QScreen {
    QNativeInterface::QWindowsScreen native;
    double devicePixelRatio; // present on every screen, not consulted for ownership
    const char* name;        // deliberately not unique
    template<typename T> T* nativeInterface() { return native.monitor ? &native : nullptr; }
};
struct QGuiApplication {
    static inline std::vector<QScreen*> live;
    static const std::vector<QScreen*>& screens() { return live; }
};
struct QuickshellScreenInfo { QScreen* screen; };
struct QuickshellTracked {
    static QuickshellTracked* instance() { static QuickshellTracked tracker; return &tracker; }
    std::vector<QuickshellScreenInfo*> infos;
    QuickshellScreenInfo* screenInfo(QScreen* screen) const {
        for (auto* info : infos) if (info->screen == screen) return info;
        return nullptr;
    }
};
struct Input { static QuickshellScreenInfo* cursorScreen(); };

#include "cursor-screen.inc"

int main() {
    QScreen main {{&monitors[0]}, 1.5, "panel"}, left {{&monitors[1]}, 2.0, "panel"},
        below {{&monitors[2]}, 1.25, "below"}, right {{&monitors[3]}, 1.0, "right"};
    QuickshellScreenInfo mainInfo {&main}, leftInfo {&left}, belowInfo {&below}, rightInfo {&right};
    QGuiApplication::live = {&main, &right, &below, &left};
    auto& infos = QuickshellTracked::instance()->infos;
    infos = {&leftInfo, &rightInfo, &mainInfo, &belowInfo};
    auto expect = [](POINT p, QuickshellScreenInfo* wanted) {
        cursor = p;
        assert(Input::cursorScreen() == wanted);
        assert(cursor.x == p.x && cursor.y == p.y);
    };
    expect({-1400, -100}, &leftInfo);
    expect({0, 0}, &mainInfo);
    expect({801, 2160}, &belowInfo);
    expect({5120, 301}, &rightInfo);
    expect({5120, 299}, nullptr); // gap: do not choose the nearest monitor
    infos.pop_back();
    expect({800, 2160}, nullptr); // Qt wrapper publication is not ready
    QGuiApplication::live.pop_back();
    expect({-1, 0}, nullptr); // native monitor exists, but stale Qt wrapper alone cannot own it
    QGuiApplication::live.push_back(&left);
    QScreen duplicate {{&monitors[1]}, 1.0, "other"};
    QGuiApplication::live.push_back(&duplicate);
    expect({-1, 0}, nullptr); // ambiguous native handle join
    const auto before = resolutions;
    cursorAvailable = false;
    expect({0, 0}, nullptr);
    assert(resolutions == before);
    std::cout << "PASS cursor monitor: signed physical point, mixed DPI, gap, incomplete and ambiguous join\n";
}
