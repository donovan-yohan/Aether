function commitReceipt(output, selected) {
    const prefix = "AETHER_WALLPAPER_COMMIT ";
    const lines = output.trim().split(/\r?\n/).filter(line => line.startsWith(prefix));
    if (lines.length !== 1)
        return "";
    try {
        const receipt = JSON.parse(lines[0].slice(prefix.length));
        return receipt?.selected === selected && typeof receipt.path === "string" ? receipt.path : "";
    } catch (_) {
        return "";
    }
}

function isStill(path) {
    return /\.(?:jpe?g|png|webp|tiff?|bmp)$/i.test(path);
}
