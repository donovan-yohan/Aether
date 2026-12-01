function pathKey(path) {
    return String(path || "").replace(/\\/g, "/").toLowerCase();
}

function committedChange(initialized, previous, current) {
    return initialized && !!current && pathKey(previous) !== pathKey(current);
}

function request(path, desktopEnabled, lockEnabled, displays, lockStill) {
    if (!path || (!desktopEnabled && !lockEnabled))
        return null;
    return {
        desktop: desktopEnabled ? path : "",
        displays: desktopEnabled ? displays : {},
        lock: lockEnabled ? (lockStill || path) : ""
    };
}
