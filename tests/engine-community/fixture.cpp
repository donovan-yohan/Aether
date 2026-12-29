#include <QtCore/QtCore>
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>
#include <QtGui/QRegion>
#include <optional>

static int failures = 0;
void check(bool ok, const char* what) {
    if (!ok) { qWarning() << "FAIL" << what; ++failures; }
}

namespace warningTest {
struct QQmlError {
    QString text;
    void setDescription(QString message) { text = message; }
    QString description() const { return text; }
    QUrl url() const { return {}; }
    int line() const { return 1; }
    int column() const { return 1; }
};
Q_LOGGING_CATEGORY(logScene, "fixture.scene")
struct EngineGeneration {
    bool destroying = false;
    void onEngineWarnings(const QList<QQmlError>&);
};
#include "warnings.inc"
void test() {
    static QStringList messages;
    EngineGeneration old, current;
    QQmlError assignment, unrelated;
    assignment.setDescription("Unable to assign [undefined] to int");
    unrelated.setDescription("binding loop");
    const auto prior = qInstallMessageHandler([](QtMsgType, const QMessageLogContext&, const QString& message) {
        messages.append(message);
    });
    old.destroying = true;
    old.onEngineWarnings({assignment, unrelated});
    current.onEngineWarnings({assignment});
    qInstallMessageHandler(prior);
    check(messages.size() == 2 && messages.first().contains("binding loop") && messages.last().contains("[undefined]"),
          "ignore interrupted assignments only on the retiring engine");
}
}

namespace shortcuts {
#include "entries.inc"
struct WindowsDesktopEntryBackend {
    static inline QHash<QString, QString> tokens;
    static inline QHash<QString, QString> sRegistry, sTargets, sFallbackTargets, sExeNames;
    static inline QMutex sRegistryMutex;
    QString aliasFor(const QString& name);
    static QString parsingNameForId(const QString& id) { return tokens.value(id); }
    static inline QHash<QString, QString> windowExes;
    static QString exeForAppId(const QString& id) { return windowExes.value(id.toLower()); }
    static QString idForParsingName(const QString& token) { return tokens.key(token); }
};
struct DesktopEntry {};
struct DesktopEntryManager {
    static inline WindowsDesktopEntryBackend* sBackend = nullptr;
    QHash<QString, DesktopEntry*> desktopEntries, lowercaseDesktopEntries;
    DesktopEntry* byId(const QString& id);
};
#include "lookup.inc"
bool looksLikeWindowsPath(const QString&) { return false; }
bool isPlainImage(const QString&) { return false; }
QStringList opens;
void openShellPath(const QString& path, const QString&) { opens.append(path); }
void route(const QString& token, const QString& workingDirectory) {
    Q_UNUSED(workingDirectory)
#include "shortcut-route.inc"
    opens.append("activate:" + token);
}
#include "icon.inc"
QStringList watchPaths() { return {qEnvironmentVariable("AppData")}; }
QString shortcutTarget(const QString& path) {
    if (path.endsWith("Code.lnk")) return "/other/Editor.exe";
    if (path.endsWith("Explorer.lnk")) return "/other/Browser.exe";
    if (path.endsWith("Different.lnk")) return "/other/Explorer.exe";
    if (path.endsWith("Alias.lnk")) return "/apps/Existing.exe";
    if (path.endsWith("Bad.lnk")) return {};
    return "/apps/New.exe";
}
void test() {
    QTemporaryDir dir;
    if (!dir.isValid() || !QDir().mkpath(dir.filePath("vendor"))) qFatal("Start Menu");
    qputenv("AppData", dir.path().toUtf8());
    for (auto name : {"New App.lnk", "Alias.lnk", "Bad.lnk", "Uninstall.lnk", "Existing.lnk", "Code.lnk", "Explorer.lnk", "Different.lnk"}) {
        QFile link(dir.filePath(QStringLiteral("vendor/") + name));
        if (!link.open(QIODevice::WriteOnly)) qFatal("fixture shortcut");
    }
    QHash<QString, QString> registry{{"existing", "native"}}, linkTargets, filesystemPaths, exeNames;
    QHash<QString, QString> targets{{"/apps/existing.exe", "existing"}};
    registry.insert("visual studio code", "native-editor");
    registry.insert("microsoft.windows.explorer", "native-shell");
    exeNames.insert("code", "visual studio code");
    targets.insert("/apps/code.exe", "visual studio code");
    QList<ParsedDesktopEntryData> results;
#include "extra.inc"
    WindowsDesktopEntryBackend backend;
    backend.sRegistry = registry;
    backend.sTargets = targets;
    backend.sFallbackTargets = fallbackTargets;
    backend.sExeNames = exeNames;
    DesktopEntryManager manager;
    manager.sBackend = &backend;
    DesktopEntry editor, explorer, fallback;
    for (const auto& id : registry.keys()) manager.lowercaseDesktopEntries.insert(id, &fallback);
    manager.lowercaseDesktopEntries.insert("visual studio code", &editor);
    manager.lowercaseDesktopEntries.insert("microsoft.windows.explorer", &explorer);
    check(manager.byId("Code") == &editor, "shortcut ID must not shadow an executable alias");
    check(manager.byId("Explorer") == &explorer, "shortcut ID or executable alias must not shadow Explorer");
    check(manager.byId("Different") == &fallback, "non-colliding shortcut ID remains usable");
    backend.windowExes.insert("explorer", "/other/Explorer.exe");
    backend.windowExes.insert("code", "/apps/New.exe");
    check(manager.byId("Explorer") == &explorer, "a running fallback cannot replace a shell alias");
    check(manager.byId("Code") == &editor, "a running fallback cannot replace a native executable alias");
    backend.windowExes.insert("other.app", "/apps/New.exe");
    check(manager.byId("other.app") == &fallback, "match a running fallback when no native alias exists");
    backend.windowExes.insert("explorer", "/apps/code.exe");
    check(manager.byId("Explorer") == &editor, "preserve native target priority over shell aliases");
    backend.windowExes.clear();
    manager.sBackend = nullptr;
    auto path = dir.filePath("vendor/New App.lnk");
    WindowsDesktopEntryBackend::tokens = registry;
    route(path, {});
    check(parsingNameForKey("appicon:new app") == path, "shortcut icon uses file");
    check(parsingNameForKey("appicon:existing") == "shell:AppsFolder\\native", "native icon stays in AppsFolder");
    WindowsDesktopEntryBackend::tokens.clear();
    route(path, {});
    route("native", {});
    check(opens == QStringList{path, "activate:native"}, "launch registered shortcut only; native tokens keep activation path");
    check(results.size() == 2 && std::ranges::any_of(results, [&](const auto& entry) { return entry.command == QStringList{path}; })
          && registry.value("new app") == path && registry.value("existing") == "native" && registry.size() == 5,
          "merge unlisted shortcuts without shadowing native entries");
    check(filesystemPaths.value("new app") == path && linkTargets.value("new app") == "/apps/New.exe"
          && fallbackTargets.value("/apps/new.exe") == "new app" && exeNames.value("new") == "new app", "preserve launcher source pair and aliases");
}
}

struct BackgroundThreadPool {
    static QThreadPool* instance() { return QThreadPool::globalInstance(); }
};
struct WindowsDesktopEntryBackend {
    QStringList watchPaths();
    QStringList shallowWatchPaths();
};
#include "paths.inc"
struct DesktopEntryManager {
    static WindowsDesktopEntryBackend* backend() { static WindowsDesktopEntryBackend b; return &b; }
    static QStringList desktopPaths() { return backend()->watchPaths(); }
};
#define private public
#include "desktopentrymonitor.hpp"
#undef private
#include "monitor.moc"
#include "desktopentrymonitor.cpp"

void monitorTests() {
    QTemporaryDir dir;
    if (!dir.isValid()) qFatal("fixture root");
    qunsetenv("ProgramData");
    qputenv("AppData", dir.path().toUtf8());
    qputenv("LocalAppData", dir.path().toUtf8());
    auto programs = dir.filePath("Microsoft/Windows/Start Menu/Programs");
    auto packages = dir.filePath("Packages");
    if (!QDir().mkpath(programs + "/vendor/suite/tools/deeper") || !QDir().mkpath(packages + "/app/data"))
        qFatal("fixture folders");
    DesktopEntryMonitor monitor;
    auto drain = [] {
        if (!QThreadPool::globalInstance()->waitForDone(2000)) qFatal("watcher worker");
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
    };
    drain();
    auto watched = [&](const QString& path) { return monitor.watcher.directories().contains(path); };
    check(watched(packages) && !watched(packages + "/app"), "watch package changes, not app data");
    check(watched(programs + "/vendor/suite/tools") && !watched(programs + "/vendor/suite/tools/deeper"),
          "bounded Start Menu depth");
    int notifications = 0;
    QObject::connect(&monitor, &DesktopEntryMonitor::desktopEntriesChanged, [&] { ++notifications; });
    if (!QDir().mkpath(programs + "/new")) qFatal("new vendor");
    monitor.onDirectoryChanged(programs);
    monitor.onDirectoryChanged(programs);
    check(notifications == 0 && monitor.debounceTimer.isActive(), "debounce install burst");
    monitor.debounceTimer.stop();
    QMetaObject::invokeMethod(&monitor.debounceTimer, "timeout", Qt::DirectConnection);
    drain();
    check(notifications == 1 && watched(programs + "/new"), "register new installer directory on rescan");
    {
        auto followups = [&]<typename Monitor>(Monitor& m) {
            if constexpr (requires { m.followupTimer; }) {
                auto fire = [&] {
                    m.followupTimer.stop();
                    QMetaObject::invokeMethod(&m.followupTimer, "timeout", Qt::DirectConnection);
                };
                check(m.followupTimer.isActive() && m.followupTimer.interval() == 5000, "first delayed refresh");
                fire();
                check(notifications == 2 && m.followupTimer.isActive() && m.followupTimer.interval() == 15000,
                      "second delayed refresh");
                fire();
                check(notifications == 3 && !m.followupTimer.isActive(), "bounded rescan");
            } else check(false, "missing delayed refresh");
        };
        followups(monitor);
    }
}

// Select the native registrar. As with cl.exe, GNU constructor attributes have no effect here.
#include <qfunctionpointer.h>
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunknown-attributes"
#define _MSC_VER 1930
#define gnu ignored
#include "plugin.hpp"
static QStringList events;
struct FixturePlugin: QsEnginePlugin {
    void init() override { events << "init"; }
    void registerTypes() override { events << "types"; }
    void onReload() override { events << "reload"; }
};
QS_REGISTER_PLUGIN(FixturePlugin);
#undef gnu
#undef _MSC_VER
#pragma clang diagnostic pop
#include "plugin.cpp"

namespace drag {
using HWND = void*;
using UINT = unsigned;
using UINT_PTR = quintptr;
using WPARAM = quintptr;
using LPARAM = qintptr;
using LRESULT = qintptr;
using DWORD = quint32;
using WORD = quint16;
struct POINT { int x, y; };
struct MSLLHOOKSTRUCT { POINT pt; DWORD time; };
#define CALLBACK
#define FAILED(hr) ((hr) < 0)
#define GET_X_LPARAM(l) int(l)
#define GET_Y_LPARAM(l) int(l)
#define MAKELPARAM(x, y) ((x) | ((y) << 16))
enum { HC_ACTION, WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP,
       WM_MBUTTONDOWN, WM_XBUTTONDOWN, WM_TIMER, VK_LBUTTON, VK_RBUTTON, SM_CXDRAG, SM_CYDRAG,
       CLSID_DragDropHelper, CLSCTX_INPROC_SERVER, IID_IDropTargetHelper, WM_APP = 100 };
int leaves = 0, releases = 0, held = 0, posts = 0;
UINT message = 0;
UINT_PTR timer = 0;
struct IDropTargetHelper {
    void DragLeave() { ++leaves; }
    void Release() { ++releases; }
};
int GetAsyncKeyState(int key) { return held == key ? 0x8000 : 0; }
int CoCreateInstance(int, void*, int, int, void** out) {
    static IDropTargetHelper h;
    *out = &h;
    return 0;
}
int GetSystemMetrics(int axis) { return axis == SM_CXDRAG ? 4 : 5; }
void SetTimer(HWND, UINT_PTR id, UINT ms, void*) { check(ms > 0, "delayed cleanup"); timer = id; }
void KillTimer(HWND, UINT_PTR id) { check(id == timer, "own timer"); timer = 0; }
void PostMessageW(HWND, UINT msg, WPARAM, LPARAM) { ++posts; message = msg; }
LRESULT DefWindowProcW(HWND, UINT, WPARAM, LPARAM) { return 1; }
LRESULT CallNextHookEx(HWND, int, WPARAM, LPARAM) { return 0; }
std::atomic<int> cursorX, cursorY, buttonWatchers;
std::atomic<bool> monitorWatched;
std::atomic<HWND> hookTarget = &posts;
void noteHookDelay(bool, DWORD) {}
int maskUpdates = 0;
void applyMaskAtCursor(POINT) { ++maskUpdates; }
void noteCursorMonitor(POINT) {}
bool cursorWakeDue() { return false; }
bool masksNeedEvaluation(POINT) { return false; }
void wakeTracker() { qFatal("unexpected wake"); }
struct SuperDragManager { static bool onMouseHook(WPARAM, MSLLHOOKSTRUCT*) { return false; } };
using DesktopDropManager = SuperDragManager;
struct InputMaskTracker {
    static InputMaskTracker* instance() { qFatal("unexpected publication"); }
    void onCursorMoved() {}
    void onButtonPressed(QPoint, DWORD) {}
    void cursorMonitorChanged(quintptr) {}
    void onHookFailed(DWORD, DWORD) {}
    static LRESULT mouseHookProc(int, WPARAM, LPARAM);
    static LRESULT messageWindowProc(HWND, UINT, WPARAM, LPARAM);
};
#include "drag.inc"
void test() {
    auto press = [](bool left, int dx, int dy) {
        MSLLHOOKSTRUCT info{{-300, 100}, 42};
        auto send = [&](UINT msg) { InputMaskTracker::mouseHookProc(HC_ACTION, msg, reinterpret_cast<LPARAM>(&info)); };
        send(left ? WM_LBUTTONDOWN : WM_RBUTTONDOWN);
        info.pt.x += dx;
        info.pt.y += dy;
        send(WM_MOUSEMOVE);
        send(left ? WM_LBUTTONUP : WM_RBUTTONUP);
    };
    press(true, 3, -4);
    check(posts == 0, "ordinary click");
    check(maskUpdates == 3, "mask updated on press, move and release");
    press(true, -4, 0);
    check(posts == 1 && !timer && !leaves, "left drag defers cleanup to UI thread");
    InputMaskTracker::messageWindowProc(&posts, message, 0, 0);
    check(timer && !leaves, "allow OLE to settle");
    held = VK_RBUTTON;
    InputMaskTracker::messageWindowProc(&posts, WM_TIMER, timer, 0);
    check(!timer && !leaves, "do not clear a new active drag");
    held = 0;
    press(false, 0, 5);
    check(posts == 2, "right drag reaches vertical threshold");
    InputMaskTracker::messageWindowProc(&posts, message, 0, 0);
    InputMaskTracker::messageWindowProc(&posts, WM_TIMER, timer, 0);
    check(!timer && leaves == 1 && releases == 1, "clear stale picture and release helper once");
}
} // namespace drag

namespace panel {
struct PanelAnimationChoice {};
enum class ExclusionMode { Normal, Ignore };
enum class PanelLayer { Top, Bottom };
enum class PanelKeyboardFocus { None, Exclusive };
enum class Intersection { Combine, Subtract };
enum { ABN_STATECHANGE, ABN_POSCHANGED, ABN_FULLSCREENAPP };
struct MSG { int message, wParam; };
struct WinAppBar { static int callbackMessage() { return 101; } };
struct WinPanelStack {
    static WinPanelStack* instance() { qFatal("unexpected restack"); }
    void syncFullscreenApp() {}
};
struct PendingRegion: QObject {
    Q_OBJECT
public:
    QRegion region;
    Intersection mIntersection = Intersection::Combine;
    bool empty() const { return region.isEmpty(); }
    QRegion build() const { return region; }
signals:
    void changed();
};
struct ProxyWindowBase: QObject {
    QWindow surface;
    QWindow* window = &surface;
    bool isVisibleDirect() const { return window->isVisible(); }
    void setVisibleDirect(bool visible) { window->setVisible(visible); }
};
struct WinPanelWindow: ProxyWindowBase {
    bool mClosing = false, mReserveOnly = false, bBackerVisibility = false;
    int mGuestState = 0;
    bool mGuestEverAllowed = false;
    qint64 mGuestHiddenAt = 0;
    QProperty<QString> bNamespace;
    bool guestBlocks();
    int handoffs = 0;
    void releaseForegroundForClose() { ++handoffs; }
    int placements = 0, w = 1, h = 1;
    bool reloadComplete = true, mVisible = true;
    QScreen* mScreen = QGuiApplication::primaryScreen();
    QColor mColor = Qt::transparent;
    PendingRegion mask;
    PendingRegion* mMask = &mask;
    ExclusionMode bExclusionMode = ExclusionMode::Normal;
    PanelLayer bLayer = PanelLayer::Top;
    PanelKeyboardFocus bKeyboardFocus = PanelKeyboardFocus::None;
    Qt::Edge bcExclusionEdge = Qt::LeftEdge;
    int bExclusiveZone = 30;
    struct {
        int removals = 0, invalidations = 0;
        void remove() { ++removals; }
        void invalidatePosition() { ++invalidations; }
    } appBar;
    bool handleNativeMessage(MSG* msg, qintptr* result) {
#include "appbar.inc"
        return false;
    }
    int implicitWidth() const { return w; }
    int implicitHeight() const { return h; }
    auto* hwnd() const { return window->handle(); }
    std::optional<PanelAnimationChoice> animationChoice() { return {}; }
    void beginClose(PanelAnimationChoice) { qFatal("animation"); }
    void reopen() { qFatal("reopen"); }
    void prepareShowAnimation(PanelAnimationChoice) { qFatal("animation"); }
    void runAnimation(bool) { qFatal("animation"); }
    void resetAnimation() {}
    void followFocusedScreen() { qFatal("lost screen binding"); }
    void createWindow() { qFatal("already connected"); }
    void scheduleUpdateDimensions() { ++placements; }
    void visibleChanged() {}
    bool isVisibleDirect() const;
    bool wantsReserveOnly() const;
    void checkReserveOnly();
    void setVisibleDirect(bool);
};
#include "visibility.inc"
void test() {
    WinPanelWindow panel;
    panel.setVisibleDirect(true);
    check(panel.isVisibleDirect() && panel.hwnd() && !panel.window->isVisible() && panel.placements,
          "reserve on a native window without showing Qt surface");
    MSG move{WinAppBar::callbackMessage(), ABN_POSCHANGED};
    qintptr result = -1;
    auto before = panel.placements;
    check(panel.handleNativeMessage(&move, &result) && result == 0 && panel.appBar.invalidations == 1
          && panel.placements == before + 1 && !panel.window->isVisible(), "stacked bar removal reflows hidden reservation");
    panel.setVisibleDirect(false);
    check(!panel.isVisibleDirect() && panel.appBar.removals == 1, "release on hide");
    panel.setVisibleDirect(true);
    auto* owner = panel.hwnd();
    panel.h = 16;
    panel.setVisibleDirect(true);
    check(panel.window->isVisible() && panel.hwnd() == owner, "growth promotes existing window");
    WinPanelWindow passive;
    passive.setVisibleDirect(true);
    passive.mask.region = QRegion(0, 0, 1, 1);
    emit passive.mask.changed();
    check(passive.window->isVisible(), "mask activation promotes an existing reservation");
    WinPanelWindow fill;
    fill.bcExclusionEdge = static_cast<Qt::Edge>(0);
    fill.setVisibleDirect(true);
    check(fill.window->isVisible(), "full-screen anchors remain visible");
    WinPanelWindow interactive;
    interactive.mask.mIntersection = Intersection::Subtract;
    interactive.mask.region = QRegion(0, 0, 1, 1);
    interactive.setVisibleDirect(true);
    check(interactive.window->isVisible(), "subtraction at the origin can leave a stretched edge interactive");
    WinPanelWindow active;
    active.mask.region = QRegion(0, 0, 1, 1);
    active.setVisibleDirect(true);
    check(active.window->isVisible(), "interactive edge remains visible");
    active.setVisibleDirect(false);
    check(active.handoffs == 1, "closing a visible panel releases foreground");
}
} // namespace panel

int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    panel::test();
    warningTest::test();
    shortcuts::test();
    monitorTests();
    QsEnginePlugin::initPlugins();
    QsEnginePlugin::runOnReload();
    check(events == QStringList{"init", "types", "reload"}, "native plugin registration before plugin.cpp globals");
    drag::test();
    if (!failures) qInfo() << "PASS engine community";
    return failures != 0;
}
#include "fixture.moc"