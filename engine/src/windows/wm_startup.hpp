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
    const QString& settingsPath
) {
	if (package.isEmpty() || profile.isEmpty() || localData.isEmpty()) return std::nullopt;
	const auto executable = QFileInfo(executableDir).canonicalFilePath();
	if (executable.isEmpty() || executable != QFileInfo(package + "/qs").canonicalFilePath()) return std::nullopt;
	const auto entry = QFileInfo(entryPath).canonicalFilePath();
	const auto packaged = QFileInfo(package + "/config/shell.qml").canonicalFilePath();
	const auto user = QFileInfo(profile + "/.config/quickshell/aether/shell.qml").canonicalFilePath();
	if (entry.isEmpty() || (entry != packaged && entry != user)) return std::nullopt;

	QFile file(settingsPath);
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