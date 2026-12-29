"""Run the engine's WM refresh callback policy with controlled pipe and timer leaves."""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import re
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument('output', type=Path)
parser.add_argument('case', choices=['startup', 'steady', 'fences', 'transport',
                                    'secondary-workspaces', 'secondary-clients', 'secondary-fences', 'client-events'])
args = parser.parse_args()
repo = Path(__file__).resolve().parents[2]
out = args.output.resolve()
out.mkdir(parents=True)
source_path = repo / 'engine/src/windows/hyprland/connection.cpp'
raw = source_path.read_bytes()
source = raw.decode()
assert 'this->wmRefreshTimer.setSingleShot(true);' in source
print(f'{args.case}: connection.cpp sha256={sha256(raw).hexdigest()}', flush=True)


def section(start, end):
    left = source.index(start)
    return source[left:source.index(end, left)].strip()


shim = r'''
#include <algorithm>
#include <atomic>
#include <cassert>
#include <chrono>
#include <deque>
#include <functional>
#include <iostream>
#include <limits>
#include <map>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <utility>
#include <vector>
using ULONG = unsigned long;
using HANDLE = void*;
using qint32 = int;
using qint64 = long long;
using quint64 = unsigned long long;
template <typename K, typename V> struct QHash : std::map<K, V> {
    void insert(K key, V value) { this->emplace(key, value); }
};
template <typename T> struct QList : std::vector<T> {
    using std::vector<T>::vector;
    bool contains(const T& v) const { return std::find(this->begin(), this->end(), v) != this->end(); }
};
struct QByteArray : std::string {
    bool startsWith(const char* prefix) const { return starts_with(prefix); }
    using std::string::string;
    bool isEmpty() const { return empty(); }
    QByteArray left(size_t n) const { return {data(), n}; }
    QByteArray mid(size_t start) const { return {data() + start, size() - start}; }
    void remove(size_t start, size_t count) { erase(start, count); }
    template <typename T> int indexOf(T needle) const {
        const auto i = find(needle);
        return i == npos ? -1 : static_cast<int>(i);
    }
};
using QVariantMap = std::map<std::string, std::string>;
struct QVariantList : std::vector<QVariantMap> {
    void append(QVariantMap value) { push_back(std::move(value)); }
};
#define QStringLiteral(s) s
struct QChar { char c; QChar(char ch): c(ch) {} unsigned char unicode() const { return c; } };
struct QString : std::string {
    static QString fromUtf8(const QByteArray& bytes) { return {bytes}; }
    QString trimmed() const {
        auto start = find_first_not_of(" \t\r\n");
        if (start == npos) return {};
        return {substr(start, find_last_not_of(" \t\r\n") - start + 1)};
    }
    bool isEmpty() const { return empty(); }
    bool startsWith(const char* prefix) const { return starts_with(prefix); }
    QString mid(size_t offset) const { return {substr(offset)}; }
    quint64 toULongLong(bool* ok, int base) const {
        try { size_t end = 0; const auto result = stoull(*this, &end, base); *ok = end == size(); return result; }
        catch (...) { *ok = false; return 0; }
    }
};
struct Field {
    QString value;
    qint64 number = std::numeric_limits<qint64>::min();
    std::string toVariant() const {
        return number == std::numeric_limits<qint64>::min() ? std::string(value) : std::to_string(number);
    }
    QString toString() const { return value; }
    qint64 toInteger(qint64 fallback) const { return number == std::numeric_limits<qint64>::min() ? fallback : number; }
    bool isString() const { return value == "DISPLAY7" || value == "one"; }
    bool isObject() const { return value == "token" || value == "workspace"; }
    bool isNull() const { return value == "null"; }
    bool isUndefined() const { return value.empty(); }
    Field toObject() const { return *this; }
    Field operator[](const char* name) const {
        if (std::string(name) != "id") return {};
        if (value == "workspace") return {{}, 1};
        if (value == "active-workspace") return {{}, 14};
        return {};
    }
};
struct Value {
    std::string reply;
    Value toObject() const { return *this; }
    bool isObject() const { return reply != "bad-workspace"; }
    Field operator[](const char* name) const {
        const std::string key = name;
        if (reply == "j/workspaces" || reply == "bad-workspace-field") {
            if (key == "name") return {{"one"}};
            if (key == "id") return {{}, 1};
            if (key == "monitorID" && reply == "j/workspaces") return {{}, 0};
            return {};
        }
        if (key == "address") return {{reply == "bad-client" ? "0xno" : "0x123"}};
        if (key == "workspace") return {{"workspace"}};
        if (key == "activeWorkspace") return {{"active-workspace"}};
        if (key == "name") return {{reply == "bad-row" ? "" : "DISPLAY7"}};
        return {{reply == "retired" ? "null" : "token"}};
    }
};
struct Array : std::vector<Value> { bool isEmpty() const { return empty(); } };
struct QJsonDocument {
    std::string reply;
    static QJsonDocument fromJson(const QByteArray& json) { return {json}; }
    bool isArray() const { return reply == "valid" || reply == "retired" || reply == "bad-row" || reply == "[]"
        || reply == "j/workspaces" || reply == "j/clients" || reply == "bad-client"
        || reply == "bad-workspace" || reply == "bad-workspace-field"; }
    Array array() const { return isArray() && reply != "[]" ? Array{{Value{reply}}} : Array{}; }
};
struct QLocalSocket {
    enum State { ConnectedState, UnconnectedState };
    State current = ConnectedState;
    QByteArray incoming;
    State state() const { return current; }
    std::uintptr_t socketDescriptor() const { return 7; }
    QByteArray readAll() { return std::exchange(incoming, {}); }
};
static bool wmForwarded(const QByteArray& name) { return name == "movewindowv2" || name == "workspacev2"; }
static std::atomic<ULONG> monitorPid = 10, eventServer = 10;
static std::atomic<int> monitorCalls = 0, applyingReads = 0;
static std::atomic<const char*> answer = "";
static std::atomic<const char*> wsAnswer = "j/workspaces", clientAnswer = "j/clients";
static std::atomic<ULONG> wsPid = 10, clientPid = 10;
static bool GetNamedPipeServerProcessId(HANDLE, ULONG* pid) { *pid = eventServer; return *pid != 0; }
[[maybe_unused]] static QByteArray wmRequest(const std::wstring&, const QByteArray& request, ULONG* serverPid = nullptr) {
    if (request == "j/monitors") {
        ++monitorCalls;
        if (serverPid && *answer.load()) *serverPid = monitorPid;
        return answer.load();
    }
    assert(request == "j/workspaces" || request == "j/clients");
    ++applyingReads;
    return request == "j/workspaces" ? wsAnswer.load() : clientAnswer.load();
}
[[maybe_unused]] static QByteArray wmRequest(const std::wstring& pipe, const QByteArray& request,
                                            ULONG expected, bool* foreign = nullptr) {
    if (request == "j/monitors" && *answer.load() && (expected == 0 || expected != monitorPid)) {
        ++monitorCalls;
        if (foreign) *foreign = true;
        return {};
    }
    if (request != "j/monitors" && expected != (request == "j/workspaces" ? wsPid.load() : clientPid.load())) {
        ++applyingReads;
        if (foreign) *foreign = true;
        return {};
    }
    return wmRequest(pipe, request, nullptr);
}
struct HyprlandIpc;
namespace Qt { enum ConnectionType { QueuedConnection }; }
static std::deque<std::function<void()>> queued;
static std::mutex lock;
struct QMetaObject {
    static void invokeMethod(HyprlandIpc*, std::function<void()> task, Qt::ConnectionType) {
        std::scoped_lock guard(lock); queued.push_back(std::move(task));
    }
};
static void drain(int count) {
    for (int i = 0; i < count; ++i) {
        std::function<void()> task;
        for (int tick = 0; !task && tick < 2000; ++tick) {
            {
                std::scoped_lock guard(lock);
                if (!queued.empty()) { task = std::move(queued.front()); queued.pop_front(); }
            }
            if (!task) std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        assert(task); task();
    }
}
namespace qs::windows {
struct InputMaskTracker {
    static InputMaskTracker* instance() { static InputMaskTracker tracker; return &tracker; }
    void resetCursorMonitor() {}
};
}
#define emit
struct HyprlandIpc {
    QLocalSocket socket;
    QLocalSocket* wmSocket = &socket;
    bool wmRefreshing = false;
    bool wmRefreshAgain = false;
    std::wstring wmRequestPipe;
    unsigned wmConnectionEpoch = 1;
    unsigned appearanceRevision = 1;
    unsigned wmModelRevision = 1;
    QByteArray wmBuffer;
    struct PendingEvents : std::vector<std::pair<QByteArray, QByteArray>> {
        void append(value_type row) { push_back(std::move(row)); }
    } wmPendingEvents;
    QVariantList mAppearanceMonitors;
    int notices = 0, applyAttempts = 0;
    size_t appliedClients = 0;
    int wmRefreshDelay = 25;
    struct Timer {
        bool active = false;
        int delay = 25, starts = 0;
        void start(int ms = 25) { active = true; delay = ms; ++starts; }
        void stop() { active = false; }
        bool isActive() const { return active; }
    } wmRefreshTimer;
    void wmRefresh();
    void wmReadEvents();
    void scheduleWmRefresh();
    void onScreensChanged();
    void publishAppearance(QVariantList rows);
    void invalidateWmAppearance();
    void appearanceMonitorsChanged() { ++notices; }
    QString global;
    QByteArray raw;
    void dispatchGlobal(const QString& name) { global = name; }
    void emitEvent(const QByteArray& name, const QByteArray&) { raw = name; }
    int cursorMonitor() const { return 0; }
    void syncMonitors(bool) {}
    void updateFocusedMonitor(int) {}
    APPLY_RESULT wmApply(const QByteArray&, const QByteArray&, const QByteArray&);
};
'''

driver = r'''
static void fire(HyprlandIpc& ipc) {
    assert(ipc.wmRefreshTimer.isActive());
    ipc.wmRefreshTimer.stop();
    ipc.wmRefresh(); drain(2);
}
int main(int argc, char** argv) {
    assert(argc == 2);
    const std::string scenario = argv[1];
    HyprlandIpc ipc;
    if (scenario == "startup") {
        ipc.wmRefresh(); drain(2); // event socket connected before the request pipe has an answer
        assert(ipc.mAppearanceMonitors.empty() && monitorCalls == 1 && ipc.wmRefreshTimer.isActive());
        for (int i = 0; i < 8; ++i) {
            const int prior = ipc.wmRefreshTimer.delay;
            fire(ipc);
            assert(ipc.wmRefreshTimer.delay >= prior && ipc.wmRefreshTimer.delay <= 1000);
        }
        assert(ipc.wmRefreshTimer.delay == 1000 && monitorCalls == 9 && applyingReads == 0);
        answer = "valid";
        fire(ipc); // no new event; same event pipe, same request owner
        assert(ipc.mAppearanceMonitors.size() == 1 && ipc.notices == 1 && !ipc.wmRefreshTimer.isActive());
    } else if (scenario == "steady") {
        answer = "valid"; ipc.wmRefresh(); drain(2);
        assert(ipc.mAppearanceMonitors.size() == 1 && ipc.notices == 1 && !ipc.wmRefreshTimer.isActive());
        answer = ""; ipc.wmRefresh(); drain(2);
        assert(ipc.mAppearanceMonitors.size() == 1 && ipc.notices == 1 && ipc.wmRefreshTimer.isActive());
        const auto misses = ipc.wmRefreshTimer.starts;
        for (int i = 0; i < 10; ++i) requestRefresh(ipc);
        assert(ipc.wmRefreshTimer.starts == misses && monitorCalls == 2);
        answer = "not-json"; fire(ipc);
        answer = "bad-row"; fire(ipc);
        assert(ipc.mAppearanceMonitors.size() == 1 && ipc.notices == 1 && ipc.wmRefreshTimer.isActive());
        answer = "valid"; fire(ipc);
        assert(ipc.mAppearanceMonitors.size() == 1 && ipc.notices == 1 && !ipc.wmRefreshTimer.isActive());
        answer = "[]"; ipc.wmRefresh(); drain(2);
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 2 && !ipc.wmRefreshTimer.isActive());
    } else if (scenario == "fences") {
        answer = "valid"; ipc.wmRefresh(); drain(2);
        assert(ipc.notices == 1);
        ipc.wmRefresh();
        for (int i = 0; i < 10; ++i) requestRefresh(ipc);
        ipc.onScreensChanged(); // hold old snapshot while actual Qt topology handler retires it
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 2);
        drain(2);
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 2 && ipc.wmRefreshTimer.isActive());
        fire(ipc);
        assert(ipc.notices == 3 && !ipc.wmRefreshTimer.isActive());
        monitorPid = 11; ipc.wmRefresh(); drain(2);
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 4 && ipc.wmRefreshTimer.isActive());
        monitorPid = 10; fire(ipc);
        assert(ipc.notices == 5 && !ipc.wmRefreshTimer.isActive());
        eventServer = 0; ipc.wmRefresh(); drain(2);
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 6 && ipc.wmRefreshTimer.isActive());
        eventServer = 10; ipc.wmRefreshTimer.stop(); ipc.wmRefresh();
        ++ipc.wmConnectionEpoch;
        ipc.socket.current = QLocalSocket::UnconnectedState;
        drain(2);
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 6 && !ipc.wmRefreshTimer.isActive());
        ipc.socket.current = QLocalSocket::ConnectedState;
        ipc.wmRefresh(); drain(2);
        assert(ipc.notices == 7 && !ipc.wmRefreshTimer.isActive());
    } else if (scenario == "secondary-workspaces" || scenario == "secondary-clients") {
        const bool workspaces = scenario == "secondary-workspaces";
        auto& response = workspaces ? wsAnswer : clientAnswer;
        const auto good = response.load();
        answer = "valid";
        response = "";
        ipc.wmRefresh();
        drain(1); // early monitor publication, while the full completion is still queued
        assert(ipc.notices == 1 && ipc.mAppearanceMonitors.size() == 1 && ipc.applyAttempts == 0);
        assert(ipc.mAppearanceMonitors[0].at("activeWorkspaceId") == "14");
        drain(1);
        assert(ipc.applyAttempts == 0 && !ipc.wmRefreshing && ipc.wmRefreshTimer.isActive());
        assert(ipc.wmRefreshTimer.delay == 50 && monitorCalls == 1 && applyingReads == 2);
        response = good;
        fire(ipc); // no event to drive the now-responsive startup request
        assert(ipc.applyAttempts == 1 && ipc.appliedClients == 1 && ipc.notices == 1);
        assert(!ipc.wmRefreshTimer.isActive() && ipc.wmRefreshDelay == 25);

        response = "";
        ipc.wmRefresh(); drain(2);
        for (int attempt = 0; attempt < 8; ++attempt) {
            assert(ipc.applyAttempts == 1 && ipc.appliedClients == 1 && ipc.notices == 1);
            const int prior = ipc.wmRefreshTimer.delay;
            const auto starts = ipc.wmRefreshTimer.starts;
            for (int event = 0; event < 8; ++event) requestRefresh(ipc);
            assert(ipc.wmRefreshTimer.starts == starts);
            switch (attempt % 4) {
            case 0: response = ""; break;
            case 1: response = "not-json"; break;
            case 2: response = workspaces ? "bad-workspace" : "bad-client"; break;
            case 3: response = workspaces ? "bad-workspace-field" : "not-json"; break;
            }
            fire(ipc);
            assert(ipc.wmRefreshTimer.isActive() && ipc.wmRefreshTimer.delay == std::min(1000, 2 * prior));
        }
        assert(ipc.wmRefreshTimer.delay == 1000 && monitorCalls == 11 && applyingReads == 22);
        response = good;
        clientAnswer = "[]"; // legitimate zero clients clears the retained assignment
        fire(ipc); // same pipe, no event
        assert(ipc.applyAttempts == 2 && ipc.appliedClients == 0 && ipc.notices == 1);
        assert(!ipc.wmRefreshTimer.isActive() && ipc.wmRefreshDelay == 25);
        response = ""; ipc.wmRefresh(); drain(2);
        answer = "[]"; fire(ipc); // different from unavailable data, even with unresolved secondaries
        assert(ipc.mAppearanceMonitors.empty() && ipc.notices == 2 && ipc.applyAttempts == 2);
        assert(!ipc.wmRefreshTimer.isActive() && ipc.wmRefreshDelay == 25 && applyingReads == 26);
    } else if (scenario == "secondary-fences") {
        answer = "valid"; ipc.wmRefresh(); drain(2);
        assert(ipc.applyAttempts == 1 && ipc.appliedClients == 1 && ipc.notices == 1);
        clientAnswer = "[]";
        ipc.wmRefresh(); drain(1); // a valid old batch has not applied yet
        ipc.onScreensChanged();
        drain(1);
        assert(ipc.applyAttempts == 1 && ipc.appliedClients == 1 && ipc.notices == 2);
        assert(ipc.wmRefreshTimer.isActive() && ipc.wmRefreshTimer.delay == 25);
        wsPid = 11; fire(ipc);
        assert(ipc.applyAttempts == 1 && ipc.notices == 3 && ipc.wmRefreshTimer.delay == 50);
        wsPid = 10; clientPid = 11; fire(ipc);
        assert(ipc.applyAttempts == 1 && ipc.notices == 3 && ipc.wmRefreshTimer.delay == 100);
        clientPid = 10; fire(ipc);
        assert(ipc.applyAttempts == 2 && ipc.appliedClients == 0 && ipc.notices == 3);

        clientAnswer = "";
        ipc.wmRefresh(); drain(1); // hold an old failed completion past disconnect/reconnect
        ++ipc.wmConnectionEpoch;
        ipc.wmRefreshAgain = false; // the disconnect handler clears the retired generation's request
        ipc.wmRefresh(); // the successor connection requests a refresh while the worker is still owned
        drain(1);
        assert(ipc.applyAttempts == 2 && ipc.wmRefreshTimer.isActive() && ipc.wmRefreshTimer.delay == 25);
        clientAnswer = "j/clients"; fire(ipc);
        assert(ipc.applyAttempts == 3 && ipc.appliedClients == 1 && !ipc.wmRefreshTimer.isActive());
    } else if (scenario == "client-events") {
        answer = "valid"; ipc.wmRefresh(); drain(2);
        clientAnswer = "[]";
        ipc.wmRefresh(); drain(1);
        ipc.socket.incoming = "aether>>global  fixture:launcher \ncustom>>payload\n";
        ipc.wmReadEvents();
        assert(ipc.global == "fixture:launcher" && ipc.raw == "custom" && ipc.wmPendingEvents.empty());
        ipc.socket.incoming = "movewindowv2>>fixture\n";
        ipc.wmReadEvents(); drain(1);
        assert(ipc.applyAttempts == 1 && ipc.appliedClients == 1 && ipc.wmPendingEvents.size() == 1);
        assert(ipc.wmRefreshTimer.isActive() && ipc.wmRefreshTimer.delay == 25 && ipc.notices == 1);
        fire(ipc);
        assert(ipc.applyAttempts == 2 && ipc.appliedClients == 0 && ipc.wmPendingEvents.empty());
        assert(!ipc.wmRefreshTimer.isActive() && ipc.notices == 1);
    } else { assert(false); }
    std::cout << "PASS " << scenario << ": " << monitorCalls << " monitor reads, " << ipc.notices << " appearance publications\n";
}
'''

if args.case == 'transport':
    timeout = re.search(r'^constexpr int WM_REQUEST_TIMEOUT_MS = \d+;$', source, re.M)
    fixture = Path(__file__).with_name('wm_request_fixture.cpp.in').read_text()
    implementation = section('QByteArray wmRequest(', "// the WM's events")
    definitions = timeout.group() if timeout else '#define V1'
    parts = [fixture.replace('// EXTRACT_WM_REQUEST_HERE', definitions + '\n' + implementation)]
else:
    constants = '\n'.join(re.findall(r'^constexpr int WM_REFRESH_\w+ = \d+;$', source, re.M))
    schedule = ('void HyprlandIpc::scheduleWmRefresh()' in source)
    apply = re.search(r'^(void|bool) HyprlandIpc::wmApply\(', source, re.M)
    assert apply is not None
    result_type = apply.group(1)
    # Compile the real admission head, replacing only the downstream Qt models with recording leaves.
    admission = source[apply.start():source.index('\n\t// the WM\'s monitors -> ours', apply.start())]
    admitted = '\n    ++this->applyAttempts;\n    this->appliedClients = clientWorkspace.size();\n    this->wmPendingEvents.clear();\n'
    if result_type == 'bool':
        admitted += '    return true;\n'
    parts = [shim.replace('APPLY_RESULT', result_type), constants,
             section('void HyprlandIpc::onScreensChanged(', 'HyprlandMonitor* HyprlandIpc::cursorMonitor('),
             section('void HyprlandIpc::wmRefresh(', apply.group()), admission + admitted + '}',
             section('void HyprlandIpc::publishAppearance(', 'void HyprlandIpc::wmLeave(')]
    if schedule:
        parts.append(section('void HyprlandIpc::wmReadEvents(', 'void HyprlandIpc::scheduleWmRefresh('))
        parts.append(section('void HyprlandIpc::scheduleWmRefresh(', 'void HyprlandIpc::wmRefresh('))
    else:
        parts.append(section('void HyprlandIpc::wmReadEvents(', 'void HyprlandIpc::wmRefresh('))
    parts += ['static void requestRefresh(HyprlandIpc& ipc) { ipc.' + ('scheduleWmRefresh' if schedule else 'wmRefresh') + '(); }', driver]
cpp = out / 'wm_refresh_extracted.cpp'
cpp.write_text('\n'.join(parts))
exe = out / 'wm_refresh_host'
subprocess.run(['clang++', '-std=c++20', '-Wall', '-Wextra', '-Werror', '-pthread', str(cpp), '-o', str(exe)],
               check=True, env={**os.environ, 'TMPDIR': str(out)})
completed = subprocess.run([str(exe), args.case], text=True, capture_output=True)
(out / 'result.txt').write_text(f'exit={completed.returncode}\n' + completed.stdout + completed.stderr)
print(completed.stdout + completed.stderr, end='')
raise SystemExit(0 if completed.returncode == 0 else 1)
