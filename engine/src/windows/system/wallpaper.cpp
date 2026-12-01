#include "wallpaper.hpp"

#include <atomic>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include <qbuffer.h>
#include <qcolor.h>
#include <qcoreapplication.h>
#include <qcryptographichash.h>
#include <qdir.h>
#include <qfileinfo.h>
#include <qhash.h>
#include <qimage.h>
#include <qimagereader.h>
#include <qloggingcategory.h>
#include <qmetaobject.h>
#include <qpointer.h>
#include <qsavefile.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <qvariant.h>

#include <qt_windows.h>

#include <objbase.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <winstring.h>
#include <wrl/client.h>

#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Storage.h>
#include <winrt/Windows.System.UserProfile.h>

#include "../services/message_window.hpp"
#include "../util.hpp"
#include "../virtual_desktops.hpp"

using Microsoft::WRL::ComPtr;

namespace qs::windows::sys {

namespace {
Q_LOGGING_CATEGORY(logWallpaper, "quickshell.windows.wallpaper", QtWarningMsg);

std::atomic<bool> gShuttingDown = false;

const wchar_t* const kPersonalizeKey =
    L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const wchar_t* const kDwmKey = L"Software\\Microsoft\\Windows\\DWM";
const wchar_t* const kContentDeliveryKey =
    L"Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager";
const wchar_t* const kLockScreenKey = L"Software\\Microsoft\\Windows\\CurrentVersion\\Lock Screen";
const wchar_t* const kVirtualDesktopsKey =
    L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops\\Desktops\\";

const CLSID CLSID_IMMERSIVE_SHELL =
    {0xc2f03a33, 0x21f5, 0x47fa, {0xb4, 0xbb, 0x15, 0x63, 0x62, 0xa2, 0xf2, 0x39}};
const GUID SID_VIRTUAL_DESKTOP_MANAGER_INTERNAL =
    {0xc5e0cdca, 0x7b6e, 0x41b2, {0x9f, 0xc4, 0xd9, 0x39, 0x75, 0xcc, 0x46, 0x7b}};

MIDL_INTERFACE("3F07F4BE-B107-441A-AF0F-39D82529072C")
ShellVirtualDesktop: public IUnknown {};

MIDL_INTERFACE("53F5CA0B-158F-4124-900C-057158060B27")
ShellVirtualDesktopManager: public IUnknown {
public:
	virtual HRESULT STDMETHODCALLTYPE GetCount(UINT* count) = 0;
	virtual HRESULT STDMETHODCALLTYPE
	MoveViewToDesktop(IUnknown* view, ShellVirtualDesktop* desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE CanViewMoveDesktops(IUnknown* view, BOOL* canMove) = 0;
	virtual HRESULT STDMETHODCALLTYPE GetCurrentDesktop(ShellVirtualDesktop** desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE GetDesktops(IObjectArray** desktops) = 0;
	virtual HRESULT STDMETHODCALLTYPE
	GetAdjacentDesktop(ShellVirtualDesktop* from, int direction, ShellVirtualDesktop** desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE SwitchDesktop(ShellVirtualDesktop* desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE
	SwitchDesktopAndMoveForegroundView(ShellVirtualDesktop* desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE CreateDesktop(ShellVirtualDesktop** desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE MoveDesktop(ShellVirtualDesktop* desktop, int index) = 0;
	virtual HRESULT STDMETHODCALLTYPE
	RemoveDesktop(ShellVirtualDesktop* desktop, ShellVirtualDesktop* fallback) = 0;
	virtual HRESULT STDMETHODCALLTYPE FindDesktop(const GUID* id, ShellVirtualDesktop** desktop) = 0;
	virtual HRESULT STDMETHODCALLTYPE GetDesktopSwitchIncludeExcludeViews(
	    ShellVirtualDesktop* desktop,
	    IObjectArray** include,
	    IObjectArray** exclude
	) = 0;
	virtual HRESULT STDMETHODCALLTYPE SetDesktopName(ShellVirtualDesktop* desktop, HSTRING name) = 0;
	virtual HRESULT STDMETHODCALLTYPE
	SetDesktopWallpaper(ShellVirtualDesktop* desktop, HSTRING path) = 0;
};

struct BackgroundWallpaper {
	SRWLOCK lock = SRWLOCK_INIT;
	std::wstring pending;
	bool running = false;
};

BackgroundWallpaper& backgroundWallpaper() {
	static auto* state = new BackgroundWallpaper(); // NOLINT
	return *state;
}

QHash<QString, QString>& appliedDesktopWallpapers() {
	static auto* applied = new QHash<QString, QString>(); // NOLINT
	return *applied;
}

void broadcastSettingChange(const wchar_t* setting) {
	std::thread([setting] {
		DWORD_PTR result = 0;
		SendMessageTimeoutW(
		    HWND_BROADCAST,
		    WM_SETTINGCHANGE,
		    0,
		    reinterpret_cast<LPARAM>(setting),
		    SMTO_ABORTIFHUNG,
		    2000,
		    &result
		);
	}).detach();
}

bool readDword(HKEY root, const wchar_t* subkey, const wchar_t* name, DWORD& out) {
	HKEY key = nullptr;
	if (RegOpenKeyExW(root, subkey, 0, KEY_READ, &key) != ERROR_SUCCESS) return false;
	DWORD value = 0;
	DWORD size = sizeof(value);
	DWORD type = 0;
	auto ok = RegQueryValueExW(key, name, nullptr, &type, reinterpret_cast<BYTE*>(&value), &size);
	RegCloseKey(key);
	if (ok != ERROR_SUCCESS || type != REG_DWORD) return false;
	out = value;
	return true;
}

enum class LockFlag {
	Off,
	On,
	Missing,
	Unreadable,
};

LockFlag readLockFlag(const wchar_t* subkey, const wchar_t* name) {
	DWORD value = 0;
	DWORD size = sizeof(value);
	const auto status = RegGetValueW(
	    HKEY_CURRENT_USER, subkey, name, RRF_RT_REG_DWORD, nullptr, &value, &size
	);
	if (status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND) return LockFlag::Missing;
	if (status != ERROR_SUCCESS || size != sizeof(value) || value > 1) return LockFlag::Unreadable;
	return value == 0 ? LockFlag::Off : LockFlag::On;
}

bool writeDword(HKEY root, const wchar_t* subkey, const wchar_t* name, DWORD value) {
	HKEY key = nullptr;
	if (RegCreateKeyExW(root, subkey, 0, nullptr, 0, KEY_SET_VALUE, nullptr, &key, nullptr)
	    != ERROR_SUCCESS)
	{
		return false;
	}

	auto ok =
	    RegSetValueExW(key, name, 0, REG_DWORD, reinterpret_cast<const BYTE*>(&value), sizeof(value));

	RegCloseKey(key);
	return ok == ERROR_SUCCESS;
}

bool writeString(HKEY root, const wchar_t* subkey, const wchar_t* name, const wchar_t* value) {
	HKEY key = nullptr;
	if (RegCreateKeyExW(root, subkey, 0, nullptr, 0, KEY_SET_VALUE, nullptr, &key, nullptr)
	    != ERROR_SUCCESS)
	{
		return false;
	}

	auto bytes = static_cast<DWORD>((wcslen(value) + 1) * sizeof(wchar_t));
	auto ok = RegSetValueExW(key, name, 0, REG_SZ, reinterpret_cast<const BYTE*>(value), bytes);

	RegCloseKey(key);
	return ok == ERROR_SUCCESS;
}

QString readString(HKEY root, const wchar_t* subkey, const wchar_t* name) {
	HKEY key = nullptr;
	if (RegOpenKeyExW(root, subkey, 0, KEY_READ, &key) != ERROR_SUCCESS) return {};

	wchar_t buffer[MAX_PATH * 2] = {};
	DWORD size = sizeof(buffer) - sizeof(wchar_t);
	DWORD type = 0;
	auto ok = RegQueryValueExW(key, name, nullptr, &type, reinterpret_cast<BYTE*>(buffer), &size);
	RegCloseKey(key);
	if (ok != ERROR_SUCCESS || (type != REG_SZ && type != REG_EXPAND_SZ)) return {};
	return QString::fromWCharArray(buffer);
}

bool setWallpaperWithoutAnimation(const std::wstring& path) {
	writeString(HKEY_CURRENT_USER, L"Control Panel\\Desktop", L"WallpaperStyle", L"10");
	writeString(HKEY_CURRENT_USER, L"Control Panel\\Desktop", L"TileWallpaper", L"0");

	auto ok = systemParametersNoWait(
	    SPI_SETDESKWALLPAPER,
	    0,
	    const_cast<wchar_t*>(path.c_str()),
	    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
	);

	if (!ok) {
		qCWarning(logWallpaper) << "SystemParametersInfo(SPI_SETDESKWALLPAPER) failed:"
		                        << GetLastError();
	}

	return ok != FALSE;
}

bool parseHexColor(const QString& hex, QColor& out) {
	auto trimmed = hex.startsWith(u'#') ? hex.mid(1) : hex;
	if (trimmed.length() != 6) return false;

	bool ok = false;
	auto value = trimmed.toUInt(&ok, 16);
	if (!ok) return false;

	out = QColor(
	    static_cast<int>((value >> 16) & 0xFF),
	    static_cast<int>((value >> 8) & 0xFF),
	    static_cast<int>(value & 0xFF)
	);

	return true;
}

void openUri(const wchar_t* uri) {
	auto result = reinterpret_cast<INT_PTR>( // NOLINT
	    ShellExecuteW(nullptr, L"open", uri, nullptr, nullptr, SW_SHOWNORMAL)
	);

	if (result <= 32) {
		qCWarning(logWallpaper) << "Could not open" << QString::fromWCharArray(uri) << ":" << result;
	}
}

struct LockScreenResult {
	bool ok = false;
	bool modeRejected = false;
	QString errorMessage;
};

LockScreenResult setLockScreenImageWorker(const QString& path) {
	if (Wallpaper::lockScreenMode() != QStringLiteral("picture")) {
		return {false, true, QStringLiteral("Windows lock-screen Picture mode could not be confirmed.")};
	}
	auto apartment = true;
	try {
		winrt::init_apartment(winrt::apartment_type::multi_threaded);
	} catch (...) {
		apartment = false;
	}

	LockScreenResult result;
	try {
		using namespace winrt::Windows::Storage;
		using namespace winrt::Windows::System::UserProfile;

		auto file = StorageFile::GetFileFromPathAsync(winrt::hstring(path.toStdWString())).get();
		// The mode can change while the image is cached or StorageFile is opened.
		if (Wallpaper::lockScreenMode() != QStringLiteral("picture")) {
			result = {false, true, QStringLiteral("Windows lock-screen Picture mode could not be confirmed.")};
		} else if (!gShuttingDown.load()) {
			LockScreen::SetImageFileAsync(file).get();
			result.ok = true;
		}
	} catch (const winrt::hresult_error& e) {
		result.errorMessage = QString::fromWCharArray(e.message().c_str());
	} catch (...) {
		result.errorMessage = QStringLiteral("unknown error");
	}

	if (apartment) winrt::uninit_apartment();
	return result;
}

// Windows must be able to reopen the picture without the shell, the original volume, or any live renderer.
// Content-addressed names prevent Explorer from treating a newly rendered image as an unchanged path.
QString cacheWindowsStill(const QString& path) {
	const QFileInfo source(path);
	if (!source.isAbsolute() || !source.isFile() || source.size() > 128 * 1024 * 1024) return {};
	QImageReader reader(source.absoluteFilePath());
	reader.setAutoTransform(true);
	auto size = reader.size();
	if (!size.isValid() || qint64(size.width()) * size.height() > 80'000'000) return {};
	if (size.width() > 3840 || size.height() > 3840) {
		size.scale(3840, 3840, Qt::KeepAspectRatio);
		reader.setScaledSize(size);
	}
	const auto image = reader.read();
	if (image.isNull()) return {};
	QByteArray pixels;
	QBuffer buffer(&pixels);
	if (!buffer.open(QIODevice::WriteOnly) || !image.save(&buffer, "JPEG", 95)) return {};
	const auto local = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
	if (local.isEmpty()) return {};
	const auto directory = local + QStringLiteral("/AetherShell/windows-backgrounds");
	if (!QDir().mkpath(directory)) return {};
	const auto name = QString::fromLatin1(QCryptographicHash::hash(pixels, QCryptographicHash::Sha256).toHex());
	const auto target = directory + '/' + name + QStringLiteral(".jpg");
	if (!QFileInfo::exists(target)) {
		QSaveFile file(target);
		if (!file.open(QIODevice::WriteOnly) || file.write(pixels) != pixels.size() || !file.commit()) return {};
	}
	return QDir::toNativeSeparators(target);
}

QString applyWindowsLockStill(const QString& path) {
	const auto modeError = QStringLiteral("Confirm Picture mode in Windows lock-screen settings to use an Aether still.");
	if (Wallpaper::lockScreenMode() != QStringLiteral("picture")) return modeError;
	const auto still = cacheWindowsStill(path);
	if (still.isEmpty()) return QStringLiteral("Choose a readable still image for the Windows lock screen.");
	const auto result = setLockScreenImageWorker(still);
	if (result.modeRejected) return modeError;
	if (!result.ok) {
		qCWarning(logWallpaper) << "Lock screen sync failed:" << result.errorMessage;
		return QStringLiteral("Windows refused the lock screen picture.");
	}
	return {};
}

QString applyWindowsMonitorStills(const QString& fallback, const QVariantMap& displays) {
	// Do not count AetherWM workspaces: they aren't native Windows virtual desktops.
	if (windowsBuild() >= 22000) {
		ComPtr<IServiceProvider> shell;
		ComPtr<ShellVirtualDesktopManager> manager;
		UINT count = 0;
		if (FAILED(CoCreateInstance(CLSID_IMMERSIVE_SHELL, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&shell)))
		    || !shell || FAILED(shell->QueryService(SID_VIRTUAL_DESKTOP_MANAGER_INTERNAL, IID_PPV_ARGS(&manager)))
		    || !manager || FAILED(manager->GetCount(&count)) || count != 1)
		{
			return QStringLiteral("Per-display pictures require one Windows virtual desktop.");
		}
	}
	ComPtr<IDesktopWallpaper> wallpaper;
	UINT count = 0;
	if (FAILED(CoCreateInstance(CLSID_DesktopWallpaper, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&wallpaper)))
	    || !wallpaper || FAILED(wallpaper->GetMonitorDevicePathCount(&count)))
	{
		return QStringLiteral("Windows desktop backgrounds are unavailable.");
	}
	QHash<QString, QString> cached;
	QHash<QString, QString> overrides;
	for (auto i = displays.cbegin(); i != displays.cend(); ++i) {
		if (!i.value().toString().isEmpty()) overrides.insert(i.key().toCaseFolded(), i.value().toString());
	}
	std::vector<std::pair<std::wstring, std::wstring>> assignments;
	for (UINT i = 0; i < count; ++i) {
		LPWSTR id = nullptr;
		if (FAILED(wallpaper->GetMonitorDevicePathAt(i, &id)) || !id) {
			return QStringLiteral("Windows could not identify all displays.");
		}
		RECT rect {};
		const auto hr = wallpaper->GetMonitorRECT(id, &rect);
		const auto monitor = QString::fromWCharArray(id);
		CoTaskMemFree(id);
		if (FAILED(hr)) return QStringLiteral("Windows could not read the display layout.");
		if (hr != S_OK || IsRectEmpty(&rect)) continue;  // detached display
		const auto source = overrides.value(monitor.toCaseFolded(), fallback);
		if (!cached.contains(source)) cached.insert(source, cacheWindowsStill(source));
		const auto still = cached.value(source);
		if (still.isEmpty()) return QStringLiteral("Choose a readable still image for each display with a live wallpaper.");
		assignments.emplace_back(monitor.toStdWString(), still.toStdWString());
	}
	if (assignments.empty()) return QStringLiteral("Windows found no attached displays for desktop backgrounds.");
	bool allApplied = true;
	for (const auto& [id, path]: assignments) {
		const auto matches = [&] {
			LPWSTR current = nullptr;
			const auto hr = wallpaper->GetWallpaper(id.c_str(), &current);
			const auto same = SUCCEEDED(hr) && current && _wcsicmp(current, path.c_str()) == 0;
			CoTaskMemFree(current);
			return same;
		};
		if (!matches() && (FAILED(wallpaper->SetWallpaper(id.c_str(), path.c_str())) || !matches())) {
			allApplied = false;
		}
	}
	return allApplied ? QString() : QStringLiteral("Windows refused one or more display pictures.");
}

} // namespace

QString Wallpaper::currentWallpaper() {
	ComPtr<IDesktopWallpaper> wallpaper;
	auto hr =
	    CoCreateInstance(CLSID_DesktopWallpaper, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&wallpaper));

	if (SUCCEEDED(hr) && wallpaper) {
		LPWSTR path = nullptr;
		hr = wallpaper->GetWallpaper(nullptr, &path);
		if (SUCCEEDED(hr) && path != nullptr) {
			auto result = QString::fromWCharArray(path);
			CoTaskMemFree(path);
			if (!result.isEmpty()) return result;
		}

		UINT count = 0;
		if (SUCCEEDED(wallpaper->GetMonitorDevicePathCount(&count))) {
			for (UINT i = 0; i < count; i++) {
				LPWSTR monitorId = nullptr;
				if (FAILED(wallpaper->GetMonitorDevicePathAt(i, &monitorId)) || monitorId == nullptr) continue;

				LPWSTR monitorPath = nullptr;
				auto ok = SUCCEEDED(wallpaper->GetWallpaper(monitorId, &monitorPath)) && monitorPath != nullptr;
				CoTaskMemFree(monitorId);
				if (!ok) continue;

				auto result = QString::fromWCharArray(monitorPath);
				CoTaskMemFree(monitorPath);
				if (!result.isEmpty() && QFileInfo::exists(result)) return result;
			}
		}
	} else {
		qCDebug(logWallpaper) << "IDesktopWallpaper unavailable for read:" << Qt::hex << hr;
	}

	wchar_t buf[MAX_PATH] = {};
	if (SystemParametersInfoW(SPI_GETDESKWALLPAPER, MAX_PATH, buf, 0)) {
		return QString::fromWCharArray(buf);
	}

	return {};
}

bool Wallpaper::setWallpaper(const QString& path, bool animate) {
	if (path.isEmpty()) return false;

	auto wpath = QDir::toNativeSeparators(QFileInfo(path).absoluteFilePath()).toStdWString();
	appliedDesktopWallpapers().clear();

	auto& background = backgroundWallpaper();
	AcquireSRWLockExclusive(&background.lock);
	background.pending = background.running ? wpath : std::wstring();
	ReleaseSRWLockExclusive(&background.lock);

	if (!animate && setWallpaperWithoutAnimation(wpath)) return true;

	ComPtr<IDesktopWallpaper> wallpaper;
	auto hr =
	    CoCreateInstance(CLSID_DesktopWallpaper, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&wallpaper));

	if (FAILED(hr) || !wallpaper) {
		qCWarning(logWallpaper) << "IDesktopWallpaper unavailable:" << Qt::hex << hr;
		return false;
	}

	wallpaper->SetPosition(DWPOS_FILL);

	bool anyOk = false;

	UINT count = 0;
	if (SUCCEEDED(wallpaper->GetMonitorDevicePathCount(&count)) && count > 0) {
		for (UINT i = 0; i < count; i++) {
			LPWSTR monitorId = nullptr;
			if (FAILED(wallpaper->GetMonitorDevicePathAt(i, &monitorId)) || monitorId == nullptr) {
				continue;
			}

			auto setHr = wallpaper->SetWallpaper(monitorId, wpath.c_str());
			if (SUCCEEDED(setHr)) {
				anyOk = true;
			} else {
				qCWarning(logWallpaper) << "SetWallpaper failed for monitor" << i << ":" << Qt::hex
				                        << setHr;
			}

			CoTaskMemFree(monitorId);
		}
	}

	if (!anyOk) {
		auto setHr = wallpaper->SetWallpaper(nullptr, wpath.c_str());
		anyOk = SUCCEEDED(setHr);
		if (!anyOk) qCWarning(logWallpaper) << "SetWallpaper(all monitors) failed:" << Qt::hex << setHr;
	}

	return anyOk;
}

void Wallpaper::setWallpaperInBackground(const QString& path) {
	if (path.isEmpty()) return;

	auto wpath = QDir::toNativeSeparators(QFileInfo(path).absoluteFilePath()).toStdWString();
	auto& state = backgroundWallpaper();

	AcquireSRWLockExclusive(&state.lock);
	state.pending = std::move(wpath);
	auto start = !state.running;
	state.running = true;
	ReleaseSRWLockExclusive(&state.lock);

	if (!start) return;

	std::thread([&state]() {
		while (true) {
			AcquireSRWLockExclusive(&state.lock);
			if (state.pending.empty() || gShuttingDown.load()) {
				state.running = false;
				ReleaseSRWLockExclusive(&state.lock);
				return;
			}

			auto next = std::exchange(state.pending, std::wstring());
			ReleaseSRWLockExclusive(&state.lock);

			setWallpaperWithoutAnimation(next);
		}
	}).detach();
}

bool Wallpaper::setDesktopWallpapers(const QVariantMap& paths, const QString& fallback) {
	if (windowsBuild() < 22000) return false;

	ComPtr<IServiceProvider> shell;
	auto hr = CoCreateInstance(CLSID_IMMERSIVE_SHELL, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&shell));

	if (FAILED(hr) || !shell) {
		qCInfo(logWallpaper) << "Immersive shell unavailable for per desktop wallpapers:" << Qt::hex
		                     << hr;
		return false;
	}

	ComPtr<ShellVirtualDesktopManager> manager;
	hr = shell->QueryService(SID_VIRTUAL_DESKTOP_MANAGER_INTERNAL, IID_PPV_ARGS(&manager));

	if (FAILED(hr) || !manager) {
		qCInfo(logWallpaper) << "Per desktop wallpapers aren't available on Windows build"
		                     << windowsBuild() << ":" << Qt::hex << hr;
		return false;
	}

	static const GUID null {};
	const auto desktopList = VirtualDesktops::instance()->desktops();
	auto attempts = 0;
	auto applied = 0;

	for (const auto& desktop: desktopList) {
		if (IsEqualGUID(desktop.id, null)) continue;

		auto id = VirtualDesktops::guidToString(desktop.id);
		auto target = paths.value(id).toString();
		if (target.isEmpty()) target = fallback;
		if (target.isEmpty()) continue;

		auto native = QDir::toNativeSeparators(QFileInfo(target).absoluteFilePath());
		auto key = (QString::fromWCharArray(kVirtualDesktopsKey) + id).toStdWString();
		auto current = readString(HKEY_CURRENT_USER, key.c_str(), L"Wallpaper");

		if (current.isEmpty()) current = appliedDesktopWallpapers().value(id);
		if (current.compare(native, Qt::CaseInsensitive) == 0) continue;

		ComPtr<ShellVirtualDesktop> shellDesktop;
		hr = manager->FindDesktop(&desktop.id, &shellDesktop);
		if (FAILED(hr) || !shellDesktop) {
			qCWarning(logWallpaper) << "FindDesktop failed for" << id << ":" << Qt::hex << hr;
			continue;
		}

		auto value = winrt::hstring(native.toStdWString());
		auto* rawValue = static_cast<HSTRING>(winrt::get_abi(value));
		attempts++;
		hr = manager->SetDesktopWallpaper(shellDesktop.Get(), rawValue);
		if (FAILED(hr)) {
			qCWarning(logWallpaper) << "SetDesktopWallpaper failed for" << id << ":" << Qt::hex << hr;
			continue;
		}

		applied++;
		appliedDesktopWallpapers().insert(id, native);
	}

	return attempts == 0 || applied > 0;
}

void Wallpaper::trackDesktops() {
	if (this->mTrackingDesktops) return;
	this->mTrackingDesktops = true;

	auto* virtualDesktops = VirtualDesktops::instance();
	QObject::connect(
	    virtualDesktops,
	    &VirtualDesktops::currentChanged,
	    this,
	    &Wallpaper::currentDesktopChanged
	);
	QObject::connect(
	    virtualDesktops,
	    &VirtualDesktops::desktopsChanged,
	    this,
	    &Wallpaper::desktopsChanged
	);
}

QString Wallpaper::currentDesktop() {
	this->trackDesktops();

	static const GUID null {};
	auto* virtualDesktops = VirtualDesktops::instance();
	auto index = virtualDesktops->currentIndex();
	if (index < 0 || index >= virtualDesktops->count()) return {};

	const auto& id = virtualDesktops->desktops().at(index).id;
	return IsEqualGUID(id, null) ? QString() : VirtualDesktops::guidToString(id);
}

QVariantList Wallpaper::desktops() {
	this->trackDesktops();

	static const GUID null {};
	QVariantList list;
	for (const auto& desktop: VirtualDesktops::instance()->desktops()) {
		auto id = IsEqualGUID(desktop.id, null) ? QString() : VirtualDesktops::guidToString(desktop.id);
		list.append(QVariantMap {{"id", id}, {"name", desktop.name}});
	}

	return list;
}

bool Wallpaper::isDarkMode() {
	DWORD value = 1;
	if (!readDword(HKEY_CURRENT_USER, kPersonalizeKey, L"AppsUseLightTheme", value)) return false;
	return value == 0;
}

void Wallpaper::setDarkMode(bool dark) {
	DWORD value = dark ? 0 : 1;
	auto ok1 = writeDword(HKEY_CURRENT_USER, kPersonalizeKey, L"AppsUseLightTheme", value);
	auto ok2 = writeDword(HKEY_CURRENT_USER, kPersonalizeKey, L"SystemUsesLightTheme", value);

	if (!ok1 || !ok2) qCWarning(logWallpaper) << "failed writing theme registry values";

	broadcastSettingChange(L"ImmersiveColorSet");
}

bool Wallpaper::setAccentColor(const QString& hex) {
	QColor color;
	if (!parseHexColor(hex, color)) {
		qCWarning(logWallpaper) << "setAccentColor: not a hex color:" << hex;
		return false;
	}

	DWORD accentColor = 0xFF000000u | (static_cast<DWORD>(color.blue()) << 16)
	                   | (static_cast<DWORD>(color.green()) << 8) | static_cast<DWORD>(color.red());

	DWORD colorizationColor = 0xC4000000u | (static_cast<DWORD>(color.red()) << 16)
	                         | (static_cast<DWORD>(color.green()) << 8) | static_cast<DWORD>(color.blue());

	DWORD current = 0;
	auto unchanged = readDword(HKEY_CURRENT_USER, kDwmKey, L"AccentColor", current)
	              && current == accentColor
	              && readDword(HKEY_CURRENT_USER, kDwmKey, L"ColorizationColor", current)
	              && current == colorizationColor
	              && readDword(HKEY_CURRENT_USER, kDwmKey, L"ColorizationAfterglow", current)
	              && current == colorizationColor;
	if (unchanged) return true;

	auto ok1 = writeDword(HKEY_CURRENT_USER, kDwmKey, L"AccentColor", accentColor);
	auto ok2 = writeDword(HKEY_CURRENT_USER, kDwmKey, L"ColorizationColor", colorizationColor);
	auto ok3 = writeDword(HKEY_CURRENT_USER, kDwmKey, L"ColorizationAfterglow", colorizationColor);

	if (!ok1 || !ok2 || !ok3) {
		qCWarning(logWallpaper) << "failed writing accent color registry values";
	}

	broadcastSettingChange(L"ImmersiveColorSet");
	return ok1 && ok2;
}

QString Wallpaper::matugenPath() {
	auto path = QCoreApplication::applicationDirPath() + QStringLiteral("/matugen.exe");
	return QFileInfo::exists(path) ? path : QString();
}

Wallpaper::Wallpaper(QObject* parent): QObject(parent) {
	QObject::connect(qApp, &QCoreApplication::aboutToQuit, []() { gShuttingDown.store(true); });

	this->mSystemDarkMode = Wallpaper::isDarkMode();

	auto* window = qs::windows::services::ServiceMessageWindow::instance();
	window->addHandler(WM_SETTINGCHANGE, [self = QPointer(this)](WPARAM /*wparam*/, LPARAM lparam) {
		if (!self || lparam == 0) return;

		auto name = QString::fromWCharArray(reinterpret_cast<const wchar_t*>(lparam)); // NOLINT
		if (name.compare(QStringLiteral("ImmersiveColorSet"), Qt::CaseInsensitive) == 0) {
			self->refreshSystemDarkMode();
		}
	});
}

void Wallpaper::refreshSystemDarkMode() {
	auto value = Wallpaper::isDarkMode();
	if (value != this->mSystemDarkMode) {
		this->mSystemDarkMode = value;
		emit this->systemDarkModeChanged();
	}
}

void Wallpaper::setLockScreenImage(const QString& path) {
	if (path.isEmpty() || this->mLockScreenAttemptRunning || this->mWindowsBackgroundsRunning) return;
	this->mLockScreenAttemptRunning = true;

	auto absolutePath = QDir::toNativeSeparators(QFileInfo(path).absoluteFilePath());
	auto self = QPointer<Wallpaper>(this);

	std::thread([self, absolutePath]() {
		auto result = setLockScreenImageWorker(absolutePath);

		if (gShuttingDown.load()) return;
		auto* app = QCoreApplication::instance();
		if (app == nullptr) return;

		QMetaObject::invokeMethod(
		    app,
		    [self, result]() {
			    if (self) self->applyLockScreenResult(result.ok, result.errorMessage);
		    },
		    Qt::QueuedConnection
		);
	}).detach();
}

void Wallpaper::applyLockScreenResult(bool ok, const QString& errorMessage) {
	this->mLockScreenAttemptRunning = false;

	if (!ok) {
		qCWarning(logWallpaper) << "setLockScreenImage failed:" << errorMessage;
	}

	if (ok != this->mLockScreenImageSupported) {
		this->mLockScreenImageSupported = ok;
		emit this->lockScreenImageSupportedChanged();
	}

	emit this->lockScreenImageApplied(ok);
}

bool Wallpaper::syncWindowsBackgrounds(const QString& desktop, const QVariantMap& displays, const QString& lock) {
	if (this->mWindowsBackgroundsRunning || this->mLockScreenAttemptRunning || (desktop.isEmpty() && lock.isEmpty())) {
		return false;
	}
	this->mWindowsBackgroundsRunning = true;
	auto self = QPointer<Wallpaper>(this);
	std::thread([self, desktop, displays, lock] {
		QString desktopError;
		QString lockError;
		if (!desktop.isEmpty()) {
			const auto hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
			if (SUCCEEDED(hr)) {
				desktopError = applyWindowsMonitorStills(desktop, displays);
				CoUninitialize();
			} else {
				desktopError = QStringLiteral("Windows desktop backgrounds are unavailable.");
			}
		}
		if (!lock.isEmpty() && !gShuttingDown.load()) {
			lockError = applyWindowsLockStill(lock);
		}
		if (gShuttingDown.load()) return;
		auto* app = QCoreApplication::instance();
		if (!app) return;
		QMetaObject::invokeMethod(app, [self, desktopError, lockError]() {
			if (!self) return;
			self->mWindowsBackgroundsRunning = false;
			emit self->windowsBackgroundsApplied(desktopError, lockError);
		}, Qt::QueuedConnection);
	}).detach();
	return true;
}

QString Wallpaper::lockScreenMode() {
	const auto spotlight = readLockFlag(kContentDeliveryKey, L"RotatingLockScreenEnabled");
	const auto slideshow = readLockFlag(kLockScreenKey, L"SlideshowEnabled");
	// Settings writes both flags as DWORD zero for Picture. Missing is not an explicit Off.
	if (slideshow == LockFlag::Off) {
		if (spotlight == LockFlag::Off) return QStringLiteral("picture");
		if (spotlight == LockFlag::On) return QStringLiteral("spotlight");
	}
	if (spotlight == LockFlag::Off && slideshow == LockFlag::On) return QStringLiteral("slideshow");
	return QStringLiteral("unknown");
}

void Wallpaper::openLockScreenPersonalizationSettings() { openUri(L"ms-settings:lockscreen"); }

} // namespace qs::windows::sys
