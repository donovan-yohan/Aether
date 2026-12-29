pragma ComponentBehavior: Bound

import QtQuick
import Caelestia.I18n
import qs.components.widgets
import qs.modules.nexus.common

PageBase {
    id: root

    title: Tr.tr("App volumes")
    isSubPage: true

    AppMixer {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        width: root.cappedWidth
    }
}
