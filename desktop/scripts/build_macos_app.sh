#!/usr/bin/env bash
# macOS .app paketi: Dock / Finder simgesi (AppIcon.icns) ve çift tıklanabilir uygulama.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="${ROOT}/dist/macos"
APP="${DIST}/Ulti Light.app"
ICON_SRC="${ROOT}/assets/icon.png"
ICONSET="${DIST}/AppIcon.iconset"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Bu betik yalnızca macOS üzerinde çalışır." >&2
  exit 1
fi

if [[ ! -f "${ICON_SRC}" ]]; then
  echo "Simge bulunamadı: ${ICON_SRC}" >&2
  exit 1
fi

echo "==> cargo build --release"
(cd "${ROOT}" && cargo build --release)

rm -rf "${APP}" "${ICONSET}"
mkdir -p "${APP}/Contents/MacOS" "${APP}/Contents/Resources" "${ICONSET}"

echo "==> AppIcon.icns (sips + iconutil)"
BASE="${DIST}/icon-square.png"
sips -z 1024 1024 "${ICON_SRC}" --out "${BASE}" >/dev/null
sips -z 16 16     "${BASE}" --out "${ICONSET}/icon_16x16.png"       >/dev/null
sips -z 32 32     "${BASE}" --out "${ICONSET}/icon_16x16@2x.png"    >/dev/null
sips -z 32 32     "${BASE}" --out "${ICONSET}/icon_32x32.png"       >/dev/null
sips -z 64 64     "${BASE}" --out "${ICONSET}/icon_32x32@2x.png"    >/dev/null
sips -z 128 128   "${BASE}" --out "${ICONSET}/icon_128x128.png"     >/dev/null
sips -z 256 256   "${BASE}" --out "${ICONSET}/icon_128x128@2x.png"  >/dev/null
sips -z 256 256   "${BASE}" --out "${ICONSET}/icon_256x256.png"     >/dev/null
sips -z 512 512   "${BASE}" --out "${ICONSET}/icon_256x256@2x.png"  >/dev/null
sips -z 512 512   "${BASE}" --out "${ICONSET}/icon_512x512.png"    >/dev/null
sips -z 1024 1024 "${BASE}" --out "${ICONSET}/icon_512x512@2x.png"  >/dev/null
iconutil -c icns "${ICONSET}" -o "${APP}/Contents/Resources/AppIcon.icns"
rm -rf "${ICONSET}" "${BASE}"

cp "${ROOT}/target/release/ulti-light" "${APP}/Contents/MacOS/ulti-light"
chmod +x "${APP}/Contents/MacOS/ulti-light"
cp "${ROOT}/packaging/macos/Info.plist" "${APP}/Contents/Info.plist"

echo "==> Tamam: ${APP}"
echo "    Oturum açılışında çalıştırmayı açmak için:"
echo "    open \"${APP}\" --args --launch-at-login"
