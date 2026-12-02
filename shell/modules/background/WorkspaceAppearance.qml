pragma ComponentBehavior: Bound

import QtQuick
import "../../services/workspaceAppearancePolicy.js" as Policy

// Owns the one visible transaction for this wallpaper mount (and its chrome). The normal
// renderer is the inherited endpoint, not a capture or an additional video preloader.
Item {
    id: root

    required property Component inheritedRenderer
    property var route: null
    property bool reducedMotion: false
    property real motionScale: 1
    property real pixelRatio: 1

    readonly property var inherit: ({art: "", accent: ""})
    property string _identity: ""
    property var _wanted: inherit
    property var _base: ({choice: inherit, plate: null})
    property var _next: null
    property real _progress: 0
    property int _goal: 0
    property bool _inFlight: false

    readonly property bool hasAccent: (_progress < 1 && !!_base.choice.accent)
        || (_progress > 0 && !!_next?.choice.accent)
    // An undecoded or failed still leaves the last good palette on screen. For the pill,
    // admit only the requested palette or a running transition toward it (including reversal).
    readonly property bool accentMatchesRoute: (_inFlight && _goal === 1 ? _next?.choice.accent ?? _base.choice.accent
        : _base.choice.accent) === (route?.profile?.accent ?? "")

    function accentFor(fallback: color): color {
        if (!hasAccent)
            return fallback;
        const a = _base.choice.accent ? Qt.color(_base.choice.accent) : fallback;
        const b = _next?.choice.accent ? Qt.color(_next.choice.accent) : fallback;
        if (!_next || _progress === 0)
            return a;
        return Qt.rgba(a.r + (b.r - a.r) * _progress, a.g + (b.g - a.g) * _progress,
            a.b + (b.b - a.b) * _progress, 1);
    }

    function inkFor(fill: color): color {
        function linear(v) { return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }
        const luminance = 0.2126 * linear(fill.r) + 0.7152 * linear(fill.g) + 0.0722 * linear(fill.b);
        // Pick the more legible opaque ink at each painted value (minimum ratio sqrt(21)).
        return luminance >= 0.17913 ? "black" : "white";
    }

    onRouteChanged: acceptRoute()
    onWidthChanged: if (!_next && !_inFlight) serviceRequest()
    onHeightChanged: if (!_next && !_inFlight) serviceRequest()
    onReducedMotionChanged: if (reducedMotion && _inFlight) move(_goal)
    onMotionScaleChanged: if (motionScale <= 0 && _inFlight) move(_goal)

    function release(endpoint, keep): void {
        if (endpoint?.plate && endpoint.plate !== keep?.plate) {
            endpoint.plate.visible = false;
            endpoint.plate.destroy();
        }
    }

    function reset(): void {
        fade.stop();
        _inFlight = false;
        release(_next, _base);
        release(_base, null);
        _base = {choice: inherit, plate: null};
        _next = null;
        _wanted = inherit;
        _progress = 0;
    }

    function acceptRoute(): void {
        const identity = route?.identity ?? "";
        if (_identity !== identity) {
            reset();
            _identity = identity;
        }
        const wanted = route?.profile ?? inherit;
        if (Policy.same(_wanted, wanted))
            return;
        _wanted = wanted;
        serviceRequest();
    }

    function serviceRequest(): void {
        const isBase = Policy.same(_wanted, _base.choice);
        const isNext = Policy.same(_wanted, _next?.choice);
        if (_inFlight) {
            // Reversal stays on exactly the painted pair. A third intent waits for one layer
            // to retire, and never opens a third texture; only the newest intent survives.
            if (isBase && _goal !== 0)
                move(0);
            else if (isNext && _goal !== 1)
                move(1);
            return;
        }
        if (isNext)
            return;
        if (_next) {
            const old = _next;
            _next = null;
            release(old, _base);
        }
        if (isBase || width <= 0 || height <= 0)
            return;
        const art = _wanted.art;
        // Qt can multiply sourceSize by the density of a local @Nx asset. Refuse
        // zero or ambiguous density tags rather than issue an unbounded decode.
        const tag = art && /@([^@])x\.[^@]+$/.exec(decodeURIComponent(art));
        if (tag && (tag[1] === "0" || tag[1].charCodeAt(0) > 127))
            return;
        const plate = !art ? null : art === _base.choice.art ? _base.plate : still.createObject(root, {
            source: art,
            requestedSide: Math.max(1, Math.min(1920, Math.round(Math.max(width, height) * pixelRatio))),
            assetDensity: tag ? Number(tag[1]) || 0 : 0
        });
        if (art && !plate)
            return;
        _next = {choice: _wanted, plate};
        tryStart();
    }

    function readyChanged(plate): void {
        if (_next?.plate === plate)
            tryStart();
    }

    function tryStart(): void {
        if (!_next || _inFlight || !Policy.same(_next.choice, _wanted))
            return;
        if (_next.plate?.failed()) {
            const failed = _next;
            _next = null;
            release(failed, _base);
            return;
        }
        if (_next.choice.art !== _base.choice.art
            && (_next.plate ? _next.plate.status !== Image.Ready : !legacy.item?.ready))
            return;
        move(1);
    }

    function move(goal): void {
        fade.stop();
        _inFlight = true;
        _goal = goal;
        if (reducedMotion || motionScale <= 0 || Math.abs(goal - _progress) < 0.0001) {
            _progress = goal;
            finish();
            return;
        }
        fade.to = goal;
        fade.duration = Math.max(1, Math.round(220 * Math.min(2, motionScale) * Math.abs(goal - _progress)));
        fade.start();
    }

    function finish(): void {
        const next = _next;
        const prior = _base;
        if (_goal === 1) {
            _base = next;
            release(prior, next);
        } else {
            release(next, prior);
        }
        _next = null;
        _progress = 0;
        _inFlight = false;
        serviceRequest();
    }

    Loader {
        id: legacy
        anchors.fill: parent
        active: !root._base.choice.art || (!!root._next && !root._next.choice.art)
        sourceComponent: root.inheritedRenderer
        onLoaded: root.tryStart()
    }

    Connections {
        target: legacy.item
        function onReadyChanged(): void { root.tryStart(); }
    }

    Component {
        id: still
        Rectangle {
            id: plate
            required property url source
            required property int requestedSide
            required property int assetDensity
            readonly property alias status: image.status
            readonly property bool base: root._base.plate === plate
            readonly property bool incoming: root._next?.plate === plate
            anchors.fill: parent
            clip: true
            z: base ? 1 : 2
            color: "black" // an alpha PNG still has an opaque wallpaper endpoint
            // Apply a fractional fade to the backed image once, not to each child.
            layer.enabled: opacity > 0 && opacity < 1
            visible: opacity > 0
            opacity: base ? (root._next && !root._next.plate ? 1 - root._progress : 1)
                          : incoming ? root._progress : 0

            function failed(): bool {
                // Read directly in the status callback; dependent bindings need not have updated yet.
                // An extreme raster can report Ready even when its narrow side scaled to zero.
                return image.status === Image.Error || (image.status === Image.Ready
                    && (image.implicitWidth <= 0 || image.implicitHeight <= 0));
            }

            Image {
                id: image
                // Stretch requests a bounded, aspect-preserving raster decode from Qt.
                // The uniform, centered cover crop is paint geometry only.
                readonly property int density: plate.assetDensity || Math.max(1, Math.min(9, Math.ceil(Screen.devicePixelRatio)))
                readonly property int side: Math.min(plate.requestedSide, Math.floor(1920 / density))
                anchors.centerIn: parent
                scale: width > 0 && height > 0 ? Math.max(plate.width / width, plate.height / height) : 1
                fillMode: Image.Stretch
                cache: false
                asynchronous: true
                sourceSize: Qt.size(side, side)
                source: plate.source
                onStatusChanged: root.readyChanged(plate)
            }
        }
    }

    NumberAnimation {
        id: fade
        target: root
        property: "_progress"
        onFinished: root.finish()
    }
}
