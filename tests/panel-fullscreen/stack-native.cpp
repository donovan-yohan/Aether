// See stack-native.py. The fixture creates its own Windows Qt surfaces.
#include <QtCore/QProperty>
#include <QtCore/QRect>
#include <QtCore/QTimer>
#include <QtCore/qt_windows.h>
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>
#include <dwmapi.h>
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <optional>
#include <ranges>

// Production helpers
static std::optional<QRect> coverage;
static auto foregroundFullscreenBounds() { return coverage; }
struct WindowManager { static void setFullscreenApp(bool) {} };
struct VirtualDesktops {
    static QObject* instance() { static QObject desktops; return &desktops; }
};
struct InputMaskTracker {
    static InputMaskTracker* instance() { static InputMaskTracker tracker; return &tracker; }
    void refresh() {}
};

struct Surface: QWindow {
    bool veto = false;
    int blocked = 0;
    int changes = 0;
    bool nativeEvent(const QByteArray&, void* message, qintptr* result) override {
        auto* msg = static_cast<MSG*>(message);
        if (msg->message == WM_WINDOWPOSCHANGED) ++changes;
        if (veto && msg->message == WM_WINDOWPOSCHANGING) {
            auto* pos = reinterpret_cast<WINDOWPOS*>(msg->lParam);
            if (!(pos->flags & SWP_NOZORDER)) {
                ++blocked;
                pos->flags |= SWP_NOZORDER;
                *result = 0;
                return true;
            }
        }
        return false;
    }
};

struct WinPanelWindow {
    Surface surface;
    QWindow* window = &surface;
    QProperty<PanelLayer> bLayer;
    HWND mEmbedParent = nullptr;
    HWND hwnd() const { return hwndOf(window); }
    bool isEmbedded() const { return mEmbedParent != nullptr; }
    void updateEmbedding() {}
    void applyNativeStyles() {}
    void updateLayer();
    explicit WinPanelWindow(PanelLayer layer): bLayer(layer) {
        surface.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus);
        surface.setGeometry(40, 40, 120, 80);
        surface.show();
    }
};

// Production stack
static void check(bool ok, const char* name) {
    std::printf("%s %s\n", ok ? "PASS" : "FAIL", name);
    if (!ok) std::exit(1);
}

static bool top(HWND hwnd) { return GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST; }

int main(int argc, char** argv) {
    if (argc != 2 || QByteArray(argv[1]) != "--isolated-desktop") return 2;
    QGuiApplication app(argc, argv);
    auto* stack = WinPanelStack::instance();
    auto* timer = VirtualDesktops::instance()->findChild<QTimer*>(Qt::FindDirectChildrenOnly);
    check(timer && timer->isActive(), "fullscreen poll installed");
    timer->stop();
    auto poll = [timer] {
        if (!QMetaObject::invokeMethod(timer, "timeout", Qt::DirectConnection)) std::exit(2);
    };
    QWindow peer;
    peer.setFlags(Qt::FramelessWindowHint);
    peer.setGeometry(30, 30, 250, 210);
    peer.show();
    WinPanelWindow bar(PanelLayer::Top), wallpaper(PanelLayer::Background), overlay(PanelLayer::Overlay);
    for (auto* panel: {&bar, &wallpaper, &overlay}) {
        stack->addPanel(panel);
        panel->updateLayer();
    }
    overlay.surface.hide();
    auto* hwnd = bar.hwnd();
    auto* foreground = GetForegroundWindow();
    RECT before {}, after {};
    check(foreground == hwndOf(&peer) && foreground && GetWindowRect(hwnd, &before) && top(hwnd), "initial bar and peer focus");
    MONITORINFO info {};
    info.cbSize = sizeof(info);
    check(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL), &info), "panel monitor");
    const auto screen = toQRect(info.rcMonitor);
    const POINT point {before.left + 10, before.top + 10};
    for (bool withOverlay: {false, true}) {
        coverage = screen;
        poll();
        poll();
        check(!top(hwnd) && IsWindowVisible(hwnd), "fullscreen keeps visible bar out of the topmost band");
        // Unlike a game, the peer lives in this process. onlyBelow may leave it
        // under the bar. Establish an ordinary occluder before testing recovery.
        peer.raise();
        check(WindowFromPoint(point) == foreground && !top(foreground), "ordinary peer covers the bar");
        if (withOverlay) {
            overlay.surface.show();
            overlay.updateLayer();
        }
        bar.surface.veto = true;
        bar.surface.blocked = 0;
        coverage = withOverlay ? std::optional(screen.translated(screen.width(), 0)) : std::nullopt;
        poll();
        poll();
        check(bar.surface.blocked > 0, "normal placement reached veto");
        check(top(hwnd) && IsWindowVisible(hwnd), "bar restored despite ignored placement");
        check(WindowFromPoint(point) == (withOverlay ? overlay.hwnd() : hwnd), "expected surface receives the hit");
        check(!top(wallpaper.hwnd()) && GetForegroundWindow() == foreground && GetWindowRect(hwnd, &after)
                  && EqualRect(&before, &after), "wallpaper, focus and geometry unchanged");
        if (withOverlay) check(top(overlay.hwnd()) && GetWindow(hwnd, GW_HWNDPREV) == overlay.hwnd(), "overlay above repaired bar");
        const int changes = bar.surface.changes;
        poll();
        check(bar.surface.changes == changes, "settled poll does not reposition bar");
        bar.surface.veto = false;
    }
    overlay.surface.hide();
    constexpr UINT flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    check(SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags) && !top(hwnd), "late native demotion");
    bar.surface.veto = true;
    poll();
    check(top(hwnd) && WindowFromPoint(point) == hwnd && GetForegroundWindow() == foreground,
          "repair without another fullscreen transition");
    bar.surface.veto = false;
    bar.surface.hide();
    check(SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags) && !top(hwnd), "hidden test precondition");
    poll();
    check(!top(hwnd) && !IsWindowVisible(hwnd), "no promotion of a hidden panel");
    return 0;
}
