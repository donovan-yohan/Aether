#pragma once

#include <memory>

#include <qpair.h>
#include <qstring.h>
#include <qtypes.h>

class QuickshellScreenInfo;

namespace qs::windows::sys::temporaryAppLaunch {

struct ScreenLifetime;

struct Monitor {
	quintptr handle = 0;
	QString device;
	quint64 clickTick = 0;
	std::shared_ptr<ScreenLifetime> lifetime;
};

Monitor selectedMonitor(QuickshellScreenInfo* screen);
bool candidate(const QPair<QString, QString>& source);
QString launch(const QString& entryId, const QPair<QString, QString>& source, const Monitor& monitor);

} // namespace qs::windows::sys::temporaryAppLaunch
