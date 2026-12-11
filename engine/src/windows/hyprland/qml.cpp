#include "qml.hpp"

#include <qt_windows.h>
#include <qguiapplication.h>
#include <qobject.h>
#include <qscreen.h>
#include <qscreen_platform.h>
#include <qvariant.h>
#include <qproperty.h>

#include "../../core/model.hpp"
#include "../../core/qmlscreen.hpp"
#include "connection.hpp"
#include "monitor.hpp"

namespace qs::hyprland::ipc {

HyprlandIpcQml::HyprlandIpcQml() {
	auto* instance = HyprlandIpc::instance();

	QObject::connect(instance, &HyprlandIpc::rawEvent, this, &HyprlandIpcQml::rawEvent);
	QObject::connect(instance, &HyprlandIpc::appearanceMonitorsChanged,
	                 this, &HyprlandIpcQml::appearanceMonitorsChanged);

	QObject::connect(
	    instance,
	    &HyprlandIpc::focusedMonitorChanged,
	    this,
	    &HyprlandIpcQml::focusedMonitorChanged
	);

	QObject::connect(
	    instance,
	    &HyprlandIpc::focusedWorkspaceChanged,
	    this,
	    &HyprlandIpcQml::focusedWorkspaceChanged
	);

	QObject::connect(
	    instance,
	    &HyprlandIpc::activeToplevelChanged,
	    this,
	    &HyprlandIpcQml::activeToplevelChanged
	);
}

void HyprlandIpcQml::dispatch(const QString& request) {
	HyprlandIpc::instance()->dispatch(request);
}

HyprlandMonitor* HyprlandIpcQml::monitorFor(QuickshellScreenInfo* screen) {
	return HyprlandIpc::instance()->monitorFor(screen);
}

QString HyprlandIpcQml::appearanceSource(QuickshellScreenInfo* screen) {
	if (!screen || !screen->screen || !QGuiApplication::screens().contains(screen->screen)) return {};
	// QScreen::name() can be a friendly EDID name (with an optional duplicate suffix).
	// The native handle, never the compatibility geometry fallback, owns the GDI source.
	const auto* native = screen->screen->nativeInterface<QNativeInterface::QWindowsScreen>();
	if (!native || !native->handle()) return {};
	MONITORINFOEXW info {};
	info.cbSize = sizeof(info);
	if (!GetMonitorInfoW(native->handle(), reinterpret_cast<MONITORINFO*>(&info))) return {};
	return QString::fromWCharArray(info.szDevice);
}

void HyprlandIpcQml::refreshMonitors() { HyprlandIpc::instance()->refreshMonitors(); }
bool HyprlandIpcQml::wmConnected() { return HyprlandIpc::instance()->wmConnected(); }
void HyprlandIpcQml::refreshWorkspaces() { HyprlandIpc::instance()->refreshWorkspaces(); }
void HyprlandIpcQml::refreshToplevels() { HyprlandIpc::instance()->refreshToplevels(); }
QString HyprlandIpcQml::requestSocketPath() { return HyprlandIpc::instance()->requestSocketPath(); }
QString HyprlandIpcQml::eventSocketPath() { return HyprlandIpc::instance()->eventSocketPath(); }

QBindable<HyprlandMonitor*> HyprlandIpcQml::bindableFocusedMonitor() {
	return HyprlandIpc::instance()->bindableFocusedMonitor();
}

QBindable<HyprlandWorkspace*> HyprlandIpcQml::bindableFocusedWorkspace() {
	return HyprlandIpc::instance()->bindableFocusedWorkspace();
}

QBindable<HyprlandToplevel*> HyprlandIpcQml::bindableActiveToplevel() {
	return HyprlandIpc::instance()->bindableActiveToplevel();
}

QVariantList HyprlandIpcQml::appearanceMonitors() { return HyprlandIpc::instance()->appearanceMonitors(); }

ObjectModel<HyprlandMonitor>* HyprlandIpcQml::monitors() {
	return HyprlandIpc::instance()->monitors();
}

ObjectModel<HyprlandWorkspace>* HyprlandIpcQml::workspaces() {
	return HyprlandIpc::instance()->workspaces();
}

ObjectModel<HyprlandToplevel>* HyprlandIpcQml::toplevels() {
	return HyprlandIpc::instance()->toplevels();
}

} // namespace qs::hyprland::ipc
