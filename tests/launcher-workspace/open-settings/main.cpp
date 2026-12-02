#include "root.hpp"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QTemporaryDir>
#include <QFile>
#include <QJsonDocument>
using namespace caelestia::shell::config;
int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  QTemporaryDir dir;
  if (!dir.isValid() || argc != 2)
    return 1;
  const auto file = dir.filePath("shell.json");
  for (int mask = 0; mask <= 7; ++mask) {
    FixtureRoot model(file);
    model.load();
    const auto keys =
        QStringList{"openClosedHere", "openMultiNewHere", "openSingleVisit"};
    QStringList primary{"here", "new", "visit"},
        other{"normal", "visit", "stay"};
    { // Mount exact settings section; presentation-only row types supplied by
      // the harness.
      qmlRegisterSingletonInstance("Caelestia.Config", 1, 0, "GlobalConfig",
                                   &model);
      QQmlEngine engine;
      QQmlComponent page(&engine, QUrl::fromLocalFile(argv[1]));
      std::unique_ptr<QObject> section(page.create());
      if (!section) {
        qCritical() << page.errors();
        return 2;
      }
      auto rows = section->children();
      rows.removeIf([](auto *o) { return !o->property("options").isValid(); });
      if (rows.size() != 3)
        return 3;
      for (int i = 0; i < 3; ++i) {
        const bool before = mask == 0 || ((mask - 1) & (1 << i));
        if (rows[i]->property("current").toString() !=
            (before ? primary[i] : other[i]))
          return 4;
      }
      for (int i = 0; i < 3; ++i) {
        const auto selected = mask & (1 << i) ? primary[i] : other[i];
        if (!QMetaObject::invokeMethod(rows[i], "chosen",
                                       Q_ARG(QString, selected)) ||
            rows[i]->property("current").toString() != selected)
          return 5;
      }
      QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
    }
    qmlClearTypeRegistrations();
    QFile saved(file);
    if (!saved.open(QIODevice::ReadOnly))
      return 6;
    const auto values = QJsonDocument::fromJson(saved.readAll())
                            .object()
                            .value("launcher")
                            .toObject();
    for (int i = 0; i < 3; ++i)
      if (!values.value(keys[i]).isBool() ||
          values.value(keys[i]).toBool() != bool(mask & (1 << i)))
        return 7;
  }
  qInfo() << "8 persisted choice combinations; defaults, mounted handlers and "
             "fresh-root reload passed";
}
