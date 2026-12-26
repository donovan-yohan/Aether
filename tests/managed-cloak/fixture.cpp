// Real Qt signals, timers, JSON and tracker rows. No desktop or window actions.
#include <QtCore/QtCore>
#include <QtGui/QGuiApplication>
#include <QtGui/QScreen>
#include <QtNetwork/QLocalServer>
#include <QtNetwork/QLocalSocket>
#include <mutex>
#include <thread>
#include <unordered_map>
#include <unordered_set>

using ULONGLONG = quint64;
using DWORD = quint32;
using HWND = void*;
using HANDLE = void*;
using HWINEVENTHOOK = void*;
using LONG = int;
constexpr LONG OBJID_WINDOW = 0, CHILDID_SELF = 0;
constexpr unsigned WM_QS_WINEVENTS = 1;
void PostMessageW(HWND, unsigned, int, int) { qFatal("unexpected native wake"); }
using HMONITOR = void*;
using HMODULE = void*;
using WORD = quint16;
using UINT = unsigned;
using BOOL = int;
using LONG_PTR = long;
using LRESULT = long;
using LPARAM = long;
using WPARAM = unsigned long;
struct RECT {};
struct GUID {};
#define CALLBACK
#define FAILED(hr) ((hr) < 0)
#define SUCCEEDED(hr) ((hr) >= 0)
#define private public
#include "virtual_desktops.hpp"
#include "window_tracker.hpp"
#undef private
#include "virtual_desktops.moc"
#include "window_tracker.moc"

enum { FALSE, TRUE, GA_ROOT, GA_ROOTOWNER, GWL_STYLE, GWL_EXSTYLE, DWMWA_CLOAKED,
       PROCESS_QUERY_LIMITED_INFORMATION, EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, EVENT_OBJECT_DESTROY,
       EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED,
       EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND,
       EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND };
constexpr int WS_CHILD = 0x40000000, WS_EX_TOOLWINDOW = 0x80, WS_EX_APPWINDOW = 0x40000, DWM_CLOAKED_SHELL = 2;
struct Native {
    DWORD cloak = 0, pid = 17, thread = 31;
    bool visible = true, titled = true, child = false;
    int ex = 0x200100;
    QString cls = "Chrome_WidgetWin_1";
    HWND owner = nullptr;
};
QHash<HWND, Native> native;
HWND foreground = nullptr;
bool IsWindow(HWND h) { return native.contains(h); }
bool IsWindowVisible(HWND h) { return native.value(h).visible; }
HWND GetAncestor(HWND h, int mode) { return mode == GA_ROOTOWNER && native[h].owner ? native[h].owner : h; }
HWND GetLastActivePopup(HWND h) { return h; }
int GetWindowLongPtrW(HWND h, int style) { return style == GWL_STYLE ? (native[h].child ? WS_CHILD : 0) : native[h].ex; }
int GetWindowTextLengthW(HWND h) { return native[h].titled ? 6 : 0; }
int GetWindowTextW(HWND, wchar_t* buf, int) { return QString("Hermes").toWCharArray(buf); }
int GetClassNameW(HWND h, wchar_t* buf, int) { return native[h].cls.toWCharArray(buf); }
int RealGetWindowClassW(HWND h, wchar_t* buf, int n) { return GetClassNameW(h, buf, n); }
std::function<void(HWND)> afterOwnerSample;
DWORD GetWindowThreadProcessId(HWND h, DWORD* pid) {
    *pid = IsWindow(h) ? native.value(h).pid : 0;
    auto thread = IsWindow(h) ? native.value(h).thread : 0;
    if (afterOwnerSample) afterOwnerSample(h);
    return thread;
}
int DwmGetWindowAttribute(HWND h, int, DWORD* value, int) { *value = native[h].cloak; return 0; }
HWND GetForegroundWindow() { return foreground; }
DWORD GetTickCount() { return 0; }
HANDLE OpenProcess(int, int, DWORD pid) { return reinterpret_cast<HANDLE>(quintptr(pid)); }
void CloseHandle(HANDLE) {}
bool QueryFullProcessImageNameW(HANDLE, int, wchar_t* buf, DWORD* n) {
    *n = QString("C:/Apps/Hermes.exe").toWCharArray(buf);
    return true;
}
HWND FindWindowExW(HWND, HWND, const wchar_t*, void*) { return nullptr; }
void SetPropW(HWND, int, HANDLE) {}
constexpr int OWN_WORKSPACE_PROP = 0;
struct IVirtualDesktopManager {
    int IsWindowOnCurrentVirtualDesktop(HWND, BOOL* current) { *current = TRUE; return 0; }
};

namespace qs::windows {
Q_LOGGING_CATEGORY(logTracker, "fixture", QtWarningMsg);
namespace startup { void afterFirstFrame(QObject*, std::function<void()>) {} }
struct WindowsDesktopEntryBackend { static void noteWindowExe(QString, QString) {} };
QString appUserModelIdOf(HANDLE) { return {}; }
bool isOwnProcessWindow(HWND) { return false; }
RegistryWatcher::~RegistryWatcher() = default;
void RegistryWatcher::run() {}
struct VirtualDesktops::EarlyWm {};
struct VirtualDesktops::ProvisionalIncumbent {};
struct VirtualDesktops::WmLaunch {};
VirtualDesktops::VirtualDesktops() = default;
VirtualDesktops::~VirtualDesktops() = default;
VirtualDesktops* VirtualDesktops::instance() { static VirtualDesktops vd; return &vd; }
GUID VirtualDesktops::ownGuid(qsizetype) { return {}; }
GUID VirtualDesktops::windowDesktopId(HWND) const { return {}; }
qsizetype VirtualDesktops::indexOf(const GUID&) const { return -1; }
QString VirtualDesktops::specialName(qsizetype) const { return {}; }
IVirtualDesktopManager* VirtualDesktops::manager() const { return nullptr; }
template <typename R, typename... P, typename... A>
R VirtualDesktops::call(R fallback, R (*)(P...), A...) const { return fallback; }
void VirtualDesktops::noteCloakChange() {}
void WindowTracker::startEventThread() {}
void WindowTracker::updateScreens() {}
void WindowTracker::onScreensChanged() {}
void WindowTracker::rescan() { qFatal("unexpected full scan"); }
void TrackedWindow::forgetScreen(QScreen*) {}
void TrackedWindow::refreshState() {}
#include "production.inc"
} // namespace qs::windows

using namespace qs::windows;
QJsonObject ring(QJsonArray rows, int focused = 0) { return {{"elements", rows}, {"focused", focused}}; }
QJsonObject member(HWND h) {
    return {{"hwnd", qint64(quintptr(h))}, {"class", "Chrome_WidgetWin_1"}, {"exe", "Hermes.exe"}, {"title", "Old title"}};
}
QJsonObject tiled(QJsonObject row) { return {{"containers", ring({QJsonObject{{"windows", ring({row})}}})}}; }

int main(int argc, char** argv) {
    QCoreApplication app(argc, argv);
    auto* vd = VirtualDesktops::instance();
    vd->ext = true;
    WindowTracker tracker;
    QSet<TrackedWindow*> published;
    QObject::connect(&tracker, &WindowTracker::windowAdded, [&](auto* w) { published.insert(w); });
    QObject::connect(&tracker, &WindowTracker::windowRemoved, [&](auto* w) { published.remove(w); });
    auto a = reinterpret_cast<HWND>(0x10000);
    auto b = reinterpret_cast<HWND>(0x11000);
    auto c = reinterpret_cast<HWND>(0x12000);
    native[a] = native[b] = native[c] = {};
    auto enqueue = [](HWND h, DWORD e, DWORD thread) {
        queueEvent(nullptr, e, h, OBJID_WINDOW, CHILDID_SELF, thread, 0);
    };
    auto dispatch = [&] { tracker.drainEvents(); app.processEvents(); };
    auto event = [&](HWND h, DWORD e) { enqueue(h, e, native.value(h).thread); dispatch(); };
    auto packet = [&](QJsonObject ws, int focus = 4, bool peer = false, int slot = 4) {
        QJsonArray slotsOnMonitor{QJsonObject{}, QJsonObject{}, QJsonObject{}, tiled(member(a)), QJsonObject{}};
        slotsOnMonitor[slot] = ws;
        QJsonObject monitor{{"workspaces", ring(slotsOnMonitor, focus)}};
        QJsonArray monitors{monitor};
        if (peer) monitors.prepend(QJsonObject{{"workspaces", ring({0, 0, 0, 0, 0}, 4)}});
        return QJsonDocument(QJsonObject{{"state", QJsonObject{{"monitors", ring(monitors)}}}}).toJson(QJsonDocument::Compact);
    };
    auto state = [&](QJsonObject ws, int focus = 4, bool peer = false) {
        vd->komorebiState(packet(ws, focus, peer));
        app.processEvents();
    };
    int failures = 0;
    auto check = [&](bool ok, const char* what) { if (!ok) { qWarning() << "FAIL" << what; ++failures; } };
    auto row = [&] { return tracker.windowFor(b); };
    auto tile = tiled(member(b));
    state(tile);
    event(a, EVENT_OBJECT_SHOW);
    event(b, EVENT_OBJECT_SHOW);
    auto* original = row();
    check(original && original->desktop() == 4 && tracker.windows().size() == 2, "visible siblings");
    native[b].cloak = DWM_CLOAKED_SHELL;
    foreground = b;
    event(b, EVENT_OBJECT_CLOAKED);
    check(row() == original && published.contains(original) && !tracker.activeWindow(), "cloak before focus update must retain the inactive sibling");
    foreground = a;
    state(tile, 3);
    check(row() == original && tracker.activeWindow() == tracker.windowFor(a), "focus-only update");
    state(tile, 3, true);
    check(row() && row() == original && row()->desktop() == 4, "same local slot on another monitor");
    for (DWORD cloak : {1, 4}) {
        native[b].cloak = cloak;
        check(!tracker.isEligible(b), "no exception for app or inherited cloaks on current desktop");
    }
    native[b].cloak = 2;
    native[c].cloak = 2;
    event(c, EVENT_OBJECT_CLOAKED);
    check(!tracker.windowFor(c), "same PID/thread non-member");
    state({}, 3);
    check(!row() && !published.contains(original), "assignment lost while cloaked");
    event(b, EVENT_OBJECT_CLOAKED);
    state(tile, 3);
    check(row() && published.contains(row()) && row()->desktop() == 4, "late assignment without uncloak or rescan");
    auto* assigned = row();
    vd->komorebiState(packet(tile, 3, false, 1));
    app.processEvents();
    check(assigned && row() == assigned && row()->desktop() == 1, "move keeps row and refreshes workspace");
    state(tile, 3);
    auto stale = member(b);
    stale["exe"] = "Other.exe";
    state(tiled(stale), 3);
    check(!row(), "wrong executable even off current workspace");
    stale = member(b);
    stale["class"] = "Different";
    state(tiled(stale), 3);
    check(!row(), "wrong class");
    state(tile, 3);
    check(row(), "identity corrected without slot change");
    native[b].thread++;
    event(b, EVENT_OBJECT_CLOAKED);
    check(!row(), "recycled HWND cannot inherit cached membership");
    state(tile, 3);
    check(row(), "fresh assignment for replacement");
    event(b, EVENT_OBJECT_DESTROY);
    check(!row(), "destroy invalidates even a same-owner reused handle");
    for (const auto& ws : {QJsonObject{{"floating_windows", ring({member(b)})}},
                           QJsonObject{{"monocle_container", QJsonObject{{"windows", ring({member(b)})}}}},
                           QJsonObject{{"maximized_window", member(b)}}}) {
        state({});
        state(ws);
        check(row() && row()->desktop() == 4, "non-tiled assignment");
    }
    native[b] = {.cloak = 2};
    state(tile);
    check(tracker.isEligible(b), "managed native filter control");
    for (auto bad : {Native{.visible = false}, Native{.titled = false}, Native{.child = true},
                     Native{.ex = WS_EX_TOOLWINDOW}, Native{.cls = "WorkerW"}, Native{.owner = a}}) {
        bad.cloak = 2;
        native[b] = bad;
        check(!tracker.isEligible(b), "native filter bypassed");
    }
    native[b] = {.cloak = 2};
    state(tile);
    event(b, EVENT_OBJECT_CLOAKED);
    auto* beforeDestroy = row();
    enqueue(b, EVENT_OBJECT_DESTROY, native[b].thread);
    tracker.drainEvents();
    state(tile);
    check(row() && row() != beforeDestroy, "coalesced destroy and fresh assignment replace same-owner row");
    auto* replaced = row();
    native[b].pid++;
    state(tile);
    check(replaced && row() && row() != replaced && row()->pid() == native[b].pid, "owner refresh replaces old row");
    // A newer assignment may already have arrived before the previous owner's queued destroy.
    auto previousThread = native[b].thread++;
    vd->komorebiState(packet(tile));
    enqueue(b, EVENT_OBJECT_DESTROY, previousThread);
    dispatch();
    check(row(), "old destroy cannot cancel a different assigned native owner");
    vd->komorebiState(R"({"state":{"monitors":{"elements":[]}}})");
    app.processEvents();
    check(!row(), "empty monitor set clears membership");

    native[b] = {};
    foreground = b;
    enqueue(b, EVENT_SYSTEM_FOREGROUND, native[b].thread);
    dispatch();
    auto* active = row();
    check(active && tracker.activeWindow() == active && active->activated(), "foreground before replacement");
    native[b].pid++;
    enqueue(b, EVENT_OBJECT_SHOW, native[b].thread);
    dispatch();
    check(row() && row() != active && row()->pid() == native[b].pid && tracker.activeWindow() == row()
          && row()->activated(), "foreground replacement stays active without another foreground event");
    foreground = a;
    state(tile);
    check(row(), "assigned before app cloak");
    native[b].cloak = 1;
    event(b, EVENT_OBJECT_CLOAKED);
    check(!row() && vd->komorebiWindow(b), "app cloak drops row but retains current assignment");
    auto owner = native.take(b);
    enqueue(b, EVENT_OBJECT_LOCATIONCHANGE, owner.thread);
    enqueue(b, EVENT_OBJECT_HIDE, owner.thread);
    enqueue(c, EVENT_OBJECT_DESTROY, native[c].thread);
    enqueue(b, EVENT_OBJECT_DESTROY, owner.thread + 1);
    check(gEvents.empty() && !gEventWakePending, "untracked noise must not wake the tracker");
    enqueue(b, EVENT_OBJECT_DESTROY, owner.thread);
    native[b] = owner;
    native[b].cloak = DWM_CLOAKED_SHELL;
    event(b, EVENT_OBJECT_CLOAKED);
    check(!row() && !vd->komorebiWindow(b), "untracked destroy prevents same-owner shell cloak inheritance");

    state(tile);
    check(row(), "fresh assignment after untracked destroy");
    native[b].cloak = 1;
    event(b, EVENT_OBJECT_CLOAKED);
    check(!row() && vd->komorebiWindow(b), "untracked before queued destroy");
    enqueue(b, EVENT_OBJECT_DESTROY, owner.thread);
    state({});
    native[b].cloak = DWM_CLOAKED_SHELL;
    state(tile);
    auto* successor = row();
    dispatch();
    check(successor && row() == successor && vd->komorebiWindow(b), "old destroy cannot retire re-assigned row");
    enqueue(b, EVENT_OBJECT_DESTROY, owner.thread);
    vd->komorebiState(packet(tile));
    dispatch();
    check(row() && row() != successor && vd->komorebiWindow(b), "new same-owner snapshot survives queued destroy");
    state(tile);
    check(row(), "assigned before consecutive destroys");
    enqueue(b, EVENT_OBJECT_DESTROY, owner.thread);
    vd->komorebiState(packet(tile));
    enqueue(b, EVENT_OBJECT_DESTROY, owner.thread);
    dispatch();
    check(!row() && !vd->komorebiWindow(b), "adjacent destroys must not merge across assignments");
    state({});

    // Stop the GUI after sampling the owner and let the WinEvent thread finish
    // its destroy first. The recycled HWND has the same pid, thread and class.
    auto overlap = [&](DWORD thread) {
        bool delivered = false;
        afterOwnerSample = [&](HWND h) {
            if (h != b || delivered) return;
            delivered = true;
            std::thread hook([&] { enqueue(b, EVENT_OBJECT_DESTROY, thread); });
            hook.join();
        };
        vd->komorebiState(packet(tile));
        afterOwnerSample = {};
        check(delivered, "destroy ran during owner sampling");
        dispatch();
    };
    overlap(owner.thread);
    check(!row() && !vd->komorebiWindow(b), "destroy during first assignment blocks stale publication");
    state(tile);
    check(row(), "independent snapshot restores a newly assigned handle");
    overlap(owner.thread + 1);
    check(row() && vd->komorebiWindow(b), "different thread cannot invalidate sampled assignment");
    overlap(owner.thread);
    check(!row() && !vd->komorebiWindow(b), "destroy during tracked refresh beats stale publication");
    state({});
    native[b].cloak = 1;
    state(tile);
    check(!row() && vd->komorebiWindow(b), "assigned but untracked before overlapping refresh");
    overlap(owner.thread);
    native[b].cloak = DWM_CLOAKED_SHELL;
    event(b, EVENT_OBJECT_CLOAKED);
    check(!row() && !vd->komorebiWindow(b), "destroy during untracked refresh beats stale publication");
    check(vd->komorebiWindow(a), "overlap preserves unaffected assignments");
    state({});

    QTemporaryDir dir;
    vd->komorebiServer = new QLocalServer(vd);
    if (!dir.isValid() || !vd->komorebiServer->listen(dir.filePath("wm"))) qFatal("local server setup");
    vd->komorebiSubscribe();
    auto connect = [&](QLocalSocket& socket) {
        socket.connectToServer(vd->komorebiServer->fullServerName());
        if (!socket.waitForConnected(1000)) qFatal("local client setup");
        app.processEvents();
    };
    auto drain = [&] { app.processEvents(QEventLoop::AllEvents, 50); };
    QLocalSocket old, current;
    connect(old);
    old.write(packet(tile) + '\n');
    old.flush();
    drain();
    check(row(), "live subscription");
    connect(current);
    drain();
    check(!row(), "replacement must not inherit old subscription");
    current.write(packet(tile) + '\n');
    current.flush();
    drain();
    old.disconnectFromServer();
    drain();
    check(row(), "old disconnect cannot clear new assignment");
    current.disconnectFromServer();
    drain();
    check(!row(), "current disconnect retires assignment");

    native[b] = {};
    event(b, EVENT_OBJECT_UNCLOAKED);
    state({});
    check(row(), "uncloaked unmanaged remains eligible");
    vd->ext = false;
    native[b].cloak = 2;
    check(!tracker.isEligible(b), "Windows desktop cloak");
    vd->own = true;
    vd->ownOf[b] = 3;
    check(tracker.isEligible(b), "own off-current workspace");
    if (!failures) qInfo() << "PASS managed cloak";
    return failures ? 1 : 0;
}
