#!/bin/sh
set -eu

REPO="Botirocky/needledrop"
BIN="$HOME/.local/bin"
SHARE="${XDG_DATA_HOME:-$HOME/.local/share}"
ICONS="$SHARE/icons/hicolor/256x256/apps"

refresh() {
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$SHARE/applications" >/dev/null 2>&1 || true
    touch "$SHARE/icons/hicolor" 2>/dev/null || true
    [ ! -f "$SHARE/icons/hicolor/icon-theme.cache" ] || gtk-update-icon-cache -qtf "$SHARE/icons/hicolor" >/dev/null 2>&1 || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$BIN/needledrop" "$SHARE/applications/needledrop.desktop" "$ICONS/needledrop.png"
    refresh
    echo "Needledrop removed. Your settings are still in $SHARE/needledrop"
    exit 0
fi

if [ "$(uname -s)-$(uname -m)" != "Linux-x86_64" ]; then
    echo "This installer supports 64-bit (x86_64) Linux only." >&2
    exit 1
fi

SRC=$(CDPATH="" cd -- "$(dirname -- "$0")" && pwd)
if [ ! -f "$SRC/needledrop" ] || [ ! -f "$SRC/needledrop.desktop" ]; then
    SRC=$(mktemp -d)
    trap 'rm -rf "$SRC"' EXIT
    URL="https://github.com/$REPO/releases/latest/download"
    echo "Downloading from $URL"
    curl -fsSL -o "$SRC/needledrop-linux-x86_64.tar.gz" "$URL/needledrop-linux-x86_64.tar.gz"
    curl -fsSL -o "$SRC/SHA256SUMS" "$URL/SHA256SUMS"
    (cd "$SRC" && grep ' needledrop-linux-x86_64.tar.gz$' SHA256SUMS | sha256sum -c - >/dev/null)
    tar -xzf "$SRC/needledrop-linux-x86_64.tar.gz" -C "$SRC" --strip-components=1
fi

mkdir -p "$BIN" "$SHARE/applications" "$ICONS"
install -m 755 "$SRC/needledrop" "$BIN/needledrop"
install -m 644 "$SRC/needledrop.png" "$ICONS/needledrop.png"
sed "s|^Exec=needledrop|Exec=\"$BIN/needledrop\"|" "$SRC/needledrop.desktop" > "$SHARE/applications/needledrop.desktop"
refresh

if command -v ldd >/dev/null 2>&1 && ldd "$BIN/needledrop" | grep -q 'not found'; then
    echo "Missing system libraries, please install:" >&2
    ldd "$BIN/needledrop" | grep 'not found' >&2
    exit 1
fi

echo "Done. Needledrop is in your app menu, or run $BIN/needledrop"
