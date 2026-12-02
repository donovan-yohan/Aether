#include "temporary_app_launch.hpp"

#include <array>
#include <atomic>
#include <memory>
#include <string>
#include <utility>


#include <qbytearray.h>
#include <qdir.h>
#include <qelapsedtimer.h>
#include <qendian.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qguiapplication.h>
#include <qlogging.h>
#include <qlocalsocket.h>
#include <qobject.h>
#include <qscreen.h>
#include <qscreen_platform.h>
#include <qt_windows.h>

#include <objbase.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <tlhelp32.h>
#include <wrl/client.h>

#include "../../core/qmlscreen.hpp"
#include "../desktopentry_backend.hpp"
#include "unelevated.hpp"
#include "launcher_open_policy.hpp"
#include <vector>

using Microsoft::WRL::ComPtr;

namespace qs::windows::sys::temporaryAppLaunch {
struct ScreenLifetime {
	std::atomic_bool removed {false};
	QMetaObject::Connection removal;
	QMetaObject::Connection destruction;
	~ScreenLifetime() {
		QObject::disconnect(removal);
		QObject::disconnect(destruction);
	}
};

namespace {

struct Handle {
	HANDLE value;
	explicit Handle(HANDLE value): value(value) {}
	Handle(const Handle&) = delete;
	Handle& operator=(const Handle&) = delete;
	Handle(Handle&& other) noexcept: value(std::exchange(other.value, nullptr)) {}
	~Handle() { close(); }
	bool close() {
		if (value == nullptr || value == INVALID_HANDLE_VALUE) return true;
		if (!CloseHandle(value)) return false;
		value = nullptr;
		return true;
	}
};

struct PreparedChild {
	explicit PreparedChild(const PROCESS_INFORMATION& child): process(child.hProcess), thread(child.hThread) {}
	const Handle process;
	const Handle thread;
};

struct AttributeList {
	LPPROC_THREAD_ATTRIBUTE_LIST value = nullptr;
	~AttributeList() { if (value != nullptr) DeleteProcThreadAttributeList(value); }
};

// AetherWM must hold its own job handle before the sole create call. If the pipe fails
// mid-create, the WM keeps the job armed through creation completion or actual shell death.
struct CreationFence {
	Handle job {CreateJobObjectW(nullptr, nullptr)};
	const Handle done {CreateEventW(nullptr, TRUE, FALSE, nullptr)};

	~CreationFence() { settle(); } // also refusal before create

	bool arm() const {
		JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits {};
		limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
		return job.value != nullptr && done.value != nullptr
		    && SetInformationJobObject(job.value, JobObjectExtendedLimitInformation, &limits, sizeof(limits));
	}

	bool create(const wchar_t* image, wchar_t* argv0, const wchar_t* directory, PROCESS_INFORMATION& started) {
		SIZE_T size = 0;
		InitializeProcThreadAttributeList(nullptr, 1, 0, &size);
		if (size == 0) return false;
		auto storage = std::make_unique<unsigned char[]>(size);
		auto* list = reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(storage.get());
		if (!InitializeProcThreadAttributeList(list, 1, 0, &size)) return false;
		const auto attributes = AttributeList {list};
		if (!UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_JOB_LIST, &job.value, sizeof(job.value), nullptr, nullptr))
			return false;

		STARTUPINFOEXW startup {};
		startup.StartupInfo.cb = sizeof(startup);
		startup.StartupInfo.dwFlags = STARTF_USESHOWWINDOW;
		startup.StartupInfo.wShowWindow = SW_SHOWNORMAL;
		startup.lpAttributeList = list;
		const auto created = CreateProcessW(image, argv0, nullptr, nullptr, FALSE,
		                                    CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT,
		                                    nullptr, directory, &startup.StartupInfo, &started);
		settle();
		return created;
	}

private:
	bool settled = false;
	void settle() {
		// Observing done means the live custodian is already the only possible armed
		// job owner. If this close fails, do not publish the receipt; the WM can
		// still observe our exact process exit. A failed signal can retry at destruction.
		if (!settled && job.close() && done.value != nullptr) settled = SetEvent(done.value) != FALSE;
	}
};

struct ComApartment {
	const HRESULT result = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
	~ComApartment() { if (SUCCEEDED(result)) CoUninitialize(); }
};

QString monitorDevice(HMONITOR monitor) {
	MONITORINFOEXW info {};
	info.cbSize = sizeof(info);
	if (monitor == nullptr || !GetMonitorInfoW(monitor, reinterpret_cast<MONITORINFO*>(&info))) return {};
	// The GDI source name is not QScreen::name() and, by itself, can be reused by another target.
	// Bind its one active monitor interface to this HMONITOR; no ordinal/nearest/primary fallback.
	QString device;
	for (DWORD index = 0; index < 64; ++index) {
		DISPLAY_DEVICEW target {};
		target.cb = sizeof(target);
		if (!EnumDisplayDevicesW(info.szDevice, index, &target, EDD_GET_DEVICE_INTERFACE_NAME)) return device;
		if (!(target.StateFlags & DISPLAY_DEVICE_ACTIVE)) continue;
		if (!device.isEmpty() || target.DeviceID[0] == L'\0') return {};
		device = QString::fromWCharArray(target.DeviceID);
	}
	return {};
}

bool sameMonitor(const Monitor& monitor) {
	return monitor.lifetime && !monitor.lifetime->removed.load() && !monitor.device.isEmpty()
	    && monitorDevice(reinterpret_cast<HMONITOR>(monitor.handle)) == monitor.device
	    && !monitor.lifetime->removed.load();
}

bool localPath(const QString& path) {
	if (path.size() < 4 || !path[0].isLetter() || path[1] != u':' || path[2] != u'\\') return false;
	const auto drive = path.first(3).toStdWString();
	return GetDriveTypeW(drive.c_str()) == DRIVE_FIXED;
}

bool localFile(const QString& path) {
	if (!localPath(path)) return false;
	const auto wide = path.toStdWString();
	const auto attrs = GetFileAttributesW(wide.c_str());
	return attrs != INVALID_FILE_ATTRIBUTES && !(attrs & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT));
}

bool guiImage(const QString& path) {
	// Only own the lifecycle of direct GUI executables, never console/script launchers or execution aliases.
	QFile file(path);
	if (!file.open(QIODevice::ReadOnly)) return false;
	const auto dos = file.read(64);
	if (dos.size() != 64 || qFromLittleEndian<quint16>(dos.constData()) != IMAGE_DOS_SIGNATURE) return false;
	const auto offset = qFromLittleEndian<quint32>(dos.constData() + 60);
	if (offset < 64 || !file.seek(offset)) return false;
	const auto pe = file.read(24 + 70);
	if (pe.size() != 24 + 70 || qFromLittleEndian<quint32>(pe.constData()) != IMAGE_NT_SIGNATURE) return false;
	const auto* bytes = pe.constData();
	const auto size = qFromLittleEndian<quint16>(bytes + 20);
	const auto magic = qFromLittleEndian<quint16>(bytes + 24);
	return size >= 70 && (magic == IMAGE_NT_OPTIONAL_HDR32_MAGIC || magic == IMAGE_NT_OPTIONAL_HDR64_MAGIC)
	    && qFromLittleEndian<quint16>(bytes + 24 + 68) == IMAGE_SUBSYSTEM_WINDOWS_GUI;
}

struct DirectApp { QString image; QString directory; };

DirectApp resolveDirect(const QPair<QString, QString>& source) {
	const auto path = QDir::toNativeSeparators(source.first);
	if (!localFile(path)) return {};
	const auto file = QFileInfo(path);
	if (file.suffix().compare(QStringLiteral("exe"), Qt::CaseInsensitive) == 0 && guiImage(path)) {
		return {path, QDir::toNativeSeparators(file.absolutePath())};
	}
	if (file.suffix().compare(QStringLiteral("lnk"), Qt::CaseInsensitive) != 0 || source.second.isEmpty()) return {};

	const auto com = ComApartment();
	if (FAILED(com.result) && com.result != RPC_E_CHANGED_MODE) return {};
	ComPtr<IShellLinkW> link;
	ComPtr<IPersistFile> persisted;
	const auto native = path.toStdWString();
	if (FAILED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link)))
	    || FAILED(link.As(&persisted)) || FAILED(persisted->Load(native.c_str(), STGM_READ))) return {};

	ComPtr<IShellLinkDataList> metadata;
	DWORD flags = 0;
	int show = 0;
	if (FAILED(link.As(&metadata)) || FAILED(metadata->GetFlags(&flags))
	    || (flags & (SLDF_RUNAS_USER | SLDF_HAS_DARWINID | SLDF_HAS_EXP_SZ | SLDF_RUN_WITH_SHIMLAYER))
	    || FAILED(link->GetShowCmd(&show)) || show != SW_SHOWNORMAL) return {};

	std::array<wchar_t, 32768> image {}, directory {}, args {};
	if (FAILED(link->GetArguments(args.data(), static_cast<int>(args.size()))) || args.front() != L'\0'
	    || link->GetPath(image.data(), static_cast<int>(image.size()), nullptr, SLGP_RAWPATH) != S_OK
	    || FAILED(link->GetWorkingDirectory(directory.data(), static_cast<int>(directory.size())))) return {};
	auto target = QDir::toNativeSeparators(QString::fromWCharArray(image.data()));
	auto cwd = QDir::toNativeSeparators(QString::fromWCharArray(directory.data()));
	if (target.compare(QDir::toNativeSeparators(source.second), Qt::CaseInsensitive) != 0 || !localFile(target)
	    || !target.endsWith(QStringLiteral(".exe"), Qt::CaseInsensitive) || !guiImage(target)) return {};
	if (!cwd.isEmpty() && (!localPath(cwd) || !QFileInfo(cwd).isDir())) return {};
	if (cwd.isEmpty()) cwd = QDir::toNativeSeparators(QFileInfo(target).absolutePath());
	return {target, cwd};
}

bool noExistingInstance(const QString& image) {
	// Deliberately conservative: a same-name image or an unavailable inventory cannot distinguish
	// a single-instance activation from a new app. The ordinary entry remains available.
	const auto snapshot = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
	if (snapshot.value == INVALID_HANDLE_VALUE) return false;
	const auto exe = QFileInfo(image).fileName().toStdWString();
	PROCESSENTRY32W entry {};
	entry.dwSize = sizeof(entry);
	if (!Process32FirstW(snapshot.value, &entry)) return false;
	do {
		if (_wcsicmp(entry.szExeFile, exe.c_str()) == 0) return false;
	} while (Process32NextW(snapshot.value, &entry));
	return GetLastError() == ERROR_NO_MORE_FILES;
}

bool isExpectedImage(HANDLE process, const QString& expected) {
	std::array<wchar_t, 32768> actual {};
	DWORD length = static_cast<DWORD>(actual.size());
	return QueryFullProcessImageNameW(process, 0, actual.data(), &length)
	    && QString::fromWCharArray(actual.data(), length).compare(expected, Qt::CaseInsensitive) == 0;
}

using launcherOpen::Action;
using launcherOpen::Capability;

Capability capabilityFor(const QString& image) {
	// Only the installed, argument-free application entry; never infer a verb from
	// its display name, a basename collision, or how many windows happen to exist.
	for (const auto* folder : {&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86}) {
		PWSTR raw = nullptr;
		if (FAILED(SHGetKnownFolderPath(*folder, KF_FLAG_DONT_VERIFY, nullptr, &raw))) continue;
		const auto root = QString::fromWCharArray(raw);
		CoTaskMemFree(raw);
		if (image.compare(root + QStringLiteral("\\Notepad++\\notepad++.exe"), Qt::CaseInsensitive) == 0)
			return Capability::IndependentWindow;
		if (image.compare(root + QStringLiteral("\\Greenshot\\Greenshot.exe"), Qt::CaseInsensitive) == 0)
			return Capability::SingleInstance;
	}
	return Capability::Unknown;
}

// Retain query/synchronize handles: a reused numeric PID is not an app identity.
// A same-basename process we cannot identify is not evidence of a closed app.
bool inventory(const QString& image, std::vector<Handle>& processes, DWORD ignore = 0) {
	const Handle snapshot(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
	PROCESSENTRY32W e {};
	e.dwSize = sizeof(e);
	const auto name = QFileInfo(image).fileName().toStdWString();
	if (snapshot.value == INVALID_HANDLE_VALUE || !Process32FirstW(snapshot.value, &e)) return false;
	do {
		if (e.th32ProcessID == ignore || _wcsicmp(name.c_str(), e.szExeFile) != 0) continue;
		Handle process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, e.th32ProcessID));
		if (!process.value || !isExpectedImage(process.value, image)) return false;
		processes.emplace_back(std::move(process));
	} while (Process32NextW(snapshot.value, &e));
	return GetLastError() == ERROR_NO_MORE_FILES;
}

QString requestPipe() {
	// Environment selects an address, not an identity. Force the Win32 local pipe namespace.
	auto runtime = qEnvironmentVariable("XDG_RUNTIME_DIR");
	runtime.replace(u'\\', u'/');
	const auto signature = qEnvironmentVariable("HYPRLAND_INSTANCE_SIGNATURE");
	if (runtime.isEmpty() || runtime.contains(QChar::Null) || signature.isEmpty() || signature.contains(QChar::Null)
	    || signature.contains(u'/') || signature.contains(u'\\')) return {};
	return QStringLiteral("\\\\.\\pipe\\") + runtime + "/hypr/" + signature + "/.socket.sock";
}

bool openRequest(QLocalSocket& socket, const QString& pipe) {
	// QLocalSocket::connectToServer() can retry a busy Windows pipe in repeated 5s waits.
	// Own opening here to bound the operation and forbid impersonation before authentication.
	const auto path = pipe.toStdWString();
	QElapsedTimer timer;
	timer.start();
	while (timer.elapsed() < 450) {
		auto handle = CreateFileW(path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
		                          FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, nullptr);
		if (handle != INVALID_HANDLE_VALUE) {
			socket.setReadBufferSize(128);
			return socket.setSocketDescriptor(reinterpret_cast<qintptr>(handle), QLocalSocket::ConnectedState);
		}
		const auto error = GetLastError();
		const auto remaining = 450 - timer.elapsed();
		if (error != ERROR_PIPE_BUSY || remaining <= 0
		    || !WaitNamedPipeW(path.c_str(), static_cast<DWORD>(remaining))) return false;
	}
	return false;
}

QString installedImage() {
	// The default current-user installer owns this trust root. Do not accept a PATH match, an
	// environment override, the general external-WM setting, or an image path sent over IPC.
	PWSTR folder = nullptr;
	if (FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, nullptr, &folder))) return {};
	const auto image = QString::fromWCharArray(folder) + QStringLiteral("\\AetherShell\\aetherwm\\bin\\aetherwm.exe");
	CoTaskMemFree(folder);
	return image;
}

bool sameLocalUser(HANDLE process) {
	HANDLE ours = nullptr, theirs = nullptr;
	if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &ours)) return false;
	const auto self = Handle(ours);
	if (!OpenProcessToken(process, TOKEN_QUERY, &theirs)) return false;
	const auto peer = Handle(theirs);
	alignas(TOKEN_USER) std::array<BYTE, sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE> a {}, b {};
	DWORD length = 0;
	return GetTokenInformation(self.value, TokenUser, a.data(), static_cast<DWORD>(a.size()), &length)
	    && GetTokenInformation(peer.value, TokenUser, b.data(), static_cast<DWORD>(b.size()), &length)
	    && EqualSid(reinterpret_cast<TOKEN_USER*>(a.data())->User.Sid, reinterpret_cast<TOKEN_USER*>(b.data())->User.Sid);
}

struct TrustedServer {
	Handle process;
	Handle image;
	ULONG pid;
	ULONG session;
	bool stillOn(const QLocalSocket& socket) const {
		if (socket.state() != QLocalSocket::ConnectedState || WaitForSingleObject(process.value, 0) != WAIT_TIMEOUT) return false;
		const auto pipe = reinterpret_cast<HANDLE>(socket.socketDescriptor());
		ULONG currentPid = 0, currentSession = 0;
		return GetNamedPipeServerProcessId(pipe, &currentPid) && currentPid == pid
		    && GetNamedPipeServerSessionId(pipe, &currentSession) && currentSession == session;
	}
};

std::unique_ptr<TrustedServer> trustedServer(const QLocalSocket& socket) {
	const auto pipe = reinterpret_cast<HANDLE>(socket.socketDescriptor());
	ULONG pid = 0, session = 0;
	DWORD actualSession = 0, ownSession = 0;
	if (!GetNamedPipeServerProcessId(pipe, &pid) || pid == 0 || !GetNamedPipeServerSessionId(pipe, &session)
	    || !ProcessIdToSessionId(pid, &actualSession) || !ProcessIdToSessionId(GetCurrentProcessId(), &ownSession)
	    || session != ownSession || actualSession != ownSession) return {};
	auto process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, pid));
	if (process.value == nullptr || !sameLocalUser(process.value)) return {};
	const auto expected = installedImage();
	if (!localFile(expected) || !isExpectedImage(process.value, expected)) return {};
	const auto path = expected.toStdWString();
	// Hold the installed image against replacement through the handoff; also refuse redirected ancestors.
	auto image = Handle(CreateFileW(path.c_str(), FILE_READ_ATTRIBUTES, FILE_SHARE_READ, nullptr,
	                                OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
	if (image.value == INVALID_HANDLE_VALUE) return {};
	std::array<wchar_t, 32768> resolved {};
	const auto size = GetFinalPathNameByHandleW(image.value, resolved.data(), static_cast<DWORD>(resolved.size()), FILE_NAME_NORMALIZED);
	if (size == 0 || size >= resolved.size()
	    || QString::fromWCharArray(resolved.data(), size).compare(QStringLiteral("\\\\?\\") + expected, Qt::CaseInsensitive) != 0
	    || !isExpectedImage(process.value, expected)) return {};
	auto server = std::make_unique<TrustedServer>(TrustedServer {std::move(process), std::move(image), pid, session});
	if (!server->stillOn(socket)) return {};
	return server;
}

bool send(QLocalSocket& socket, const QByteArray& line) {
	QElapsedTimer timer;
	timer.start();
	if (socket.write(line) != line.size()) return false;
	while (socket.bytesToWrite() > 0) {
		const auto remaining = 450 - timer.elapsed();
		if (remaining <= 0 || !socket.waitForBytesWritten(static_cast<int>(remaining))) return false;
	}
	return socket.state() == QLocalSocket::ConnectedState;
}

QByteArray receive(QLocalSocket& socket, int timeout) {
	QElapsedTimer timer;
	timer.start();
	while (!socket.canReadLine()) {
		const auto left = timeout - timer.elapsed();
		if (left <= 0 || !socket.waitForReadyRead(static_cast<int>(left))) break;
	}
	return socket.canReadLine() ? socket.readLine(128) : QByteArray();
}

QByteArray wireHandle(const Handle& handle) {
	return QByteArray::number(static_cast<qulonglong>(reinterpret_cast<quintptr>(handle.value)), 16);
}

} // namespace

Monitor selectedMonitor(QuickshellScreenInfo* requested) {
	if (requested == nullptr || !QGuiApplication::screens().contains(requested->screen)) return {};
	auto* screen = requested->screen;
	auto* native = screen->nativeInterface<QNativeInterface::QWindowsScreen>();
	auto* handle = native == nullptr ? nullptr : native->handle();
	auto device = monitorDevice(handle);
	if (device.isEmpty()) return {};
	auto lifetime = std::make_shared<ScreenLifetime>();
	const auto weak = std::weak_ptr<ScreenLifetime>(lifetime);
	const auto retire = [weak]() { if (const auto current = weak.lock()) current->removed.store(true); };
	auto* application = qGuiApp;
	lifetime->removal = QObject::connect(application, &QGuiApplication::screenRemoved, application,
	                                    [screen, retire](QScreen* removed) { if (screen == removed) retire(); });
	lifetime->destruction = QObject::connect(screen, &QObject::destroyed, application, retire);
	return {reinterpret_cast<quintptr>(handle), device, GetTickCount64(), std::move(lifetime)};
}

bool ordinaryStillCurrent(const Monitor& monitor, const OpenOptions& options) {
	return !options.cancelled.load() && sameMonitor(monitor) && GetTickCount64() - monitor.clickTick < 2500
	    && reinterpret_cast<quintptr>(GetForegroundWindow()) == options.foreground;
}

bool candidate(const QPair<QString, QString>& source) {
	const auto& path = source.first;
	return path.endsWith(QStringLiteral(".exe"), Qt::CaseInsensitive)
	    || (path.endsWith(QStringLiteral(".lnk"), Qt::CaseInsensitive) && !source.second.isEmpty());
}

QString launch(const QString& entryId, const QPair<QString, QString>& source, const Monitor& monitor, const OpenOptions* open) {
	const auto current = [&] { return sameMonitor(monitor) && (!open || (!open->cancelled.load()
	    && reinterpret_cast<quintptr>(GetForegroundWindow()) == open->foreground)); };
	// Unknown primary uses the desktop entry directly, even without a WM pipe.
	if (open && open->mode == "default") {
		if (open->closed == "open" && open->multi == "open" && open->single == "open") return QStringLiteral("ordinary");
		auto registeredImage = source.second.isEmpty() ? source.first : source.second;
		const auto registered = capabilityFor(registeredImage.replace('/', '\\'));
		if (registered == Capability::Unknown) return QStringLiteral("ordinary");
		// A known adapter can choose ordinary for just one state. Prove the
		// direct entry and census before requiring any placement infrastructure.
		const auto& running = registered == Capability::SingleInstance ? open->single : open->multi;
		if (open->closed == "open" && running == "open") return QStringLiteral("ordinary");
		if (open->closed == "open" || running == "open") {
			const auto app = resolveDirect(source);
			const auto capability = capabilityFor(app.image);
			if (app.image.isEmpty() || capability == Capability::Unknown) return QStringLiteral("ordinary");
			std::vector<Handle> live;
			if (!inventory(app.image, live)) return QStringLiteral("unsupported");
			if (launcherOpen::decide(capability, !live.empty(), open->mode,
			                         open->closed, open->multi, open->single) == Action::Ordinary) return QStringLiteral("ordinary");
		}
	}
	if (unelevated::shellIsElevated()) return QStringLiteral("unsupported");
	// Do not inherit unrelated job policy, including a second kill-on-close owner.
	BOOL inJob = FALSE;
	if (!IsProcessInJob(GetCurrentProcess(), nullptr, &inJob) || inJob) return QStringLiteral("unsupported");
	const auto pipe = requestPipe();
	if (pipe.isEmpty() || !sameMonitor(monitor)) return QStringLiteral("unavailable");
	const auto monitorId = QByteArray::number(static_cast<qulonglong>(monitor.handle), 16);
	const auto click = QByteArray::number(static_cast<qulonglong>(monitor.clickTick));
	const auto device = monitor.device.toUtf8().toHex();
	QLocalSocket handoff;
	if (!openRequest(handoff, pipe)) return QStringLiteral("unavailable");
	const auto server = trustedServer(handoff);
	if (!server || !sameMonitor(monitor)) return QStringLiteral("unavailable");
	CreationFence creation;
	if (!creation.arm()) return QStringLiteral("failed");
	const auto prefix = open ? QByteArray("aether-open-v2 ") + QByteArray::number(static_cast<qulonglong>(open->foreground), 16) + ' '
	                         : QByteArray("aether-launch-v4 ");
	if (!current() || !send(handoff, prefix + monitorId + ' ' + click + ' ' + device + ' '
	                   + wireHandle(creation.job) + ' ' + wireHandle(creation.done) + '\n')) {
		return QStringLiteral("unavailable");
	}
	const auto observed = receive(handoff, 900);
	if (observed != "observed\n") return observed == "changed\n" ? QStringLiteral("changed") : QStringLiteral("unavailable");

	QElapsedTimer preparation;
	preparation.start();
	const auto app = resolveDirect(source);
	if (app.image.isEmpty()) return open && open->mode == "default" ? QStringLiteral("ordinary") : QStringLiteral("unsupported");
	Action action = Action::NewHere;
	if (open) {
		std::vector<Handle> instances;
		if (!inventory(app.image, instances)) return QStringLiteral("unsupported");
		action = launcherOpen::decide(capabilityFor(app.image), !instances.empty(), open->mode,
		                             open->closed, open->multi, open->single);
		if (!current() || !server->stillOn(handoff) || preparation.elapsed() >= 1750
		    || WindowsDesktopEntryBackend::temporaryLaunchSourceForId(entryId) != source) return QStringLiteral("changed");
		if (action == Action::Refuse) return QStringLiteral("unsupported");
		if (action == Action::Ordinary) return QStringLiteral("ordinary");
		if (action == Action::Visit || action == Action::FocusOnlyHere || action == Action::Bring) {
			if (instances.empty() || (action != Action::Visit && instances.size() != 1)) return QStringLiteral("unsupported");
			const auto verb = action == Action::Visit ? QByteArray("visit ") : action == Action::Bring ? QByteArray("bring ") : QByteArray("local ");
			if (!send(handoff, verb + wireHandle(instances.front()) + '\n')) return QStringLiteral("unconfirmed");
			const auto ready = receive(handoff, 900);
			if (ready != "commit\n") return ready == "changed\n" ? QStringLiteral("changed") : QStringLiteral("unsupported");
			if (!current() || !server->stillOn(handoff) || preparation.elapsed() >= 1750
			    || WindowsDesktopEntryBackend::temporaryLaunchSourceForId(entryId) != source) return QStringLiteral("changed");
			if (action != Action::Visit) {
				std::vector<Handle> now;
				if (!inventory(app.image, now) || now.size() != 1
				    || GetProcessId(now.front().value) != GetProcessId(instances.front().value)
				    || !current() || preparation.elapsed() >= 1750) return QStringLiteral("changed");
			}
			if (!send(handoff, "release\n")) return QStringLiteral("unconfirmed");
			const auto result = receive(handoff, 2500);
			if (result == "visited\n") return QStringLiteral("visited");
			if (result == "unsupported\n") return QStringLiteral("unsupported");
			if (result == "changed\n") return QStringLiteral("changed");
			return QStringLiteral("unconfirmed");
		}
	} else if (!noExistingInstance(app.image)) return QStringLiteral("already-running");
	// CreateProcess needs a quoted argv[0] for paths with spaces. No caller-supplied arguments or shell text.
	const auto image = app.image.toStdWString();
	const auto directory = app.directory.toStdWString();
	auto argv0 = unelevated::quoteArgument(app.image).toStdWString();
	// Even on a cold explicit Here request, Notepad++ must not hand off to
	// a concurrently starting instance between the census and native entry.
	if (action == Action::DuplicateHere || (open && action == Action::NewHere
	    && capabilityFor(app.image) == Capability::IndependentWindow)) argv0 += L" -multiInst -nosession";
	if (!current() || WindowsDesktopEntryBackend::temporaryLaunchSourceForId(entryId) != source
	    || !server->stillOn(handoff) || preparation.elapsed() >= 1750) return QStringLiteral("changed");

	PROCESS_INFORMATION started {};
	if (!creation.create(image.c_str(), argv0.data(), directory.c_str(), started)) {
		return QStringLiteral("failed");
	}
	auto child = PreparedChild(started);
	if (!isExpectedImage(child.process.value, app.image) || !sameMonitor(monitor)
	    || !server->stillOn(handoff) || preparation.elapsed() >= 1750) return QStringLiteral("changed");
	if (!send(handoff, "prepared " + wireHandle(child.process) + ' ' + wireHandle(child.thread) + '\n'))
		return QStringLiteral("unavailable");
	const auto left = 1750 - preparation.elapsed();
	const auto commit = left > 0 ? receive(handoff, static_cast<int>(left)) : QByteArray();
	if (commit != "commit\n") return commit == "changed\n" ? QStringLiteral("changed") : QStringLiteral("unavailable");
	if (WindowsDesktopEntryBackend::temporaryLaunchSourceForId(entryId) != source || !server->stillOn(handoff)
	    || !sameMonitor(monitor) || preparation.elapsed() >= 1750) return QStringLiteral("changed");
	if (!current()) return QStringLiteral("changed");
	if (open && action == Action::NewHere) {
		std::vector<Handle> others;
		if (!inventory(app.image, others, started.dwProcessId) || !others.empty() || !current()
		    || preparation.elapsed() >= 1750) return QStringLiteral("changed");
	}
	// Final consent, not a report of execution. Only the independent WM can disarm and resume
	// its adopted child, even if this pipe or shell disappears as soon as the frame is sent.
	if (!send(handoff, "release\n")) return QStringLiteral("unconfirmed");
	const auto outcome = receive(handoff, 10000);
	if (open && outcome == "changed\n") return QStringLiteral("changed");
	if (open && outcome == "unsupported\n") return QStringLiteral("unsupported");
	return outcome == "launched\n" ? QStringLiteral("launched") : QStringLiteral("unconfirmed");
}

} // namespace qs::windows::sys::temporaryAppLaunch
