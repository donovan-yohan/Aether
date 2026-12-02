#pragma once

#include <atomic>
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

struct OpenOptions {
    QString mode, closed, multi, single;
    quintptr foreground;
    std::atomic_bool cancelled {false};
};

Monitor selectedMonitor(QuickshellScreenInfo* screen);
bool ordinaryStillCurrent(const Monitor& monitor, const OpenOptions& options);
bool candidate(const QPair<QString, QString>& source);
QString launch(const QString& entryId, const QPair<QString, QString>& source, const Monitor& monitor,
               const OpenOptions* open = nullptr);

} // namespace qs::windows::sys::temporaryAppLaunch
