.pragma library

function record(value) {
    return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function gdiName(value) {
    return typeof value === 'string' && /^\\\\\.\\DISPLAY[1-9]\d*$/i.test(value) ? value.toLowerCase() : '';
}

function deviceId(value) {
    return typeof value === 'string' && /^[a-z0-9_]+-[a-z0-9&_.-]+$/i.test(value) ? value.toLowerCase() : '';
}

function targetId(value) {
    // Same PnP device + instance fields as AetherWM's Monitor.device_id. The GDI name
    // is only a current, topology-local join; it is never the stored selector.
    const parts = typeof value === 'string' ? value.split('#') : [];
    return parts.length === 4 && parts[0].toLowerCase() === '\\\\?\\display' && parts[3]
        ? deviceId(parts[1] + '-' + parts[2]) : '';
}

function assignment(screen, screens, targets, wm) {
    const name = gdiName(screen);
    if (!name || screens.length > 4 || screens.filter(s => gdiName(s) === name).length !== 1)
        return null;
    const rows = targets.filter(row => gdiName(row.name) === name);
    if (rows.length !== 1)
        return null;
    const identity = targetId(rows[0].path);
    if (!identity || targets.filter(row => targetId(row.path) === identity).length !== 1)
        return null;
    const byName = wm.filter(row => gdiName('\\\\.\\' + row.name) === name);
    const byId = wm.filter(row => deviceId(row.aetherAppearance?.deviceId) === identity);
    if (byName.length !== 1 || byId.length !== 1 || byName[0] !== byId[0])
        return null;
    const {aetherAppearance: token, activeWorkspaceId} = byId[0];
    return token.version === 1 && Number.isInteger(token.slot) && token.slot >= 1 && token.slot <= 10
        ? {identity, slot: token.slot, workspaceId: Number.isInteger(activeWorkspaceId) && activeWorkspaceId > 0
            ? activeWorkspaceId : null} : null;
}

function fileUrl(path) {
    if (typeof path !== 'string')
        return '';
    const normalized = path.replace(/\\/g, '/');
    if (!/^[a-z]:\/(?:[^/]+\/)*[^/]+\.(?:png|jpe?g|webp)$/i.test(normalized)
        || /[<>:"|?*\x00-\x1f]/.test(normalized.slice(2)))
        return '';
    const parts = normalized.slice(3).split('/');
    if (parts.some(part => /[. ]$/.test(part)))
        return '';
    return 'file:///' + normalized.slice(0, 3) + parts.map(encodeURIComponent).join('/');
}

function parse(text) {
    try {
        const config = JSON.parse(text);
        if (!record(config) || config.version !== 1 || config.enabled !== true || !record(config.profiles)
            || ('reduceMotion' in config && typeof config.reduceMotion !== 'boolean'))
            return null;
        const ids = Object.keys(config.profiles);
        if (ids.length < 1 || ids.length > 2)
            return null;
        const profiles = Object.create(null);
        for (const id of ids) {
            const profile = config.profiles[id];
            if (!/^[a-z][a-z0-9-]*$/.test(id) || id === 'inherit' || !record(profile))
                return null;
            const art = fileUrl(profile.image);
            const accent = profile.accent;
            if (!art || (accent !== undefined && (typeof accent !== 'string' || !/^#[a-f0-9]{6}$/i.test(accent))))
                return null;
            profiles[id] = {art, accent: accent?.toLowerCase() ?? ''};
        }
        function fields(source = {}) {
            if (!record(source)) throw new Error('Invalid fields');
            const result = {};
            for (const key of Object.keys(source)) {
                const choice = source[key];
                if ((key !== 'wallpaper' && key !== 'palette') || typeof choice !== 'string'
                    || (choice !== 'inherit' && (!profiles[choice] || (key === 'palette' && !profiles[choice].accent))))
                    throw new Error('Invalid profile choice');
                result[key] = choice;
            }
            return result;
        }
        function scope(defaults, groups = {}) {
            if (!record(groups) || Object.keys(groups).some(g => g !== '1-3' && g !== '4-5'))
                throw new Error('Unsupported workspace group');
            return {defaults: fields(defaults), groups: {'1-3': fields(groups['1-3']), '4-5': fields(groups['4-5'])}};
        }
        const defaults = scope(config.defaults, config.groups);
        const displays = Object.create(null);
        if ('displays' in config && !record(config.displays))
            return null;
        for (const key of Object.keys(config.displays ?? {})) {
            const identity = deviceId(key);
            const display = config.displays[key];
            if (!identity || displays[identity] || !record(display))
                return null;
            displays[identity] = scope(display.defaults, display.groups);
        }
        return {profiles, defaults, displays, reduceMotion: config.reduceMotion === true};
    } catch (_) {
        return null;
    }
}

function resolve(config, match) {
    if (!config || !match)
        return null;
    const group = match.slot <= 3 ? '1-3' : match.slot <= 5 ? '4-5' : '';
    const display = config.displays[match.identity];
    const fields = Object.assign({}, config.defaults.defaults, display?.defaults,
        config.defaults.groups[group], display?.groups[group]);
    return {art: config.profiles[fields.wallpaper]?.art ?? '', accent: config.profiles[fields.palette]?.accent ?? ''};
}

function same(a, b) {
    return a === b || (!!a && !!b && a.art === b.art && a.accent === b.accent);
}
