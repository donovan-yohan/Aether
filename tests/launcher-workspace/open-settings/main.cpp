#include "root.hpp"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QTemporaryDir>
#include <QFile>
#include <QJsonDocument>
#include <QJSValue>
using namespace caelestia::shell::config;
int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  QTemporaryDir dir;
  if (!dir.isValid() || argc != 2)
    return 1;
  const auto file = dir.filePath("shell.json");
  const QStringList keys{"closedAction", "multiWindowAction", "singleInstanceAction"};
  const QList<QStringList> choices{{"here", "open"}, {"here", "open", "visit"}, {"visit", "open", "here"}};
  QStringList previous{"here", "here", "visit"};
  for (int mask = 0; mask <= 19; ++mask) {
    FixtureRoot model(file);
    model.load();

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

        const auto offered = rows[i]->property("options").value<QJSValue>();
        if (!offered.isArray() || offered.property("length").toInt()!=choices[i].size()) return 9;
        for (int j=0;j<choices[i].size();++j) {
          auto option=offered.property(j); auto expected=choices[i][j];
          if(option.property("value").toString()!=expected || option.property("label").toString()!=
               (expected=="open" ? "Open" : expected=="here" ? "Open here" : "Go to existing")) return 10;
        }
        if (rows[i]->property("current").toString() != previous[i])
          return 4;
      }
      if (mask == 19) break; // fresh-root verification after reset
      if (mask == 18) {
        auto* reset = section->findChild<QObject*>("resetOpeningDefaults");
        if (!reset || !QMetaObject::invokeMethod(reset, "clicked")) return 8;
        previous = {"here", "here", "visit"};
      } else for (int i = 0; i < 3; ++i) {
        const auto selected = choices[i][i == 0 ? mask / 9 : i == 1 ? mask / 3 % 3 : mask % 3];
        previous[i] = selected;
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
      if (values.value(keys[i]).toString() != previous[i] && !(mask == 18 && !values.contains(keys[i])))
        return 7;
  }
  qInfo() << "18 persisted choice combinations plus reset; defaults, mounted handlers and "
             "fresh-root reload passed";
}