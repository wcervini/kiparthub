#!/usr/bin/env bash
# Empaqueta los binarios ya compilados para Linux y genera sumas SHA256.
# Uso: ./scripts/package-linux.sh [carpeta_salida]
# Requiere haber ejecutado antes: cargo build --release -p tecnokey-cli -p tecnokey-desktop
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:-$ROOT/dist/linux}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
TARGET_TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

if [[ ! -x "$ROOT/target/release/tecnokey" || ! -x "$ROOT/target/release/tecnokey-desktop" ]]; then
  echo "Faltan los binarios release. Ejecuta: cargo build --release -p tecnokey-cli -p tecnokey-desktop" >&2
  exit 1
fi

install -d "$OUT"
APP="$STAGE/tecnokey-desktop-$VERSION"
install -d "$APP/bin" "$APP/share/applications" "$APP/share/icons/hicolor/128x128/apps"
install -m 0755 "$ROOT/target/release/tecnokey" "$APP/bin/tecnokey"
install -m 0755 "$ROOT/target/release/tecnokey-desktop" "$APP/bin/tecnokey-desktop"
install -m 0644 "$ROOT/packaging/com.tecnokey.desktop.desktop" "$APP/share/applications/"
install -m 0644 "$ROOT/desktop/src-tauri/icons/128x128.png" "$APP/share/icons/hicolor/128x128/apps/tecnokey-desktop.png"
install -m 0644 "$ROOT/LICENSE" "$APP/LICENSE"
install -m 0644 "$ROOT/README.md" "$APP/README.md"
TARBALL="$OUT/tecnokey-desktop-$VERSION-linux-$TARGET_TRIPLE.tar.gz"
tar -C "$STAGE" -czf "$TARBALL" "tecnokey-desktop-$VERSION"
DEB="$(find "$ROOT/target/release/bundle/deb" -maxdepth 1 -name '*.deb' 2>/dev/null | head -1 || true)"
if [[ -n "$DEB" && -f "$DEB" ]]; then
  cp "$DEB" "$OUT/"
fi
sha256sum "$OUT"/tecnokey-desktop-*.tar.gz > "$OUT/SHA256SUMS.txt"
if [[ -n "$DEB" && -f "$DEB" ]]; then
  (cd "$OUT" && sha256sum ./*.deb >> SHA256SUMS.txt)
fi
echo "Paquete: $TARBALL"
cat "$OUT/SHA256SUMS.txt"

# AppImage opcional: solo si linuxdeploy/appimagetool están instalados.
if command -v appimagetool >/dev/null 2>&1 && command -v linuxdeploy >/dev/null 2>&1; then
  APPDIR="$STAGE/TecnoKeyDesktop.AppDir"
  cp -a "$APP/." "$APPDIR/"
  install -m 0755 "$ROOT/target/release/tecnokey-desktop" "$APPDIR/AppRun"
  install -m 0644 "$ROOT/desktop/src-tauri/icons/128x128@2x.png" "$APPDIR/tecnokey-desktop.png"
  cat > "$APPDIR/tecnokey-desktop.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=TecnoKey Desktop
Exec=tecnokey-desktop
Icon=tecnokey-desktop
Categories=Development;Electronics;
Terminal=false
EOF
  APPIMAGE="$OUT/TecnoKey-Desktop-$VERSION-x86_64.AppImage"
  (cd "$STAGE" && ARCH=x86_64 appimagetool "$APPDIR" "$APPIMAGE")
  sha256sum "$APPIMAGE" >> "$OUT/SHA256SUMS.txt"
  echo "AppImage: $APPIMAGE"
else
  echo "Aviso: appimagetool/linuxdeploy no disponibles; se omite el AppImage (el tar.gz es utilizable)." >&2
fi
