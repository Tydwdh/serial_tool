#!/usr/bin/env bash
set -euo pipefail
umask 022

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"
PACKAGE_NAME="hardware-workbench"
APP_NAME="hardware-workbench-app"
DEB_ARCH="${DEB_ARCH:-amd64}"

if [[ "$DEB_ARCH" != "amd64" ]]; then
    echo "Ubuntu V1 currently supports amd64 only (got: $DEB_ARCH)" >&2
    exit 2
fi

if [[ $# -gt 1 ]]; then
    echo "Usage: $0 [version]" >&2
    exit 2
fi

if [[ $# -eq 1 ]]; then
    VERSION="$1"
else
    PACKAGE_ID="$(cargo pkgid --manifest-path "$REPO_ROOT/Cargo.toml" -p "$APP_NAME")"
    VERSION="${PACKAGE_ID##*@}"
fi

if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]]; then
    echo "Invalid Debian package version: $VERSION" >&2
    exit 2
fi

command -v cargo >/dev/null
command -v dpkg-deb >/dev/null

echo "Building $APP_NAME v$VERSION..."
cargo build --manifest-path "$REPO_ROOT/Cargo.toml" -p "$APP_NAME" --release

RELEASE_BINARY="$REPO_ROOT/target/release/$APP_NAME"
if [[ ! -x "$RELEASE_BINARY" ]]; then
    echo "Release binary not found or not executable: $RELEASE_BINARY" >&2
    exit 1
fi

DIST_DIR="$REPO_ROOT/dist"
mkdir -p "$DIST_DIR"
OUTPUT_PATH="$DIST_DIR/${PACKAGE_NAME}_${VERSION}_${DEB_ARCH}.deb"
# Build the staging tree on the native Linux filesystem: dpkg-deb requires
# control directory permissions <=0775, which 9p/drvfs mounts cannot preserve.
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/${PACKAGE_NAME}-deb.XXXXXX")"
chmod 0755 "$STAGE_DIR"
cleanup() {
    rm -rf -- "${STAGE_DIR:-}"
}
trap cleanup EXIT

rm -f -- "$OUTPUT_PATH"

install -Dm755 "$RELEASE_BINARY" \
    "$STAGE_DIR/usr/lib/hardware-workbench/$APP_NAME"
install -Dm644 "$REPO_ROOT/assets/JetBrainsMonoNerdFontMono-Regular.ttf" \
    "$STAGE_DIR/usr/lib/hardware-workbench/assets/JetBrainsMonoNerdFontMono-Regular.ttf"
install -Dm644 "$REPO_ROOT/assets/NotoSansSC-VF.ttf" \
    "$STAGE_DIR/usr/lib/hardware-workbench/assets/NotoSansSC-VF.ttf"
install -Dm644 "$REPO_ROOT/assets/FONT_LICENSES.md" \
    "$STAGE_DIR/usr/lib/hardware-workbench/assets/FONT_LICENSES.md"
install -Dm644 "$REPO_ROOT/assets/OFL-1.1.txt" \
    "$STAGE_DIR/usr/lib/hardware-workbench/assets/OFL-1.1.txt"
install -Dm644 "$REPO_ROOT/THIRD_PARTY_NOTICES.md" \
    "$STAGE_DIR/usr/share/doc/$PACKAGE_NAME/THIRD_PARTY_NOTICES.md"
install -Dm644 "$REPO_ROOT/assets/app-icon-256.png" \
    "$STAGE_DIR/usr/share/icons/hicolor/256x256/apps/hardware-workbench.png"
install -Dm644 "$SCRIPT_DIR/hardware-workbench.desktop" \
    "$STAGE_DIR/usr/share/applications/hardware-workbench.desktop"
install -Dm644 "$REPO_ROOT/LICENSE" \
    "$STAGE_DIR/usr/share/doc/$PACKAGE_NAME/copyright"
install -Dm644 "$REPO_ROOT/README.md" \
    "$STAGE_DIR/usr/share/doc/$PACKAGE_NAME/README.md"

install -d "$STAGE_DIR/usr/bin"
ln -s "/usr/lib/hardware-workbench/$APP_NAME" \
    "$STAGE_DIR/usr/bin/$APP_NAME"

install -d -m 0755 "$STAGE_DIR/DEBIAN"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@ARCH@/$DEB_ARCH/g" \
    "$SCRIPT_DIR/control.in" > "$STAGE_DIR/DEBIAN/control"
chmod 0644 "$STAGE_DIR/DEBIAN/control"

dpkg-deb --build --root-owner-group "$STAGE_DIR" "$OUTPUT_PATH" >/dev/null

echo "Debian package created: $OUTPUT_PATH"
