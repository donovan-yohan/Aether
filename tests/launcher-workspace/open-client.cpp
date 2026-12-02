// Build with the transmitting function and adapter extracted by open-host.py.
// Qt values and wire frames are real. Child creation, process census and OS
// identity are recording boundaries, never a launch of the named applications.
#ifdef __aarch64__
#include <arm_acle.h>
#endif
#include <QtCore/QByteArray>
#include <QtCore/QString>
#include <QtCore/QElapsedTimer>
#include <iostream>
#include <vector>
#include <cassert>
#include "temporary_app_launch.hpp"
#include "launcher_open_policy.hpp"
using namespace qs::windows::sys;
using namespace temporaryAppLaunch;
using BOOL = int;
using DWORD = unsigned;
constexpr auto FALSE = 0;
using PWSTR = wchar_t *;
constexpr int FOLDERID_ProgramFiles = 1, FOLDERID_ProgramFilesX86 = 2,
              KF_FLAG_DONT_VERIFY = 0;
int SHGetKnownFolderPath(int, int, void *, PWSTR *p) {
  static wchar_t root[] = L"C:\\Program Files";
  *p = root;
  return 0;
}
bool FAILED(int n) { return n != 0; }
void CoTaskMemFree(PWSTR) {}
namespace unelevated {
bool shellIsElevated() { return false; }
QString quoteArgument(QString s) { return '"' + s + '"'; }
} // namespace unelevated
QString scenario, image;
int creates = 0;
bool released = false;
using Source = QPair<QString, QString>;
struct Entry { void execute() { ++ordinaryCalls; } static inline int ordinaryCalls=0; };
Entry original, replacement;
struct DesktopEntryManager {
  static DesktopEntryManager* instance() {static DesktopEntryManager manager; return &manager;}
  Entry* byId(QString) {return scenario.contains("entrychanged") ? &replacement : &original;}
};
struct WindowsDesktopEntryBackend {
  static Source temporaryLaunchSourceForId(QString) { return {image, image}; }
};
struct DirectApp {
  QString image, directory;
};
DirectApp resolveDirect(Source s) { return {s.first, "C:\\"}; }
void *GetCurrentProcess() { return nullptr; }
bool IsProcessInJob(void *, void *, int *in) {
  *in = 0;
  return true;
}
void *GetForegroundWindow() { return reinterpret_cast<void *>(21); }
bool sameMonitor(const Monitor &) { return !scenario.contains("lostmonitor"); }
quint64 GetTickCount64() {return scenario.contains("expired") ? 9999 : 102;}
QString requestPipe() { std::cerr << "pipe-attempt\n"; return scenario.contains("offline") ? "" : "private"; }
struct QLocalSocket {};
bool openRequest(QLocalSocket &, QString) { return true; }
struct Server {
  bool stillOn(QLocalSocket &) const { return true; }
};
auto trustedServer(QLocalSocket &) { return std::make_unique<Server>(); }
DWORD GetProcessId(int handle) { return handle; }
struct Handle {
  int value;
};
QByteArray wireHandle(Handle h) { return QByteArray::number(h.value, 16); }
struct PROCESS_INFORMATION {
  DWORD dwProcessId = 0;
};
struct CreationFence {
  Handle job{3}, done{4};
  bool arm() { return true; }
  bool create(const wchar_t *, wchar_t *args, const wchar_t *,
              PROCESS_INFORMATION &started) {
    ++creates;
    started.dwProcessId = 40;
    std::cerr << "argv=" << QString::fromStdWString(args).toStdString() << "\n";
    return true;
  }
};
struct PreparedChild {
  explicit PreparedChild(PROCESS_INFORMATION) {}
  Handle process{5}, thread{6};
};
bool isExpectedImage(int, QString) { return true; }
bool noExistingInstance(QString) { std::abort(); }
bool inventory(QString, std::vector<Handle> &instances, DWORD ignored = 0) {
  if (scenario.contains("unreadable"))
    return false;
  if (!ignored && !scenario.startsWith("cold"))
    instances.push_back({7});
  if (!ignored && scenario.contains("secondpid")) instances.push_back({8});
  if (ignored && scenario == "cold-race")
    instances.push_back({7});
  return true;
}
bool send(QLocalSocket &, QByteArray msg) {
  std::cout << msg.constData() << std::flush;
  if (msg == "release\n") {
    assert(!released);
    released = true;
  }
  return true;
}
QByteArray receive(QLocalSocket &, int) {
  std::string line;
  if (!std::getline(std::cin, line))
    return {};
  return QByteArray::fromStdString(line + '\n');
}
namespace qs::windows::sys::temporaryAppLaunch {
// CURRENT
// ADAPTER
// TRANSMITTER
}
int main(int argc, char **argv) {
  assert(argc == 2);
  scenario = argv[1];
  image = scenario.contains("single")
              ? "C:\\Program Files\\Greenshot\\Greenshot.exe"
          : scenario.contains("unknown")
              ? "C:\\Other\\notepad++.exe"
              : "C:\\Program Files\\Notepad++\\notepad++.exe";
  OpenOptions opts{scenario.contains("here") ? "here" : scenario.contains("namedvisit") ? "visit" : "default",
                   scenario.contains("normal") ? "open" : "here",
                   scenario.contains("normal") ? "open" : scenario.contains("visit") ? "visit" : "here",
                   scenario.contains("bring") ? "here" : scenario.contains("normal") ? "open" : "visit", 21};
  if (scenario.contains("onlycold")) opts.closed="open";
  if (scenario.contains("onlymulti")) opts.multi="open";
  if (scenario.contains("onlysingle")) opts.single="open";
  Monitor m{2, QStringLiteral("\\\\?\\DISPLAY#2"), 101, {}};
  auto result = launch("entry", {image, image}, m, &opts);
  if (scenario.contains("freshlaunch")) {
    assert(result == "unconfirmed" && creates == 0 && released);
    released = false;
    ++m.clickTick;
    result = launch("entry", {image, image}, m, &opts); // new, explicit invocation
  }
  auto entry=&original;
  auto options=&opts;
  auto monitor=m;
  auto source=WindowsDesktopEntryBackend::temporaryLaunchSourceForId("entry");
  if (scenario.contains("sourcechanged")) source.first.clear();
  if (scenario.contains("cancelled")) opts.cancelled.store(true);
  const QString entryId="entry";
// GUI_COMPLETION
  std::cerr << "outcome=" << outcome.toStdString() << " ordinary=" << Entry::ordinaryCalls << "\n";
  std::cerr << "result=" << result.toStdString() << " creates=" << creates
            << " released=" << released << "\n";
}