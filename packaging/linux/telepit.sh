#!/bin/sh
set -eu

REPO="Botirocky/zengo"
BIN="$HOME/.local/bin"
SHARE="${XDG_DATA_HOME:-$HOME/.local/share}"
ICONS="$SHARE/icons/hicolor/256x256/apps"

refresh() {
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$SHARE/applications" >/dev/null 2>&1 || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$SHARE/icons/hicolor" >/dev/null 2>&1 || true
}

if [ "${1:-}" = "--torol" ]; then
    rm -f "$BIN/zengo" "$SHARE/applications/zengo.desktop" "$ICONS/zengo.png"
    refresh
    echo "A Zengő eltávolítva. A beállításaid itt maradtak: $SHARE/zengo"
    exit 0
fi

if [ "$(uname -s)-$(uname -m)" != "Linux-x86_64" ]; then
    echo "Ez a telepítő csak 64 bites (x86_64) Linuxra való." >&2
    exit 1
fi

SRC=$(CDPATH="" cd -- "$(dirname -- "$0")" && pwd)
if [ ! -f "$SRC/zengo" ] || [ ! -f "$SRC/zengo.desktop" ]; then
    SRC=$(mktemp -d)
    trap 'rm -rf "$SRC"' EXIT
    URL="https://github.com/$REPO/releases/latest/download"
    echo "Letöltés: $URL"
    curl -fsSL -o "$SRC/zengo-linux-x86_64.tar.gz" "$URL/zengo-linux-x86_64.tar.gz"
    curl -fsSL -o "$SRC/SHA256SUMS" "$URL/SHA256SUMS"
    (cd "$SRC" && grep ' zengo-linux-x86_64.tar.gz$' SHA256SUMS | sha256sum -c - >/dev/null)
    tar -xzf "$SRC/zengo-linux-x86_64.tar.gz" -C "$SRC" --strip-components=1
fi

mkdir -p "$BIN" "$SHARE/applications" "$ICONS"
install -m 755 "$SRC/zengo" "$BIN/zengo"
install -m 644 "$SRC/zengo.png" "$ICONS/zengo.png"
sed "s|^Exec=zengo|Exec=\"$BIN/zengo\"|" "$SRC/zengo.desktop" > "$SHARE/applications/zengo.desktop"
refresh

if command -v ldd >/dev/null 2>&1 && ldd "$BIN/zengo" | grep -q 'not found'; then
    echo "Hiányzó rendszercsomag, telepítsd ezeket:" >&2
    ldd "$BIN/zengo" | grep 'not found' >&2
    exit 1
fi

echo "Kész. A Zengő ott van az alkalmazásmenüben, terminálból: $BIN/zengo"
