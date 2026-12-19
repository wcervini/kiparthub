#!/usr/bin/env bash
# Empaqueta los binarios ya compilados para Linux y genera sumas SHA256.
# Uso: ./scripts/package-linux.sh [carpeta_salida]
# Requiere haber ejecutado antes:
#   cargo build --release -p kiparthub-cli
#   cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:-$ROOT/dist/linux}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
TARGET_TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

if [[ ! -x "$ROOT/target/release/kiparthub" || ! -x "$ROOT/target/release/kiparthub-desktop" ]]; then
  echo "Faltan los binarios release (kiparthub y kiparthub-desktop). Ejecuta: cargo build --release -p kiparthub-cli y tauri build --no-bundle" >&2
  exit 1
fi

install -d "$OUT"
APP="$STAGE/kiparthub-desktop-$VERSION"
install -d "$APP/bin" "$APP/share/applications" "$APP/share/icons/hicolor/128x128/apps"
install -m 0755 "$ROOT/target/release/kiparthub" "$APP/bin/kiparthub"
install -m 0755 "$ROOT/target/release/kiparthub-desktop" "$APP/bin/kiparthub-desktop"
install -m 0644 "$ROOT/packaging/com.kiparthub.desktop.desktop" "$APP/share/applications/"
install -m 0644 "$ROOT/desktop/src-tauri/icons/128x128.png" "$APP/share/icons/hicolor/128x128/apps/kiparthub-desktop.png"
install -m 0644 "$ROOT/LICENSE" "$APP/LICENSE"
install -m 0644 "$ROOT/README.md" "$APP/README.md"
if [[ -f "$ROOT/README.es.md" ]]; then
  install -m 0644 "$ROOT/README.es.md" "$APP/README.es.md"
fi
TARBALL="$OUT/kiparthub-desktop-$VERSION-linux-$TARGET_TRIPLE.tar.gz"
tar -C "$STAGE" -czf "$TARBALL" "kiparthub-desktop-$VERSION"
DEB="$(find "$ROOT/target/release/bundle/deb" -maxdepth 1 -name '*.deb' 2>/dev/null | head -1 || true)"
if [[ -n "$DEB" && -f "$DEB" ]]; then
  cp "$DEB" "$OUT/"
fi
sha256sum "$OUT"/kiparthub-desktop-*.tar.gz > "$OUT/SHA256SUMS.txt"
if [[ -n "$DEB" && -f "$DEB" ]]; then
  (cd "$OUT" && sha256sum ./*.deb >> SHA256SUMS.txt)
fi
echo "Paquete: $TARBALL"
cat "$OUT/SHA256SUMS.txt"

# AppImage opcional: solo si linuxdeploy/appimagetool están instalados.
if command -v appimagetool >/dev/null 2>&1 && command -v linuxdeploy >/dev/null 2>&1; then
  APPDIR="$STAGE/KiparThubDesktop.AppDir"
  cp -a "$APP/." "$APPDIR/"
  install -m 0755 "$ROOT/target/release/kiparthub-desktop" "$APPDIR/AppRun"
  install -m 0644 "$ROOT/desktop/src-tauri/icons/128x128@2x.png" "$APPDIR/kiparthub-desktop.png"
  cat > "$APPDIR/kiparthub-desktop.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=KiparThub Desktop
Exec=kiparthub-desktop
Icon=kiparthub-desktop
Categories=Development;Electronics;
Terminal=false
EOF
  APPIMAGE="$OUT/KiparThub-Desktop-$VERSION-x86_64.AppImage"
  (cd "$STAGE" && ARCH=x86_64 appimagetool "$APPDIR" "$APPIMAGE")
  sha256sum "$APPIMAGE" >> "$OUT/SHA256SUMS.txt"
  echo "AppImage: $APPIMAGE"
else
  echo "Aviso: appimagetool/linuxdeploy no disponibles; se omite el AppImage (el tar.gz es utilizable)." >&2
fi
