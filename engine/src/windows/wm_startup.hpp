#pragma once

#include <optional>

#include <qbytearray.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qjsondocument.h>
#include <qjsonobject.h>
#include <qstring.h>

namespace qs::windows::startup {

struct WmStartup {
	QString directory;
	bool alt = true;
};

enum class Handoff { Wait, Retire, FallBack, Adopt };

// Cancellation is sticky: a later match cannot reclaim a child on its way out.
// Only the kernel process-exit receipt permits the ordinary fallback.
constexpr Handoff reconcileWm(bool exited, bool retiring, bool expired, bool requested, bool matches, bool shell, bool child) {
	if (exited) return Handoff::FallBack;
	if (retiring) return Handoff::Wait;
	if (expired || (requested && !matches)) return Handoff::Retire;
	return requested && matches && shell && child ? Handoff::Adopt : Handoff::Wait;
}

// A replacement shell waits for restoration by the pinned incumbent, not a
// momentary basename census. Acceptance is the surviving-incumbent case.
constexpr bool waitForProvisionalOwner(bool accepted, bool exited) { return !accepted && !exited; }

// A WM that fails on its way up gets another try. A clean exit is someone stopping it, and one that ran for a while
// is not a failed start: neither comes back by itself.
constexpr int WM_START_ATTEMPTS = 3;
constexpr quint64 WM_START_WINDOW_MS = 15000;
constexpr bool retryWmStart(quint32 exitCode, quint64 ranForMs, int attempts) {
	return exitCode != 0 && ranForMs < WM_START_WINDOW_MS && attempts < WM_START_ATTEMPTS;
}

// Only the bundled AetherWM is eligible for the fast path. Other integrations
// and incomplete or invalid saves continue through the shell's normal loader.
inline std::optional<WmStartup> readWmStartup(const QByteArray& bytes, const QString& installedDirectory) {
	const auto document = QJsonDocument::fromJson(bytes);
	if (!document.isObject() || installedDirectory.isEmpty()) return std::nullopt;
	const auto object = document.object();
	const auto shell = object.value("shellConfig");
	if (!shell.isUndefined() && shell.toString() != "aether") return std::nullopt;
	const auto selected = object.value("komorebi").toString();
	if (selected.isEmpty() || QDir::isRelativePath(selected)) return std::nullopt;
	if (QDir::fromNativeSeparators(selected).compare(installedDirectory, Qt::CaseInsensitive) != 0)
		return std::nullopt;
	const auto alt = object.value("hyprlandAlt");
	if (!alt.isUndefined() && !alt.isBool()) return std::nullopt;
	return WmStartup {.directory = selected, .alt = alt.toBool(true)};
}

inline std::optional<WmStartup> earlyWmForShell(
    const QString& package,
    const QString& profile,
    const QString& localData,
    const QString& executableDir,
    const QString& entryPath,
    const QString& homeOverride,
    const QString& configHomeOverride
) {
	if (package.isEmpty() || profile.isEmpty() || localData.isEmpty()) return std::nullopt;
	const auto executable = QFileInfo(executableDir).canonicalFilePath();
	if (executable.isEmpty() || executable != QFileInfo(package + "/qs").canonicalFilePath()) return std::nullopt;
	const auto entry = QFileInfo(entryPath).canonicalFilePath();
	const auto packaged = QFileInfo(package + "/config/shell.qml").canonicalFilePath();
	const auto userDir = profile + "/.config/quickshell/aether";
	const auto user = QFileInfo(userDir + "/shell.qml").canonicalFilePath();
	if (entry.isEmpty() || (entry != packaged && entry != user)) return std::nullopt;
	if (entry != packaged) {
		if (!QFileInfo(userDir + "/.aether/base.tsv").isFile() || packaged.isEmpty()) return std::nullopt;
		// The sync metadata alone does not mean the user kept the managed root.
		QFile stock(packaged), active(user);
		constexpr qint64 maxRootBytes = 1024 * 1024;
		if (!stock.open(QIODevice::ReadOnly) || !active.open(QIODevice::ReadOnly)) return std::nullopt;
		const auto stockBytes = stock.read(maxRootBytes + 1);
		const auto activeBytes = active.read(maxRootBytes + 1);
		if (stock.error() != QFileDevice::NoError || active.error() != QFileDevice::NoError
		    || stockBytes.size() > maxRootBytes || stockBytes != activeBytes) return std::nullopt;
	}
	// The launcher and QML settings service must resolve the same account and
	// settings root. Otherwise the QML service alone owns startup.
	const auto defaultConfigHome = QDir::fromNativeSeparators(profile) + "/.config";
	const auto samePath = [](const QString& a, const QString& b) {
		return QDir::cleanPath(QDir::fromNativeSeparators(a)).compare(QDir::cleanPath(b), Qt::CaseInsensitive) == 0;
	};
	if ((!homeOverride.isEmpty() && !samePath(homeOverride, QDir::fromNativeSeparators(profile)))
	    || (!configHomeOverride.isEmpty() && !samePath(configHomeOverride, defaultConfigHome))) return std::nullopt;

	QFile file(defaultConfigHome + "/caelestia/windows.json");
	constexpr qint64 maxSettingsBytes = 1024 * 1024;
	if (!file.open(QIODevice::ReadOnly)) return std::nullopt;
	const auto bytes = file.read(maxSettingsBytes + 1);
	if (file.error() != QFileDevice::NoError || bytes.size() > maxSettingsBytes) return std::nullopt;

	const auto installed = QDir::cleanPath(QDir::fromNativeSeparators(localData) + "/AetherShell/aetherwm/bin");
	const auto settings = readWmStartup(bytes, installed);
	if (!settings || !QFileInfo(installed + "/aetherwm.exe").isFile()
	    || !QFileInfo(installed + "/aetherwmc.exe").isFile()) return std::nullopt;
	return settings;
}

} // namespace qs::windows::startup