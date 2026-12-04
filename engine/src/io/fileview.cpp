#include "fileview.hpp"
#include <array>
#include <optional>
#ifdef _WIN32
#include <windows.h>
#endif
#include <utility>

#include <qatomic.h>
#include <qdir.h>
#include <qfiledevice.h>
#include <qfileinfo.h>
#include <qfilesystemwatcher.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qmutex.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qqmlinfo.h>
#include <qsavefile.h>
#include <qscopedpointer.h>
#include <qthreadpool.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qurl.h>

#include "../core/logcat.hpp"
#include "../core/util.hpp"

namespace qs::io {

namespace {
QS_LOGGING_CATEGORY(logFileView, "quickshell.io.fileview", QtWarningMsg);

#ifdef _WIN32
// Windows (Aether): the Linux files every ported shell reads for uptime, memory, CPU and the host name, answered
// with the real Windows values in Linux's own format. Without them uptime / memory widgets showed nothing.
// A real file at the same path (eg. C:\proc\...) still wins.
std::optional<QByteArray> virtualFile(const QString& rawPath) {
	auto path = QDir::fromNativeSeparators(rawPath);
	if (path.size() > 2 && path[1] == u':') path = path.mid(2); // "C:/proc/uptime" -> "/proc/uptime"
	if (!path.startsWith(u"/proc/") && !path.startsWith(u"/sys/") && path != u"/etc/hostname") return std::nullopt;
	if (QFileInfo::exists(rawPath)) return std::nullopt;

	auto kb = [](DWORDLONG bytes) { return QByteArray::number(static_cast<qulonglong>(bytes / 1024)); };

	if (path == u"/proc/uptime") {
		auto up = static_cast<double>(GetTickCount64()) / 1000.0;
		return QByteArray::number(up, 'f', 2) + ' ' + QByteArray::number(up * 0.9, 'f', 2) + '\n';
	}
	if (path == u"/proc/loadavg") return QByteArray("0.00 0.00 0.00 1/100 1\n");
	if (path == u"/proc/meminfo") {
		MEMORYSTATUSEX mem {};
		mem.dwLength = sizeof(mem);
		if (!GlobalMemoryStatusEx(&mem)) return std::nullopt;
		auto swapTotal = mem.ullTotalPageFile > mem.ullTotalPhys ? mem.ullTotalPageFile - mem.ullTotalPhys : 0;
		auto swapFree = mem.ullAvailPageFile > mem.ullAvailPhys ? mem.ullAvailPageFile - mem.ullAvailPhys : 0;
		return "MemTotal:       " + kb(mem.ullTotalPhys) + " kB\n" + "MemFree:        " + kb(mem.ullAvailPhys)
		     + " kB\n" + "MemAvailable:   " + kb(mem.ullAvailPhys) + " kB\n" + "Buffers:        0 kB\n"
		     + "Cached:         0 kB\n" + "SwapCached:     0 kB\n" + "SwapTotal:      " + kb(swapTotal) + " kB\n"
		     + "SwapFree:       " + kb(qMin(swapFree, swapTotal)) + " kB\n" + "Shmem:          0 kB\n"
		     + "SReclaimable:   0 kB\n";
	}
	if (path == u"/proc/stat") {
		FILETIME idle {}, kernel {}, user {};
		if (!GetSystemTimes(&idle, &kernel, &user)) return std::nullopt;
		auto ticks = [](const FILETIME& t) {
			// 100 ns units -> USER_HZ (1/100 s)
			return ((static_cast<quint64>(t.dwHighDateTime) << 32) | t.dwLowDateTime) / 100000;
		};
		auto i = ticks(idle);
		auto k = ticks(kernel);
		auto u = ticks(user);
		auto sys = k > i ? k - i : 0; // kernel time includes idle time on Windows
		return "cpu  " + QByteArray::number(u) + " 0 " + QByteArray::number(sys) + ' ' + QByteArray::number(i)
		     + " 0 0 0 0 0 0\n";
	}
	if (path == u"/etc/hostname" || path == u"/proc/sys/kernel/hostname") {
		wchar_t name[256] {};
		DWORD size = 256;
		if (!GetComputerNameExW(ComputerNameDnsHostname, name, &size)) return std::nullopt;
		return QString::fromWCharArray(name, static_cast<int>(size)).toUtf8() + '\n';
	}
	return std::nullopt;
}
#endif
} // namespace

QString FileViewError::toString(FileViewError::Enum value) {
	switch (value) {
	case Success: return "Success";
	case Unknown: return "An unknown error has occurred";
	case FileNotFound: return "The specified file does not exist";
	case PermissionDenied: return "Permission denied";
	case NotAFile: return "The specified path was not a file";
	default: return "Invalid error";
	}
}

bool FileViewData::operator==(const FileViewData& other) const {
	return this->operator const QByteArray&() == other.operator const QByteArray&();
}

FileViewData::operator const QString&() const {
	if (this->text.isEmpty() && !this->data.isEmpty()) {
		this->text = QString::fromUtf8(this->data);
	}

	return this->text;
}

FileViewData::operator const QByteArray&() const {
	if (this->data.isEmpty() && !this->text.isEmpty()) {
		this->data = this->text.toUtf8();
	}

	return this->data;
}

FileViewOperation::FileViewOperation(FileView* owner): owner(owner) {
	this->setAutoDelete(false);
	this->blockMutex.lock();
}

void FileViewOperation::block() {
	// block until a lock can be acauired, then immediately drop it
	auto unused = QMutexLocker(&this->blockMutex);
}

void FileViewOperation::tryCancel() { this->shouldCancel.storeRelease(true); }

void FileViewOperation::finishRun() {
	this->blockMutex.unlock();
	QMetaObject::invokeMethod(this, &FileViewOperation::finished, Qt::QueuedConnection);
}

void FileViewOperation::finished() {
	emit this->done();
	// Delete happens on the main thread, after done(), meaning no operation accesses
	// will be a UAF.
	delete this;
}

void FileViewReader::run() {
	if (!this->shouldCancel) {
		FileViewReader::read(this->owner, this->state, this->doStringConversion, this->shouldCancel);

		if (this->shouldCancel.loadAcquire()) {
			qCDebug(logFileView) << "Read" << this << "of" << this->state.path << "canceled for"
			                     << this->owner;
		}
	}

	this->finishRun();
}

void FileViewReader::read(
    FileView* view,
    FileViewState& state,
    bool doStringConversion,
    const QAtomicInteger<bool>& shouldCancel
) {
	qCDebug(logFileView) << "Reader started for" << state.path;

#ifdef _WIN32
	if (auto virtualData = virtualFile(state.path)) {
		state.exists = true;
		state.data = *virtualData;
		if (doStringConversion) state.data.operator const QString&();
		return;
	}
#endif

	auto info = QFileInfo(state.path);
	state.exists = info.exists();

	if (!state.exists) {
		if (state.printErrors) {
			qmlWarning(view) << "Read of " << state.path << " failed: File does not exist.";
		}

		state.error = FileViewError::FileNotFound;
		return;
	}

	if (!info.isFile()) {
		if (state.printErrors) {
			qmlWarning(view) << "Read of " << state.path << " failed: Not a file.";
		}

		state.error = FileViewError::NotAFile;
		return;
	} else if (!info.isReadable()) {
		if (state.printErrors) {
			qmlWarning(view) << "Read of " << state.path << " failed: Permission denied.";
		}

		state.error = FileViewError::PermissionDenied;
		return;
	}

	if (shouldCancel.loadAcquire()) return;

	auto file = QFile(state.path);

	if (!file.open(QFile::ReadOnly)) {
		qmlWarning(view) << "Read of " << state.path << " failed: Unknown failure when opening file.";
		state.error = FileViewError::Unknown;
		return;
	}

	if (shouldCancel.loadAcquire()) return;

	if (file.size() != 0) {
		auto data = QByteArray(file.size(), Qt::Uninitialized);
		qint64 i = 0;

		while (true) {
			if (shouldCancel.loadAcquire()) return;

			auto r = file.read(data.data() + i, data.length() - i); // NOLINT

			if (r == -1) {
				qmlWarning(view) << "Read of " << state.path << " failed: read() failed.";

				state.error = FileViewError::Unknown;
				return;
			} else if (r == 0) {
				data.resize(i);
				break;
			}

			i += r;
		}

		state.data = data;
	} else { // Mostly happens in /proc and friends, which have zero sized files with content.
		QByteArray data;
		auto buf = std::array<char, 4096>();

		while (true) {
			if (shouldCancel.loadAcquire()) return;

			auto r = file.read(buf.data(), buf.size()); // NOLINT

			if (r == -1) {
				qmlWarning(view) << "Read of " << state.path << " failed: read() failed.";

				state.error = FileViewError::Unknown;
				return;
			} else {
				data.append(buf.data(), r);
				if (r == 0) break;
			}
		}

		state.data = data;
	}

	if (shouldCancel.loadAcquire()) return;

	if (doStringConversion) {
		state.data.operator const QString&();
	}
}

void FileViewWriter::run() {
	FileViewWriter::write(this->owner, this->state, this->doAtomicWrite);
	this->finishRun();
}

void FileViewWriter::write(FileView* view, FileViewState& state, bool doAtomicWrite) {
	qCDebug(logFileView) << "Writer started for" << state.path;

	auto info = QFileInfo(state.path);
	state.exists = info.exists();

	if (!state.exists) {
		auto dir = info.dir();
		if (!dir.mkpath(".")) {
			if (state.printErrors) {
				qmlWarning(view) << "Write of " << state.path
				                 << " failed: Could not create parent directories of file.";
			}

			state.error = FileViewError::PermissionDenied;
			return;
		}
	} else if (!info.isWritable()) {
		if (state.printErrors) {
			qmlWarning(view) << "Write of " << state.path << " failed: Permission denied.";
		}

		state.error = FileViewError::PermissionDenied;
		return;
	}

	QScopedPointer<QFileDevice> file;
	if (doAtomicWrite) {
		file.reset(new QSaveFile(state.path));
	} else {
		file.reset(new QFile(state.path));
	}

	if (!file->open(QFile::WriteOnly)) {
		qmlWarning(view) << "Write of " << state.path << " failed: Unknown error when opening file.";
		state.error = FileViewError::Unknown;
		return;
	}

	// Opening a direct write can truncate the destination before the first write().
	state.mayHaveModifiedFile = !doAtomicWrite;
	const QByteArray& data = state.data;
	qint64 i = 0;

	while (true) {
		auto r = file->write(data.data() + i, data.length() - i); // NOLINT

		if (r == -1) {
			qmlWarning(view) << "Write of " << state.path << " failed: write() failed.";

			state.error = FileViewError::Unknown;
			return;
		} else {
			i += r;
			if (i == data.length()) break;
		}
	}

	if (doAtomicWrite && !static_cast<QSaveFile*>(file.get())->commit()) {
		qmlWarning(view) << "Write of " << state.path << " failed: Atomic commit failed.";
		state.error = FileViewError::Unknown;
		return;
	}

	state.exists = true;
}

FileView::~FileView() {
	if (this->mAdapter) {
		this->mAdapter->setFileView(nullptr);
	}
}

void FileView::loadAsync(bool doStringConversion) {
	// Writes update via operationFinished, making a read both invalid and outdated.
	if (!this->liveOperation || this->pathInFlight != this->targetPath) {
		this->cancelAsync();
		if (this->liveOperation) return; // a completion handler started another operation
		this->pathInFlight = this->targetPath;

		if (this->targetPath.isEmpty()) {
			auto state = FileViewState();
			this->updateState(state);
		} else {
			qCDebug(logFileView) << "Starting async load for" << this << "of" << this->targetPath;
			auto* reader = new FileViewReader(this, doStringConversion);
			reader->state.path = this->targetPath;
			reader->state.printErrors = this->bPrintErrors;
			QObject::connect(reader, &FileViewOperation::done, this, &FileView::operationFinished);
			QThreadPool::globalInstance()->start(reader); // takes ownership
			this->liveOperation = reader;
		}
	}
}

void FileView::save(FileViewData data) {
	if (this->targetPath.isEmpty()) {
		qmlWarning(this) << "Cannot write file, as no path has been specified.";
		return;
	}

	// Compare only against the result of the preceding write, not its attempted bytes or
	// the older cache. A synchronous completion handler can submit a newer save or path.
	const auto generation = ++this->saveGeneration;
	if (this->liveWriter()) {
		this->waitForJob();
		if (generation != this->saveGeneration) return;
	}

	if (this->mPrepared && this->cacheCanDeduplicateWrites && this->state.path == this->targetPath &&
	    this->state.data == data) return;

	this->cancelAsync(); // disown any read superseded by this write
	auto state = FileViewState(this->targetPath);
	state.data = std::move(data);
	state.printErrors = this->bPrintErrors;

	if (this->bBlockWrites) {
		FileViewWriter::write(this, state, this->bAtomicWrites);
		this->finishWrite(state);
	} else {
		qCDebug(logFileView) << "Starting async save for" << this << "of" << this->targetPath;
		auto* writer = new FileViewWriter(this, this->bAtomicWrites);
		writer->state = std::move(state);
		this->pathInFlight = this->targetPath;
		QObject::connect(writer, &FileViewOperation::done, this, &FileView::operationFinished);
		QThreadPool::globalInstance()->start(writer); // takes ownership
		this->liveOperation = writer;
	}
}

void FileView::cancelAsync() {
	if (!this->liveOperation) return;

	if (this->liveReader()) {
		qCDebug(logFileView) << "Disowning async read for" << this;
		this->liveOperation->tryCancel();
		QObject::disconnect(this->liveOperation, nullptr, this, nullptr);
		this->liveOperation = nullptr;
	} else if (this->liveWriter()) {
		// Wait for the real write result before starting a competing operation.
		qCDebug(logFileView) << "Blocking on write for" << this;
		this->waitForJob();
	}
}

void FileView::operationFinished() {
	if (this->sender() != this->liveOperation) {
		qCWarning(logFileView) << "got operation finished from dropped operation" << this->sender();
		return;
	}

	qCDebug(logFileView) << "Async operation finished for" << this;
	this->finishOperation();
}

void FileView::finishOperation() {
	const auto isRead = this->liveReader() != nullptr;
	// Retire the operation before publishing; a handler may immediately retry or read.
	auto* operation = std::exchange(this->liveOperation, nullptr);

	if (isRead) {
		const auto error = operation->state.error;
		this->updateState(operation->state);
		if (error) emit this->loadFailed(error);
		else emit this->loaded();
	} else {
		this->finishWrite(operation->state);
	}
}

void FileView::reload() { this->updatePath(); }

bool FileView::waitForJob() {
	if (this->liveOperation != nullptr) {
		QObject::disconnect(this->liveOperation, nullptr, this, nullptr);
		this->liveOperation->block();
		this->finishOperation();
		return true;
	} else return false;
}

FileViewData FileView::loadSync() {
	if (!this->targetPath.isEmpty() && this->waitForJob() && this->mPrepared) return this->state.data;

	if (this->targetPath.isEmpty()) {
		auto state = FileViewState();
		this->updateState(state);
		return this->state.data;
	}

	// The first receipt can start another job for the selected target. Wait for its
	// worker, not its receipt: publishing that receipt here could start yet another job.
	if (auto* job = this->liveOperation; job && this->pathInFlight == this->targetPath) {
		job->block();
		if (this->liveReader() || !job->state.error) {
			// Return bytes only. Completion must retire the job before publishing any
			// state changes, so callbacks can't reload or save against a completed reader.
			return job->state.data;
		}
	}

	// With no readable job result, perform a normal synchronous load of the file.
	auto state = FileViewState(this->targetPath);
	state.printErrors = this->bPrintErrors;
	FileViewReader::read(this, state, false);
	const auto error = state.error;
	this->updateState(state);
	if (error) emit this->loadFailed(error);
	else emit this->loaded();
	return this->state.data;
}

void FileView::finishWrite(FileViewState& writeState) {
	// The writer holds attempted bytes. Only successful writes can replace the read cache.
	if (writeState.error) {
		if (writeState.mayHaveModifiedFile && writeState.path == this->state.path) {
			// Keep the accepted display snapshot, but it no longer proves what's on disk.
			this->cacheCanDeduplicateWrites = false;
		}
		emit this->saveFailed(writeState.error);
	} else {
		// A completion handler can have started this writer while setPath was waiting.
		// Report its receipt, but don't let it prepare the cache for a different target.
		if (writeState.path == this->targetPath) this->updateState(writeState);
		emit this->saved();
	}
}

void FileView::updateState(FileViewState& newState) {
	DEFINE_DROP_EMIT_IF(newState.path != this->state.path, this, pathChanged);
	// assume if the path was changed the data also changed
	auto dataChanged = pathChanged || newState.data != this->state.data;
	// DEFINE_DROP_EMIT_IF(newState.exists != this->state.exists, this, existsChanged);

	this->mPrepared = true;
	this->cacheCanDeduplicateWrites = !newState.path.isEmpty() && newState.exists && !newState.error;
	auto loadedChanged = this->setLoadedOrAsync(!newState.path.isEmpty() && newState.exists);

	this->state.path = std::move(newState.path);

	if (dataChanged) {
		this->state.data = newState.data;
	}

	this->state.exists = newState.exists;
	this->state.error = newState.error;

	DropEmitter::call(
	    pathChanged,
	    // existsChanged,
	    loadedChanged
	);

	if (dataChanged) this->emitDataChanged();
}

QString FileView::path() const { return this->state.path; }

void FileView::setPath(const QString& path) {
#ifdef _WIN32
	auto p = path.startsWith("file://") ? QUrl(path).toLocalFile() : path;
	if (p.size() > 3 && p[0] == QLatin1Char('/') && p[1].isLetter() && p[2] == QLatin1Char(':')) p = p.sliced(1); // "/C:/x"
#else
	auto p = path.startsWith("file://") ? path.sliced(7) : path;
#endif
	if (p == this->targetPath) return;

	if (this->liveWriter()) {
		this->waitForJob();
	} else {
		this->cancelAsync();
	}

	++this->saveGeneration;
	this->targetPath = p;
	this->updatePath();
}

void FileView::updatePath() {
	this->mPrepared = false;

	if (this->targetPath.isEmpty()) {
		auto state = FileViewState();
		this->updateState(state);
	} else if (this->mPreload) {
		this->loadAsync(true);
	} else {
		this->emitDataChanged();
	}

	this->updateWatchedFiles();
}

void FileView::updateWatchedFiles() {
	// If inotify events are sent to the watcher after deletion and deleteLater
	// isn't used, a use after free in the QML engine will occur.
	if (this->watcher) {
		QObject::disconnect(this->watcher, nullptr, this, nullptr);
		this->watcher->deleteLater();
		this->watcher = nullptr;
	}

	if (!this->targetPath.isEmpty() && this->bWatchChanges) {
		qCDebug(logFileView) << "Creating watcher for" << this << "at" << this->targetPath;
		this->watcher = new QFileSystemWatcher(this);
		this->watcher->addPath(this->targetPath);

		auto dirPath = this->targetPath;
		if (!dirPath.contains("/")) dirPath = "./" % dirPath;

		if (auto lastIndex = dirPath.lastIndexOf('/'); lastIndex != -1) {
			dirPath = dirPath.sliced(0, lastIndex);

			if (!this->watcher->addPath(dirPath)) {
				QObject::connect(
				    this,
				    &FileView::saved,
				    this->watcher,
				    [this]() {
					    this->updateWatchedFiles();
					    if (QFileInfo::exists(this->targetPath)) emit this->fileChanged();
				    },
				    Qt::SingleShotConnection
				);
			}
		}

		QObject::connect(
		    this->watcher,
		    &QFileSystemWatcher::fileChanged,
		    this,
		    &FileView::onWatchedFileChanged
		);

		QObject::connect(
		    this->watcher,
		    &QFileSystemWatcher::directoryChanged,
		    this,
		    &FileView::onWatchedDirectoryChanged
		);
	}
}

void FileView::onWatchedFileChanged() {
	if (!this->watcher->files().contains(this->targetPath)) {
		this->watcher->addPath(this->targetPath);
	}

	emit this->fileChanged();
}

void FileView::onWatchedDirectoryChanged() {
	if (!this->watcher->files().contains(this->targetPath) && QFileInfo(this->targetPath).exists()) {
		// the file was just created
		this->watcher->addPath(this->targetPath);
		emit this->fileChanged();
	}
}

bool FileView::shouldBlockRead() const {
	return this->mBlockAllReads || (this->mBlockLoading && !this->mLoadedOrAsync);
}

FileViewReader* FileView::liveReader() const {
	return dynamic_cast<FileViewReader*>(this->liveOperation);
}

FileViewWriter* FileView::liveWriter() const {
	return dynamic_cast<FileViewWriter*>(this->liveOperation);
}


QByteArray FileView::data() {
	auto guard = this->dataChangedEmitter.block();

	if (!this->mPrepared) {
		if (this->shouldBlockRead()) return this->loadSync();
		this->loadAsync(false);
	}

	return this->state.data;
}

QString FileView::text() {
	auto guard = this->textChangedEmitter.block();

	if (!this->mPrepared) {
		if (this->shouldBlockRead()) return this->loadSync();
		this->loadAsync(true);
	}

	return this->state.data;
}

void FileView::setData(const QByteArray& data) { this->save(data); }

void FileView::setText(const QString& text) { this->save(text); }

void FileView::emitDataChanged() {
	this->dataChangedEmitter.call(this);
	this->textChangedEmitter.call(this);
	emit this->dataChanged();
	emit this->textChanged();
}

DEFINE_MEMBER_GETSET(FileView, isLoadedOrAsync, setLoadedOrAsync);
DEFINE_MEMBER_GET(FileView, shouldPreload);
DEFINE_MEMBER_GET(FileView, blockLoading);
DEFINE_MEMBER_GET(FileView, blockAllReads);

void FileView::setPreload(bool preload) {
	if (preload != this->mPreload) {
		this->mPreload = preload;
		emit this->preloadChanged();

		if (preload) this->emitDataChanged();

		if (!this->mPrepared && this->mPreload) {
			this->loadAsync(false);
		}
	}
}

void FileView::setBlockLoading(bool blockLoading) {
	if (blockLoading != this->mBlockLoading) {
		auto wasBlocking = this->shouldBlockRead();

		this->mBlockLoading = blockLoading;
		emit this->blockLoadingChanged();

		if (!wasBlocking && this->shouldBlockRead()) {
			this->emitDataChanged();
		}
	}
}

void FileView::setBlockAllReads(bool blockAllReads) {
	if (blockAllReads != this->mBlockAllReads) {
		auto wasBlocking = this->shouldBlockRead();

		this->mBlockAllReads = blockAllReads;
		emit this->blockAllReadsChanged();

		if (!wasBlocking && this->shouldBlockRead()) {
			this->emitDataChanged();
		}
	}
}

FileViewAdapter* FileView::adapter() const { return this->mAdapter; }

void FileView::setAdapter(FileViewAdapter* adapter) {
	if (adapter == this->mAdapter) return;

	if (this->mAdapter) {
		this->mAdapter->setFileView(nullptr);
		QObject::disconnect(this->mAdapter, nullptr, this, nullptr);
	}

	this->mAdapter = adapter;

	if (adapter) {
		this->mAdapter->setFileView(this);
		QObject::connect(adapter, &FileViewAdapter::adapterUpdated, this, &FileView::adapterUpdated);
		QObject::connect(adapter, &QObject::destroyed, this, &FileView::onAdapterDestroyed);
	}

	emit this->adapterChanged();
}

void FileView::writeAdapter() {
	if (!this->mAdapter) {
		qmlWarning(this) << "Cannot call writeAdapter without an adapter.";
		return;
	}

	this->setData(this->mAdapter->serializeAdapter());
}

void FileView::onAdapterDestroyed() { this->mAdapter = nullptr; }

void FileViewAdapter::setFileView(FileView* fileView) {
	if (fileView == this->mFileView) return;

	if (this->mFileView) {
		QObject::disconnect(this->mFileView, nullptr, this, nullptr);
	}

	this->mFileView = fileView;

	if (fileView) {
		QObject::connect(fileView, &FileView::dataChanged, this, &FileViewAdapter::onDataChanged);
		this->setFileView(fileView);
	} else {
		this->setFileView(nullptr);
	}
}

void FileViewAdapter::onDataChanged() { this->deserializeAdapter(this->mFileView->data()); }

} // namespace qs::io
