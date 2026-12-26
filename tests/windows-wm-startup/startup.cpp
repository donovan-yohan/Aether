#include <cstdio>
#include <cstdlib>

#include <qcoreapplication.h>
#include <qtemporarydir.h>

#include "../../engine/src/windows/wm_startup.hpp"

using qs::windows::startup::earlyWmForShell;

void expect(bool condition, const char* label) {
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", label);
		std::exit(1);
	}
	std::printf("PASS: %s\n", label);
}

void put(const QString& path, const QByteArray& bytes) {
	QFile file(path);
	if (!QDir().mkpath(QFileInfo(path).path()) || !file.open(QIODevice::WriteOnly)
	    || file.write(bytes) != bytes.size() || !file.flush()) std::exit(2);
}

int main(int argc, char** argv) {
	QCoreApplication app(argc, argv);
	QTemporaryDir temp;
	if (!temp.isValid()) return 2;
	const auto package = temp.filePath("App with spaces");
	const auto profile = temp.filePath("User");
	const auto local = profile + "/Local";
	const auto exeDir = package + "/qs";
	const auto entry = profile + "/.config/quickshell/aether/shell.qml";
	const auto fallback = package + "/config/shell.qml";
	const auto other = profile + "/.config/quickshell/other/shell.qml";
	const auto settings = profile + "/.config/caelestia/windows.json";
	const auto wm = local + "/AetherShell/aetherwm/bin";
	put(exeDir + "/qsw.exe", "");
	put(wm + "/aetherwm.exe", "");
	put(wm + "/aetherwmc.exe", "");
	put(entry, "");
	put(fallback, "");
	put(other, "");

	auto save = [&](const QJsonObject& object) { put(settings, QJsonDocument(object).toJson()); };
	auto read = [&] { return earlyWmForShell(package, profile, local, exeDir, entry, {}, {}); };
	const QJsonObject ordinary {{"shellConfig", "aether"}, {"komorebi", wm}, {"hyprlandAlt", false}};
	expect(!read(), "missing settings fall back");
	save(ordinary);
	expect(!read(), "an unmanaged user shell at the default path falls back");
	put(profile + "/.config/quickshell/aether/.aether/base.tsv", "managed");
	put(entry, "// custom root");
	expect(!read(), "user-modified root stays on the ordinary path despite the sync marker");
	put(entry, "");
	const auto plan = read();
	expect(plan && plan->directory == wm && !plan->alt, "uses the exact saved WM and disabled Alt mapping");
	expect(earlyWmForShell(package, profile, local, exeDir, fallback, {}, {}).has_value(), "packaged default entry is eligible");
	expect(!earlyWmForShell(package, profile, local, exeDir, other, {}, {}), "unrelated QML entry falls back");
	expect(!earlyWmForShell(package, profile, local, profile, entry, {}, {}), "standalone Quickshell falls back");
	expect(!earlyWmForShell({}, profile, local, exeDir, entry, {}, {}), "missing package provenance falls back");
	expect(!earlyWmForShell(package, profile, local, exeDir, entry, other, {}), "different HOME keeps ordinary startup");
	expect(!earlyWmForShell(package, profile, local, exeDir, entry, {}, other), "different XDG_CONFIG_HOME keeps ordinary startup");
	save({{"komorebi", wm}});
	const auto defaults = read();
	expect(defaults && defaults->alt, "older complete settings use the existing Alt default");
	save({{"komorebi", wm}, {"hyprlandAlt", true}});
	const auto alt = read();
	expect(alt && alt->alt, "explicit Alt mapping is preserved");
	save({{"komorebi", wm}, {"hyprlandAlt", "false"}});
	expect(!read(), "incorrectly typed mode falls back");
	save({{"shellConfig", "ryoku"}, {"komorebi", wm}});
	expect(!read(), "alternate saved shell falls back");
	save({{"komorebi", ""}});
	expect(!read(), "disabled tiling doesn't start");
	save({{"komorebi", profile + "/other-wm"}});
	expect(!read(), "external WM retains the normal path");
	save({{"komorebi", wm + "/../bin"}});
	expect(!read(), "ambiguous path falls back");
	put(settings, "{\"komorebi\":");
	expect(!read(), "partial write falls back");
	put(settings, QJsonDocument(ordinary).toJson() + QByteArray(1024 * 1024, ' '));
	expect(!read(), "oversized settings fall back even with a valid JSON prefix");
	save(ordinary);
	if (!QFile::remove(wm + "/aetherwmc.exe")) return 2;
	expect(!read(), "incomplete WM installation falls back");

	using qs::windows::startup::Handoff;
	using qs::windows::startup::reconcileWm;
	expect(reconcileWm(false, false, false, false, false, true, true) == Handoff::Wait, "never adopt without authoritative settings");
	expect(reconcileWm(false, false, false, true, true, false, true) == Handoff::Wait, "wait for QML before releasing startup commands");
	expect(reconcileWm(false, false, false, true, true, true, false) == Handoff::Wait, "wait for the exact child readiness receipt");
	expect(reconcileWm(false, false, false, true, true, true, true) == Handoff::Adopt, "adopt matching live WM after both readiness receipts");
	expect(reconcileWm(false, false, false, true, false, true, true) == Handoff::Retire, "changed or disabled settings retire the early child");
	expect(reconcileWm(false, true, false, true, true, true, true) == Handoff::Wait, "a later match cannot undo cancellation");
	expect(reconcileWm(false, false, true, false, false, false, false) == Handoff::Retire, "unclaimed early child expires");
	expect(reconcileWm(true, true, true, true, true, true, true) == Handoff::FallBack, "exact exit authorizes fallback even with a stale ready event");
	using qs::windows::startup::retryWmStart;
	expect(retryWmStart(1, 20, 1) && retryWmStart(1, 20, 2), "a WM that fails on its way up is started again");
	expect(!retryWmStart(1, 20, 3), "a WM that keeps failing is left alone after three starts");
	expect(!retryWmStart(0, 20, 1), "a WM that was stopped stays stopped");
	expect(!retryWmStart(1, 15000, 1), "a WM that ran for a while is not a failed start");
	using qs::windows::startup::waitForProvisionalOwner;
	expect(waitForProvisionalOwner(false, false), "replacement shell waits through old child restoration");
	expect(!waitForProvisionalOwner(false, true), "replacement shell may launch after exact child exit");
	expect(!waitForProvisionalOwner(true, false), "replacement can attach to a surviving accepted WM");
	return 0;
}
