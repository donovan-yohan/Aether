#pragma once

#include <qhash.h>
#include <qobject.h>
#include <qqmlintegration.h>
#include <qstring.h>
#include <qthreadpool.h>
#include <qtmetamacros.h>
#include <qvariant.h>

#include "../../core/qmlscreen.hpp"

namespace qs::windows::sys {

struct AppActionInfo {
	QString token;
	QString name;
	QString target;
	QString packageFamilyName;
	bool packaged = false;
	bool canRunAsAdmin = false;
	bool canOpenLocation = false;
	bool canUninstall = false;
};

class AppActions: public QObject {
	Q_OBJECT;
	QML_ELEMENT;
	QML_SINGLETON;

public:
	explicit AppActions(QObject* parent = nullptr);

	Q_INVOKABLE QVariantMap info(const QString& entryId);
	Q_INVOKABLE bool temporaryWorkspaceCandidate(const QString& entryId) const;
	Q_INVOKABLE bool launchInTemporaryWorkspace(const QString& entryId, QuickshellScreenInfo* screen);
	Q_INVOKABLE bool runAsAdmin(const QString& entryId);
	Q_INVOKABLE bool openFileLocation(const QString& entryId);
	Q_INVOKABLE bool openAppSettings(const QString& entryId);
	Q_INVOKABLE bool uninstall(const QString& entryId);

signals:
	void temporaryWorkspaceFinished(const QString& entryId, const QString& result);

private:
	AppActionInfo details(const QString& entryId);

	QHash<QString, AppActionInfo> mCache;
	bool temporaryLaunchPending = false;
	// Unlike the shared launcher pool, destruction drains this owned attempt so its
	// suspended-child guard also runs during orderly shell shutdown.
	QThreadPool temporaryLaunchWorker;
};

} // namespace qs::windows::sys
