// Source spans supplied by input-mask-host.py; no OS input is injected.
#include <atomic>
#include <cmath>
#include <functional>
#include <iostream>
#include <memory>
#include <utility>
#include <vector>

using qreal = double;
struct POINT { int x, y; };
struct RECT { int left, top, right, bottom; };
using QPoint = POINT;
constexpr int WS_EX_TRANSPARENT = 0x20, WS_EX_NOACTIVATE = 0x08000000, WS_EX_TOPMOST = 8;
constexpr int GWL_EXSTYLE = -20;

bool PtInRect(const RECT* r, POINT p) {
    return r->left <= p.x && p.x < r->right && r->top <= p.y && p.y < r->bottom;
}
struct QRegion {
    RECT bounds {};
    bool isEmpty() const { return bounds.left == bounds.right || bounds.top == bounds.bottom; }
    bool contains(QPoint p) const { return PtInRect(&bounds, p); }
};
struct Window {
    RECT rect;
    qreal dpr;
    int style;
    bool visible = true;
    bool isVisible() const { return visible; }
    qreal devicePixelRatio() const { return dpr; }
};
using HWND = Window*;
HWND hwndOf(Window* w) { return w; }
bool IsWindowVisible(HWND w) { return w->visible; }
int GetWindowLongPtrW(HWND w, int) { return w->style; }
bool GetWindowRect(HWND w, RECT* out) { *out = w->rect; return true; }
POINT currentCursor {};
bool cursorAvailable = true;
bool GetCursorPos(POINT* out) { *out = currentCursor; return cursorAvailable; }
int styleWrites = 0;
void setExStyleBits(HWND w, int bits, bool enabled) {
    const int updated = enabled ? w->style | bits : w->style & ~bits;
    if (updated != w->style) ++styleWrites;
    w->style = updated;
}

struct QTimer {
    int period = 0, due = 0, now = 0;
    bool active = false;
    std::function<void()> action;
    void setInterval(int interval) { period = interval; }
    int interval() const { return period; }
    void timeout() {}
    bool isActive() const { return active; }
    void start() { active = true; due = now + period; }
    void start(int interval) { setInterval(interval); start(); }
    void stop() { active = false; }
    void advance(int ms) {
        const int end = now + ms;
        while (active && due <= end) {
            now = due;
            due += period;
            action();
        }
        now = end;
    }
};
struct QObject {
    template<class T>
    static void connect(QTimer* timer, void (QTimer::*)(), T* object, void (T::*slot)()) {
        timer->action = [=] { (object->*slot)(); };
    }
};
struct Log {
    template<class T> Log& operator<<(const T&) { return *this; }
};
#define qCWarning(...) Log{}
#define qCDebug(...) Log{}

struct MaskedWindow { HWND hwnd; QRegion region; qreal dpr; };
using MaskList = std::vector<MaskedWindow>;
// The deterministic single-thread fixture does not qualify hook publication interleavings.
struct MaskSnapshot {
    std::shared_ptr<const MaskList> value;
    auto load(std::memory_order) const { return value; }
    void store(std::shared_ptr<const MaskList> next) { value = std::move(next); }
} gMasks;
std::atomic<int> buttonWatchers {0};
std::atomic<bool> cursorWatched {false}, monitorWatched {false};
struct WindowRef { Window* ptr; Window* data() const { return ptr; } };
struct Entry { WindowRef window; QRegion region; };
struct Entries : std::vector<Entry> { bool isEmpty() const { return empty(); } };

struct InputMaskTracker {
    Entries entries;
    QTimer pollTimer, cursorTrailTimer;
    bool hookRunning = false, hookFailed = false;
    void* messageWindow = this;
    int cursorWatchers = 0, monitorWatchers = 0, hookHolders = 0, cursorNotifications = 0;
    void installPoll();
    void refresh();
#include "input-mask-declarations.inc"
    void updateHookState();
    bool startHook() { return hookRunning = true; }
    void stopHook() { hookRunning = false; }
    void emitCursor(QPoint) { ++cursorNotifications; }
    void publish() {
        auto masks = std::make_shared<MaskList>();
        for (const auto& e : entries) {
            if (auto* w = e.window.data()) masks->push_back({w, e.region, w->dpr});
        }
        gMasks.store(masks);
    }
};

#include "input-mask.inc"

int failures = 0;
void check(bool ok, const char* name) {
    std::cout << (ok ? "PASS " : "FAIL ") << name << '\n';
    failures += !ok;
}

int main() {
    constexpr int passiveTopmost = WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    constexpr int through = passiveTopmost | WS_EX_TRANSPARENT;
    Window drawer {{-1920, -480, 0, 600}, 1.5, through};
    Window app {drawer.rect, 1.5, 0};
    Window game {{0, 0, 1920, 1080}, 1, 0};
    InputMaskTracker tracker;
    tracker.installPoll();
    tracker.entries.push_back({WindowRef{&drawer}, QRegion{{0, 0, 20, 720}}});
    tracker.cursorWatchers = 1;
    tracker.updateHookState();

    // The facade resolves only the surfaces under test (not the Windows hit-test kernel).
    auto hit = [&]() -> HWND {
        if (PtInRect(&drawer.rect, currentCursor) && drawer.visible && !(drawer.style & WS_EX_TRANSPARENT)) return &drawer;
        if (PtInRect(&app.rect, currentCursor)) return &app;
        return PtInRect(&game.rect, currentCursor) ? &game : nullptr;
    };
    currentCursor = {-1891, -400}; // negative-coordinate monitor, last physical pixel of 20 DIPs
    tracker.refresh();
    check(hit() == &drawer && drawer.style == passiveTopmost, "genuine bar region is interactive and remains nonactivating");
    currentCursor = {-1890, -400};
    tracker.refresh();
    check(hit() == &app && drawer.style == through, "ordinary delivered sample reaches app one pixel outside mask");
    currentCursor = {-1891, -400};
    tracker.refresh();
    const int notified = tracker.cursorNotifications;
    currentCursor = {-1350, -100}; // no hook notification, no focus/visibility/geometry change
    check(hit() == &drawer && tracker.hookRunning, "control: hook appears running; inherited style still occludes app");
    tracker.pollTimer.advance(125);
    check(hit() == &app && drawer.style == through, "stale peer mask releases app without another hook event");
    check(tracker.cursorNotifications == notified, "mask reconciliation does not publish synthetic hover/move");

    bool repeated = true;
    for (int i = 0; i < 3; ++i) {
        currentCursor = {-1891, -400};
        tracker.refresh();
        repeated &= hit() == &drawer;
        currentCursor = {200, 200};
        tracker.pollTimer.advance(125);
        repeated &= hit() == &game;
        currentCursor = {-1350 + i, -100};
        tracker.pollTimer.advance(125);
        repeated &= hit() == &app;
    }
    check(repeated, "repeat game-to-peer returns recover without Alt+Tab or a new hook event");

    tracker.refresh(); // independent positive input case starts from a verified transparent mask
    currentCursor = {-1891, -400};
    tracker.pollTimer.advance(125);
    check(hit() == &drawer && drawer.style == passiveTopmost, "mask reconciliation restores legitimate bar input");
    tracker.refresh();
    currentCursor = {200, 200};
    tracker.pollTimer.advance(125);
    check(hit() == &game && game.style == 0, "separate fullscreen game keeps its native hit ownership and style");

    tracker.entries[0].region = QRegion(); // same-display fullscreen substitutes an empty input region
    tracker.publish();
    currentCursor = {-1891, -400};
    tracker.pollTimer.advance(125);
    check(hit() == &app && drawer.style == through, "empty fill does not acquire input even at the old bar point");
    tracker.refresh();
    const auto steady = styleWrites;
    tracker.pollTimer.advance(250);
    check(styleWrites == steady, "stable masks perform no native style writes");

    tracker.entries[0].region = QRegion{{0, 0, 20, 720}};
    tracker.publish();
    drawer.visible = false;
    tracker.pollTimer.advance(125);
    check(hit() == &app && drawer.style == through, "hidden drawers are ignored");
    drawer.visible = true;
    cursorAvailable = false;
    tracker.pollTimer.advance(125);
    check(drawer.style == through, "failed native cursor read does not invent a point");
    cursorAvailable = true;

    tracker.entries.clear();
    tracker.publish();
    tracker.updateHookState();
    check(!tracker.pollTimer.isActive() && tracker.hookRunning, "healthy hook with only hover watchers does not poll masks");
    tracker.hookRunning = false;
    tracker.hookFailed = true;
    tracker.updateHookState();
    const int beforeFallback = tracker.cursorNotifications;
    tracker.pollTimer.advance(16);
    check(tracker.cursorNotifications == beforeFallback + 1, "known hook failure still publishes cursor through fast fallback");
    tracker.cursorWatchers = 0;
    buttonWatchers.store(1);
    tracker.updateHookState();
    check(!tracker.pollTimer.isActive(), "fast fallback stops without mask or cursor demand");
    return failures ? 1 : 0;
}
